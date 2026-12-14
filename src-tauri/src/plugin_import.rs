//! 插件导入（v0.4.1）：把官方 DSH 的 desktop / web profile 插件清单同步到
//! 「当前生效 home」的 profiles/web（内嵌窗口实际读取的 profile）。
//!
//! 为什么需要：multiver 拉起的是 dsh web，读 profiles/web；桌面版 DSH 把插件装在
//! profiles/desktop，两边不互通。复用官方 DSH_HOME 后内嵌窗口会看不到桌面插件。
//!
//! 边界：
//! - 只合并「清单」（dependencies + dsh.profile.bundles），不复制插件文件；
//! - node_modules 用 Windows junction 指向 desktop 的 node_modules（免重装、可撤销）；
//! - 桌面专属 @deepseek-ai/dsh-experimental-* 默认跳过（web 下可能不可用）；
//! - 不改 desktop、不碰 sessions/storages；写前备份 package.json，可回滚。

use crate::config::{Config, Dirs};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const TARGET_PROFILE: &str = "web";
const SOURCE_PROFILES: [&str; 2] = ["desktop", "web"];
const BRIDGE_PKG: &str = "dsh-multiver-bridge";
const DESKTOP_ONLY_PREFIX: &str = "@deepseek-ai/dsh-experimental-";

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct PluginImportEntry {
    pub name: String,
    /// 源 profile 期望的依赖版本；源里只出现在 bundles 时为空。
    pub spec: String,
    /// dependency / bundle / both
    pub kind: String,
    pub desktop_only: bool,
    pub local_link: bool,
    /// 仅「变更」项有值：当前 web profile 里的依赖版本（若有）。
    #[serde(default)]
    pub current_spec: Option<String>,
    /// 仅「变更」项有值：变更原因（依赖版本不同 / 缺少 bundle 等）。
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct PluginImportPreview {
    pub source_home: String,
    pub target_home: String,
    pub target_profile: String,
    pub source_profiles: Vec<String>,
    /// 新增：源有、web 没有。
    pub add: Vec<PluginImportEntry>,
    /// 变更：web 已有同名项，但依赖版本不同或尚未加入 profile bundles。
    pub change: Vec<PluginImportEntry>,
    /// 已一致：依赖版本相同且已在 bundles 中。
    pub already_present: Vec<String>,
    pub skipped_desktop_only: Vec<String>,
    pub local_links: Vec<String>,
    /// 导入后按生效的 node_modules 仍无法解析的依赖（需重装）。
    pub needs_reinstall: Vec<String>,
    pub node_modules_action: String,
    pub node_modules_from: Option<String>,
    /// 是否有实际改动（新增/变更或需创建 node_modules 链接）。
    pub will_change: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct PluginImportResult {
    /// 本次实际写入的插件名（新增 + 变更），兼容旧字段。
    pub applied: Vec<String>,
    pub added: Vec<String>,
    /// 本次更新的已有插件（版本或 bundles 变化）。
    pub changed_plugins: Vec<String>,
    pub already_consistent: Vec<String>,
    pub skipped_desktop_only: Vec<String>,
    pub needs_reinstall: Vec<String>,
    /// 是否实际写入。false = 幂等无变化：未重写 package.json、未重建链接、未产生新备份。
    pub changed: bool,
    pub backup: String,
    pub node_modules: String,
    pub warnings: Vec<String>,
}

struct PlanOutcome {
    target: Value,
    preview: PluginImportPreview,
}

fn profile_dir(home: &Path, name: &str) -> PathBuf {
    home.join("profiles").join(name)
}

fn read_profile(home: &Path, name: &str) -> Option<Value> {
    let path = profile_dir(home, name).join("package.json");
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn default_profile_value() -> Value {
    json!({
        "name": "dsh-profile-web",
        "private": true,
        "dependencies": {},
        "dsh": { "profile": { "bundles": ["@deepseek-ai/dsh-base", "@deepseek-ai/dsh-web-app"] } }
    })
}

fn deps_of(v: &Value) -> BTreeMap<String, String> {
    v.get("dependencies")
        .and_then(|d| d.as_object())
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn bundles_of(v: &Value) -> Vec<String> {
    v.pointer("/dsh/profile/bundles")
        .and_then(|b| b.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn is_desktop_only(name: &str) -> bool {
    name.starts_with(DESKTOP_ONLY_PREFIX)
}

fn is_local_link(name: &str, spec: &str) -> bool {
    name.starts_with("@local/") || spec.starts_with("link:") || spec.starts_with("file:")
}

/// 保证目标 JSON 有可写的 dependencies / dsh.profile.bundles 容器。
fn ensure_containers(target: &mut Value) {
    let has_deps = target
        .get("dependencies")
        .map(|d| d.is_object())
        .unwrap_or(false);
    if !has_deps {
        target["dependencies"] = json!({});
    }
    let has_bundles = target
        .pointer("/dsh/profile/bundles")
        .and_then(|b| b.as_array())
        .is_some();
    if has_bundles {
        return;
    }
    if !target.get("dsh").map(|d| d.is_object()).unwrap_or(false) {
        target["dsh"] = json!({});
    }
    let has_profile = target["dsh"]
        .get("profile")
        .map(|p| p.is_object())
        .unwrap_or(false);
    if !has_profile {
        target["dsh"]["profile"] = json!({});
    }
    target["dsh"]["profile"]["bundles"] =
        json!(["@deepseek-ai/dsh-base", "@deepseek-ai/dsh-web-app"]);
}

/// 最终目标依赖里，在生效的 node_modules 下无法解析成实际目录的包名（需重装）。
fn unresolvable_deps(target: &Value, nm: Option<&Path>) -> Vec<String> {
    let deps = deps_of(target);
    let mut out: Vec<String> = deps
        .keys()
        .filter(|name| match nm {
            Some(dir) => !dir.join(name).exists(),
            None => true,
        })
        .cloned()
        .collect();
    out.sort();
    out
}

/// 纯计划：给定源 home / 目标 home，算出要合并的清单与预览。
///
/// 分类口径（P3 / H4 共用）：新增 / 变更 / 已一致 / 桌面独有（跳过）。
/// `will_change=false` 表示重复导入无变化：调用方不应写 package.json、不重建链接。
fn build_plan_for(
    source_home: &Path,
    target_home: &Path,
    include_desktop_only: bool,
    include_bridge: bool,
    bridge_spec: Option<String>,
) -> PlanOutcome {
    let mut warnings: Vec<String> = Vec::new();
    let mut target =
        read_profile(target_home, TARGET_PROFILE).unwrap_or_else(default_profile_value);
    ensure_containers(&mut target);

    let target_deps = deps_of(&target);
    let mut target_bundles = bundles_of(&target);
    let mut skipped_desktop: Vec<String> = Vec::new();

    // 1) 汇总源 profile 的插件清单：desktop 优先，web 补充（同名以先出现者为准）。
    let mut desired: BTreeMap<String, PluginImportEntry> = BTreeMap::new();
    for profile in SOURCE_PROFILES {
        let Some(src) = read_profile(source_home, profile) else {
            warnings.push(format!("源 profile 不存在，已跳过：{profile}"));
            continue;
        };
        let deps = deps_of(&src);
        let bundles = bundles_of(&src);
        let names: std::collections::BTreeSet<String> =
            deps.keys().chain(bundles.iter()).cloned().collect();
        for name in names {
            if is_desktop_only(&name) && !include_desktop_only {
                if !skipped_desktop.contains(&name) {
                    skipped_desktop.push(name.clone());
                }
                continue;
            }
            if desired.contains_key(&name) {
                continue;
            }
            let spec = deps.get(&name).cloned().unwrap_or_default();
            let in_deps = deps.contains_key(&name);
            let in_bundles = bundles.contains(&name);
            let kind = match (in_deps, in_bundles) {
                (true, true) => "both",
                (true, false) => "dependency",
                (false, true) => "bundle",
                _ => "bundle",
            };
            desired.insert(
                name.clone(),
                PluginImportEntry {
                    name: name.clone(),
                    spec,
                    kind: kind.to_string(),
                    desktop_only: is_desktop_only(&name),
                    local_link: is_local_link(
                        &name,
                        deps.get(&name).map(String::as_str).unwrap_or(""),
                    ),
                    current_spec: None,
                    reason: None,
                },
            );
        }
    }

    // 2) dsh-multiver-bridge：只在目标缺失且可解析时补入（沿用 v0.4.1 行为）。
    let target_nm = profile_dir(target_home, TARGET_PROFILE).join("node_modules");
    let source_nm = profile_dir(source_home, "desktop").join("node_modules");
    if include_bridge
        && !target_deps.contains_key(BRIDGE_PKG)
        && !target_bundles.iter().any(|b| b == BRIDGE_PKG)
        && !desired.contains_key(BRIDGE_PKG)
    {
        // junction 只指向 desktop 的 node_modules；bridge 不在那里就解析不到。
        // 写进 bundles 只会让 dsh 每次启动报 "cannot resolve profile bundle"。
        let resolvable = if target_nm.exists() {
            target_nm.join(BRIDGE_PKG).exists()
        } else {
            source_nm.join(BRIDGE_PKG).exists()
        };
        if resolvable {
            desired.insert(
                BRIDGE_PKG.to_string(),
                PluginImportEntry {
                    name: BRIDGE_PKG.to_string(),
                    spec: bridge_spec.unwrap_or_else(|| "^0.2.1".to_string()),
                    kind: "both".to_string(),
                    desktop_only: false,
                    local_link: false,
                    current_spec: None,
                    reason: None,
                },
            );
        } else {
            warnings.push(
                "dsh-multiver-bridge 不在可解析的 node_modules 中（junction 只指向 desktop），已跳过；可在插件面板单独安装"
                    .to_string(),
            );
        }
    }

    // 3) 按目标现状分类：新增 / 变更 / 已一致。
    let mut add: Vec<PluginImportEntry> = Vec::new();
    let mut change: Vec<PluginImportEntry> = Vec::new();
    let mut already: Vec<String> = Vec::new();
    let mut local_links: Vec<String> = Vec::new();
    for (name, mut entry) in desired {
        if entry.local_link && !local_links.contains(&name) {
            local_links.push(name.clone());
        }
        let current_spec = target_deps.get(&name).cloned();
        let in_bundle = target_bundles.iter().any(|b| b == &name);
        let has_any = current_spec.is_some() || in_bundle;
        if !has_any {
            add.push(entry);
            continue;
        }
        let mut reasons: Vec<&str> = Vec::new();
        // 源只出现在 bundles（无依赖版本）时，不要求目标必须有 dependency。
        let spec_diff =
            !entry.spec.is_empty() && current_spec.as_deref() != Some(entry.spec.as_str());
        if spec_diff {
            reasons.push("依赖版本不同");
        }
        if !in_bundle {
            reasons.push("未加入 profile bundles");
        }
        if reasons.is_empty() {
            already.push(name);
        } else {
            entry.current_spec = current_spec;
            entry.reason = Some(reasons.join("；"));
            change.push(entry);
        }
    }

    // 4) 把新增/变更应用到目标清单（只改涉及的依赖与 bundles，其他内容不动）。
    for entry in add.iter().chain(change.iter()) {
        if !entry.spec.is_empty() {
            target["dependencies"][&entry.name] = Value::String(entry.spec.clone());
        }
        if !target_bundles.contains(&entry.name) {
            target_bundles.push(entry.name.clone());
        }
    }
    target["dsh"]["profile"]["bundles"] =
        Value::Array(target_bundles.iter().cloned().map(Value::String).collect());

    // 5) node_modules 动作：已存在则保持不变，否则链接到 desktop。
    let (action, from) = if target_nm.exists() {
        ("exists".to_string(), None)
    } else if source_nm.exists() {
        (
            "junction".to_string(),
            Some(source_nm.display().to_string()),
        )
    } else {
        warnings.push(
            "目标 web/node_modules 与源 desktop/node_modules 都不存在：清单已合并，但需在插件面板安装后才能激活"
                .to_string(),
        );
        ("install-needed".to_string(), None)
    };

    // 6) 导入后校验：按生效的 node_modules（目标已有，或将要链接到的源）检查可解析性。
    let check_nm = if target_nm.exists() {
        Some(target_nm.clone())
    } else if action == "junction" {
        Some(source_nm.clone())
    } else {
        None
    };
    let needs_reinstall = unresolvable_deps(&target, check_nm.as_deref());

    warnings.push(
        "导入的插件来自桌面版 DSH，可能与当前使用的 dsh 版本不兼容；不激活时可回滚或使用「允许此版本」"
            .to_string(),
    );
    let will_change = !add.is_empty() || !change.is_empty() || action == "junction";
    let preview = PluginImportPreview {
        source_home: source_home.display().to_string(),
        target_home: target_home.display().to_string(),
        target_profile: TARGET_PROFILE.to_string(),
        source_profiles: SOURCE_PROFILES.iter().map(|s| s.to_string()).collect(),
        add,
        change,
        already_present: already,
        skipped_desktop_only: skipped_desktop,
        local_links,
        needs_reinstall,
        node_modules_action: action,
        node_modules_from: from,
        will_change,
        warnings,
    };
    PlanOutcome { target, preview }
}

/// H2 用：desktop/web 源 profile 中尚未同步到目标 web 的插件名（新增 + 变更），
/// 与插件导入预览使用同一套分类口径（不含 bridge，不写盘）。
pub fn pending_import_names(source_home: &Path, target_home: &Path) -> Vec<String> {
    let out = build_plan_for(source_home, target_home, false, false, None);
    let mut names: Vec<String> = out
        .preview
        .add
        .iter()
        .chain(out.preview.change.iter())
        .map(|e| e.name.clone())
        .collect();
    names.sort();
    names.dedup();
    names
}
fn bridge_spec(manager_dir: &Path) -> Option<String> {
    let home = Dirs::new(Config::load(manager_dir).resolve_root(manager_dir)).home;
    let profile = read_profile(&home, TARGET_PROFILE)?;
    deps_of(&profile).get(BRIDGE_PKG).cloned()
}

struct Ctx {
    source_home: PathBuf,
    target_home: PathBuf,
}

fn resolve_ctx(manager_dir: &Path) -> Result<Ctx, String> {
    let cfg = Config::load(manager_dir);
    let official = crate::paths::official_dsh_home()
        .ok_or_else(|| "未找到官方 DSH 目录（~/.dsh）；请先运行一次桌面版 DSH".to_string())?;
    let target_home = if cfg.use_official_dsh_home {
        official.clone()
    } else {
        Dirs::new(cfg.resolve_root(manager_dir)).home
    };
    Ok(Ctx {
        source_home: official,
        target_home,
    })
}

pub fn preview(
    manager_dir: &Path,
    include_desktop_only: bool,
    include_bridge: bool,
) -> Result<PluginImportPreview, String> {
    let ctx = resolve_ctx(manager_dir)?;
    let out = build_plan_for(
        &ctx.source_home,
        &ctx.target_home,
        include_desktop_only,
        include_bridge,
        bridge_spec(manager_dir),
    );
    Ok(out.preview)
}

/// 应用导入：备份 → 建 junction（如需）→ 写 package.json。
pub fn apply(
    manager_dir: &Path,
    include_desktop_only: bool,
    include_bridge: bool,
) -> Result<PluginImportResult, String> {
    let ctx = resolve_ctx(manager_dir)?;
    let out = build_plan_for(
        &ctx.source_home,
        &ctx.target_home,
        include_desktop_only,
        include_bridge,
        bridge_spec(manager_dir),
    );
    apply_outcome(&ctx.target_home, out)
}

fn apply_outcome(target_home: &Path, out: PlanOutcome) -> Result<PluginImportResult, String> {
    let target_dir = profile_dir(target_home, TARGET_PROFILE);
    let target_pkg = target_dir.join("package.json");
    let added: Vec<String> = out.preview.add.iter().map(|e| e.name.clone()).collect();
    let changed_names: Vec<String> = out.preview.change.iter().map(|e| e.name.clone()).collect();
    let already_consistent = out.preview.already_present.clone();
    let skipped_desktop_only = out.preview.skipped_desktop_only.clone();
    let manifest_changed = !added.is_empty() || !changed_names.is_empty();
    let need_junction = out.preview.node_modules_action == "junction";
    let mut warnings = out.preview.warnings.clone();

    // 幂等：清单无变化且不需要建链接 → 不写 package.json、不重建链接、不产生新备份。
    if !manifest_changed && !need_junction {
        return Ok(PluginImportResult {
            applied: Vec::new(),
            added,
            changed_plugins: changed_names,
            already_consistent,
            skipped_desktop_only,
            needs_reinstall: out.preview.needs_reinstall.clone(),
            changed: false,
            backup: String::new(),
            node_modules: "保持不变".to_string(),
            warnings,
        });
    }

    std::fs::create_dir_all(&target_dir).map_err(|e| format!("创建 web profile 失败：{e}"))?;

    // 1) 备份原 package.json（先备份，后续失败可恢复）。时间戳带毫秒，避免同秒覆盖历史备份。
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let ts = format!(
        "{}-{:03}",
        crate::logging::stamp_compact(now.as_secs()),
        now.subsec_millis()
    );
    let backup_dir = target_home
        .join("backup")
        .join(format!("plugin-import-{ts}"));
    std::fs::create_dir_all(&backup_dir).map_err(|e| format!("创建备份目录失败：{e}"))?;
    let backup_pkg = backup_dir.join("web-package.json");
    let package_existed = target_pkg.exists();
    if package_existed {
        std::fs::copy(&target_pkg, &backup_pkg)
            .map_err(|e| format!("备份 web/package.json 失败：{e}"))?;
    }

    // 2) node_modules junction（失败则还原备份并报错）
    let mut nm_msg = "保持不变".to_string();
    let mut junction_created = false;
    if need_junction {
        if let Some(from) = out.preview.node_modules_from.as_deref() {
            let link = target_dir.join("node_modules");
            if let Err(e) = create_junction(&link, Path::new(from)) {
                if package_existed {
                    restore_backup(&target_pkg, &backup_pkg);
                }
                return Err(format!("{e}（package.json 未改动）"));
            }
            junction_created = true;
            nm_msg = format!("已链接到 {from}");
        }
    }

    // 3) 写回滚状态
    let state = json!({
        "backup": backup_pkg.display().to_string(),
        "package_existed": package_existed,
        "target": target_pkg.display().to_string(),
        "junction_created": junction_created,
        "junction": target_dir.join("node_modules").display().to_string(),
        "at": crate::logging::now_secs(),
    });
    let state_path = target_home.join("state").join("plugin-import.json");
    if let Some(parent) = state_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(
        &state_path,
        serde_json::to_string_pretty(&state).unwrap_or_default(),
    );

    // 4) 只有清单变化才写 package.json
    if manifest_changed {
        let text = serde_json::to_string_pretty(&out.target).map_err(|e| e.to_string())?;
        if let Err(e) = std::fs::write(&target_pkg, text) {
            // 写失败：撤销本次新建的链接、还原 package.json、清掉状态，避免留下半套改动。
            if junction_created {
                let _ = remove_link(&target_dir.join("node_modules"));
            }
            if package_existed {
                restore_backup(&target_pkg, &backup_pkg);
            }
            let _ = std::fs::remove_file(&state_path);
            return Err(format!("写入 web/package.json 失败：{e}"));
        }
    }

    // 5) 导入后校验：以实际生效的 node_modules 为准，列出不可解析的依赖（需重装）。
    let target_nm = target_dir.join("node_modules");
    let effective_nm = if target_nm.exists() {
        Some(target_nm)
    } else {
        out.preview
            .node_modules_from
            .as_deref()
            .map(PathBuf::from)
            .filter(|p| p.exists())
    };
    let needs_reinstall = unresolvable_deps(&out.target, effective_nm.as_deref());
    if !needs_reinstall.is_empty() {
        warnings.push(format!(
            "以下依赖在 node_modules 中无法解析，需在插件面板重装：{}",
            needs_reinstall.join(", ")
        ));
    }

    let mut applied = added.clone();
    applied.extend(changed_names.iter().cloned());
    Ok(PluginImportResult {
        applied,
        added,
        changed_plugins: changed_names,
        already_consistent,
        skipped_desktop_only,
        needs_reinstall,
        changed: true,
        backup: if package_existed {
            backup_pkg.display().to_string()
        } else {
            String::new()
        },
        node_modules: nm_msg,
        warnings,
    })
}
/// 回滚上一次导入：删 junction（若由本次创建）并恢复 package.json。
pub fn rollback(manager_dir: &Path) -> Result<String, String> {
    let ctx = resolve_ctx(manager_dir)?;
    let state_path = ctx.target_home.join("state").join("plugin-import.json");
    let text =
        std::fs::read_to_string(&state_path).map_err(|_| "没有可回滚的导入记录".to_string())?;
    let state: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;

    if state.get("junction_created").and_then(|v| v.as_bool()) == Some(true) {
        if let Some(junction) = state.get("junction").and_then(|v| v.as_str()) {
            let p = Path::new(junction);
            if p.exists() {
                remove_link(p).map_err(|e| format!("删除链接失败：{e}"))?;
            }
        }
    }
    if let Some(backup) = state.get("backup").and_then(|v| v.as_str()) {
        let b = Path::new(backup);
        let target = state
            .get("target")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "回滚记录缺少目标路径".to_string())?;
        if b.exists() {
            std::fs::copy(b, target).map_err(|e| format!("恢复 package.json 失败：{e}"))?;
        } else {
            let _ = std::fs::remove_file(target);
        }
    }
    let _ = std::fs::remove_file(&state_path);
    Ok("已回滚上一次插件导入".to_string())
}

fn restore_backup(target: &Path, backup: &Path) {
    if backup.exists() {
        let _ = std::fs::copy(backup, target);
    }
}

#[cfg(windows)]
pub(crate) fn create_junction(link: &Path, target: &Path) -> Result<(), String> {
    if link.exists() {
        return Ok(());
    }
    let out = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .map_err(|e| format!("创建 junction 失败：{e}"))?;
    if !out.status.success() {
        return Err(format!(
            "创建 junction 失败：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn create_junction(link: &Path, target: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, link).map_err(|e| format!("创建符号链接失败：{e}"))
}

/// 删除目录链接：Windows 用 remove_dir（junction），Unix 用 remove_file（symlink）。
#[cfg(windows)]
fn remove_link(path: &Path) -> std::io::Result<()> {
    std::fs::remove_dir(path)
}

#[cfg(not(windows))]
fn remove_link(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "dsh-plugin-import-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_profile(home: &Path, profile: &str, deps: &[(&str, &str)], bundles: &[&str]) {
        let dir = profile_dir(home, profile);
        std::fs::create_dir_all(&dir).unwrap();
        let mut d = serde_json::Map::new();
        for (k, v) in deps {
            d.insert(k.to_string(), Value::String(v.to_string()));
        }
        let v = json!({ "name": format!("dsh-profile-{profile}"), "private": true,
            "dependencies": d,
            "dsh": { "profile": { "bundles": bundles } } });
        std::fs::write(
            dir.join("package.json"),
            serde_json::to_string_pretty(&v).unwrap(),
        )
        .unwrap();
    }

    fn sample_homes(tag: &str) -> (PathBuf, PathBuf) {
        let base = tmp(tag);
        let src = base.join("official");
        let tgt = base.join("shared");
        write_profile(
            &src,
            "desktop",
            &[
                ("dsh-a", "^1.0.0"),
                ("dsh-b", "link:E:/local/b"),
                ("@deepseek-ai/dsh-experimental-x", "^0.1.0"),
            ],
            &[
                "@deepseek-ai/dsh-base",
                "dsh-a",
                "dsh-b",
                "@deepseek-ai/dsh-experimental-x",
            ],
        );
        write_profile(&src, "web", &[("dsh-c", "^2.0.0")], &["dsh-c"]);
        std::fs::create_dir_all(profile_dir(&src, "desktop").join("node_modules")).unwrap();
        write_profile(&tgt, "web", &[("dsh-a", "^1.0.0")], &["dsh-a"]);
        (src, tgt)
    }

    #[test]
    fn plan_merges_and_skips_desktop_only() {
        let (src, tgt) = sample_homes("plan");
        let out = build_plan_for(&src, &tgt, false, false, None);
        let names: Vec<&str> = out.preview.add.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"dsh-b"), "{names:?}");
        assert!(names.contains(&"dsh-c"), "{names:?}");
        assert!(
            !names.contains(&"@deepseek-ai/dsh-experimental-x"),
            "{names:?}"
        );
        assert!(out
            .preview
            .skipped_desktop_only
            .contains(&"@deepseek-ai/dsh-experimental-x".to_string()));
        assert!(out.preview.already_present.contains(&"dsh-a".to_string()));
        assert!(out.preview.local_links.contains(&"dsh-b".to_string()));
        let bundles = bundles_of(&out.target);
        assert!(bundles.contains(&"dsh-b".to_string()));
        assert!(bundles.contains(&"dsh-c".to_string()));
        assert!(!bundles.contains(&"@deepseek-ai/dsh-experimental-x".to_string()));
        assert_eq!(out.preview.node_modules_action, "junction");
        let _ = std::fs::remove_dir_all(src.parent().unwrap());
    }

    #[test]
    fn plan_can_include_desktop_only_and_bridge() {
        let (src, tgt) = sample_homes("include");
        // bridge 必须能在 junction 指向的 desktop node_modules 里解析，才会被加入。
        std::fs::create_dir_all(
            profile_dir(&src, "desktop")
                .join("node_modules")
                .join(BRIDGE_PKG),
        )
        .unwrap();
        let out = build_plan_for(&src, &tgt, true, true, Some("^0.2.2".to_string()));
        let names: Vec<&str> = out.preview.add.iter().map(|e| e.name.as_str()).collect();
        assert!(
            names.contains(&"@deepseek-ai/dsh-experimental-x"),
            "{names:?}"
        );
        assert!(names.contains(&BRIDGE_PKG), "{names:?}");
        let deps = deps_of(&out.target);
        assert_eq!(deps.get(BRIDGE_PKG).map(|s| s.as_str()), Some("^0.2.2"));
        let _ = std::fs::remove_dir_all(src.parent().unwrap());
    }

    #[test]
    fn plan_skips_bridge_when_not_resolvable() {
        let (src, tgt) = sample_homes("bridge-missing");
        let out = build_plan_for(&src, &tgt, false, true, None);
        let names: Vec<&str> = out.preview.add.iter().map(|e| e.name.as_str()).collect();
        assert!(!names.contains(&BRIDGE_PKG), "{names:?}");
        assert!(
            out.preview.warnings.iter().any(|w| w.contains("bridge")),
            "{:?}",
            out.preview.warnings
        );
        let _ = std::fs::remove_dir_all(src.parent().unwrap());
    }

    #[test]
    fn apply_creates_junction_and_rollback_restores() {
        let (src, tgt) = sample_homes("apply");
        let out = build_plan_for(&src, &tgt, false, false, None);
        let res = apply_outcome(&tgt, out).unwrap();
        let pkg = profile_dir(&tgt, "web").join("package.json");
        let merged: Value = serde_json::from_str(&std::fs::read_to_string(&pkg).unwrap()).unwrap();
        assert!(deps_of(&merged).contains_key("dsh-b"));
        assert!(profile_dir(&tgt, "web").join("node_modules").exists());
        assert!(Path::new(&res.backup).exists());
        let state_dir = tgt.join("state");
        assert!(state_dir.join("plugin-import.json").exists());

        let msg = {
            // rollback 依赖 resolve_ctx，这里直接按状态文件内容回滚
            let state: Value = serde_json::from_str(
                &std::fs::read_to_string(state_dir.join("plugin-import.json")).unwrap(),
            )
            .unwrap();
            let junction = state.get("junction").unwrap().as_str().unwrap().to_string();
            if Path::new(&junction).exists() {
                remove_link(Path::new(&junction)).unwrap();
            }
            let backup = state.get("backup").unwrap().as_str().unwrap().to_string();
            std::fs::copy(&backup, &pkg).unwrap();
            "rolled back"
        };
        assert_eq!(msg, "rolled back");
        let restored: Value =
            serde_json::from_str(&std::fs::read_to_string(&pkg).unwrap()).unwrap();
        assert!(!deps_of(&restored).contains_key("dsh-b"));
        assert!(!profile_dir(&tgt, "web").join("node_modules").exists());
        let _ = std::fs::remove_dir_all(src.parent().unwrap());
    }
}

#[cfg(test)]
mod h4_classification_tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "dsh-plugin-h4-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_profile(home: &Path, profile: &str, deps: &[(&str, &str)], bundles: &[&str]) {
        let dir = profile_dir(home, profile);
        std::fs::create_dir_all(&dir).unwrap();
        let mut d = serde_json::Map::new();
        for (k, v) in deps {
            d.insert(k.to_string(), Value::String(v.to_string()));
        }
        let v = json!({ "name": format!("dsh-profile-{profile}"), "private": true,
            "dependencies": d,
            "dsh": { "profile": { "bundles": bundles } } });
        std::fs::write(
            dir.join("package.json"),
            serde_json::to_string_pretty(&v).unwrap(),
        )
        .unwrap();
    }

    fn setup(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let base = tmp(tag);
        let src = base.join("official");
        let tgt = base.join("shared");
        write_profile(
            &src,
            "desktop",
            &[
                ("pkg-new", "^1.0.0"),
                ("pkg-changed", "^2.0.0"),
                ("pkg-same", "^1.0.0"),
                ("@deepseek-ai/dsh-experimental-x", "^0.1.0"),
            ],
            &[
                "@deepseek-ai/dsh-base",
                "pkg-new",
                "pkg-changed",
                "pkg-same",
                "@deepseek-ai/dsh-experimental-x",
            ],
        );
        write_profile(&src, "web", &[], &["@deepseek-ai/dsh-web-app"]);
        let src_nm = profile_dir(&src, "desktop").join("node_modules");
        for pkg in ["pkg-new", "pkg-changed", "pkg-same"] {
            std::fs::create_dir_all(src_nm.join(pkg)).unwrap();
        }
        write_profile(
            &tgt,
            "web",
            &[("pkg-changed", "^1.0.0"), ("pkg-same", "^1.0.0")],
            &[
                "@deepseek-ai/dsh-base",
                "@deepseek-ai/dsh-web-app",
                "pkg-changed",
                "pkg-same",
            ],
        );
        (base, src, tgt)
    }

    #[test]
    fn preview_classifies_add_change_consistent_and_desktop_only() {
        let (base, src, tgt) = setup("classify");
        let out = build_plan_for(&src, &tgt, false, false, None);
        let add: Vec<&str> = out.preview.add.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(add, vec!["pkg-new"], "add={add:?}");
        let change: Vec<&str> = out.preview.change.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(change, vec!["pkg-changed"], "change={change:?}");
        let ch = &out.preview.change[0];
        assert_eq!(ch.current_spec.as_deref(), Some("^1.0.0"));
        assert_eq!(ch.spec, "^2.0.0");
        assert!(ch.reason.as_deref().unwrap_or("").contains("依赖版本"));
        assert!(out
            .preview
            .already_present
            .contains(&"pkg-same".to_string()));
        assert!(out
            .preview
            .skipped_desktop_only
            .contains(&"@deepseek-ai/dsh-experimental-x".to_string()));
        assert!(out.preview.will_change);
        assert!(
            out.preview.needs_reinstall.is_empty(),
            "{:?}",
            out.preview.needs_reinstall
        );
        assert_eq!(
            deps_of(&out.target).get("pkg-new").map(String::as_str),
            Some("^1.0.0")
        );
        assert_eq!(
            deps_of(&out.target).get("pkg-changed").map(String::as_str),
            Some("^2.0.0")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn missing_bundle_membership_is_a_change() {
        let (base, src, tgt) = setup("bundle");
        // 依赖版本已一致，但 pkg-same 不在 web bundles 中 → 判为变更。
        write_profile(
            &tgt,
            "web",
            &[
                ("pkg-new", "^1.0.0"),
                ("pkg-changed", "^2.0.0"),
                ("pkg-same", "^1.0.0"),
            ],
            &[
                "@deepseek-ai/dsh-base",
                "@deepseek-ai/dsh-web-app",
                "pkg-new",
                "pkg-changed",
            ],
        );
        let out = build_plan_for(&src, &tgt, false, false, None);
        assert!(out.preview.add.is_empty());
        assert_eq!(out.preview.change.len(), 1);
        assert_eq!(out.preview.change[0].name, "pkg-same");
        assert!(out.preview.change[0]
            .reason
            .as_deref()
            .unwrap_or("")
            .contains("bundles"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn second_apply_is_idempotent_and_keeps_files_untouched() {
        let (base, src, tgt) = setup("idem");
        let out1 = build_plan_for(&src, &tgt, false, false, None);
        let res1 = apply_outcome(&tgt, out1).unwrap();
        assert!(res1.changed);
        assert_eq!(res1.added, vec!["pkg-new".to_string()]);
        assert_eq!(res1.changed_plugins, vec!["pkg-changed".to_string()]);
        let pkg = profile_dir(&tgt, "web").join("package.json");
        let state = tgt.join("state").join("plugin-import.json");
        let pkg_bytes_1 = std::fs::read(&pkg).unwrap();
        let state_bytes_1 = std::fs::read(&state).unwrap();
        let pkg_mtime_1 = std::fs::metadata(&pkg).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));

        let out2 = build_plan_for(&src, &tgt, false, false, None);
        assert!(out2.preview.add.is_empty());
        assert!(out2.preview.change.is_empty());
        assert!(!out2.preview.will_change);
        assert_eq!(out2.preview.node_modules_action, "exists");
        let res2 = apply_outcome(&tgt, out2).unwrap();
        assert!(!res2.changed);
        assert!(res2.backup.is_empty());
        assert_eq!(
            std::fs::read(&pkg).unwrap(),
            pkg_bytes_1,
            "无变化时不得重写 package.json"
        );
        assert_eq!(
            std::fs::metadata(&pkg).unwrap().modified().unwrap(),
            pkg_mtime_1
        );
        assert_eq!(
            std::fs::read(&state).unwrap(),
            state_bytes_1,
            "无变化时不得覆盖回滚状态"
        );
        assert!(profile_dir(&tgt, "web").join("node_modules").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn unresolvable_deps_are_reported_as_needs_reinstall() {
        let base = tmp("reinstall");
        let src = base.join("official");
        let tgt = base.join("shared");
        write_profile(
            &src,
            "desktop",
            &[("pkg-ok", "^1.0.0"), ("pkg-missing", "^1.0.0")],
            &["@deepseek-ai/dsh-base", "pkg-ok", "pkg-missing"],
        );
        std::fs::create_dir_all(
            profile_dir(&src, "desktop")
                .join("node_modules")
                .join("pkg-ok"),
        )
        .unwrap();
        write_profile(
            &tgt,
            "web",
            &[],
            &["@deepseek-ai/dsh-base", "@deepseek-ai/dsh-web-app"],
        );
        let out = build_plan_for(&src, &tgt, false, false, None);
        assert_eq!(out.preview.add.len(), 2);
        assert_eq!(out.preview.needs_reinstall, vec!["pkg-missing".to_string()]);
        // 装上缺失包后复检不再报需重装
        std::fs::create_dir_all(
            profile_dir(&src, "desktop")
                .join("node_modules")
                .join("pkg-missing"),
        )
        .unwrap();
        let out = build_plan_for(&src, &tgt, false, false, None);
        assert!(
            out.preview.needs_reinstall.is_empty(),
            "{:?}",
            out.preview.needs_reinstall
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
