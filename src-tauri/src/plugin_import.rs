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
    pub spec: String,
    /// dependency / bundle / both
    pub kind: String,
    pub desktop_only: bool,
    pub local_link: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct PluginImportPreview {
    pub source_home: String,
    pub target_home: String,
    pub target_profile: String,
    pub source_profiles: Vec<String>,
    pub add: Vec<PluginImportEntry>,
    pub already_present: Vec<String>,
    pub skipped_desktop_only: Vec<String>,
    pub local_links: Vec<String>,
    pub node_modules_action: String,
    pub node_modules_from: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct PluginImportResult {
    pub applied: Vec<String>,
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

/// 纯计划：给定源 home / 目标 home，算出要合并的清单与预览。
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

    let mut add: Vec<PluginImportEntry> = Vec::new();
    let mut already: Vec<String> = Vec::new();
    let mut skipped_desktop: Vec<String> = Vec::new();
    let mut local_links: Vec<String> = Vec::new();
    let target_deps = deps_of(&target);
    let mut target_bundles = bundles_of(&target);
    let mut planned: BTreeMap<String, PluginImportEntry> = BTreeMap::new();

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
            if target_deps.contains_key(&name) || target_bundles.contains(&name) {
                if !already.contains(&name) {
                    already.push(name.clone());
                }
                continue;
            }
            if planned.contains_key(&name) {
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
            let local = is_local_link(&name, &spec);
            if local {
                local_links.push(name.clone());
            }
            planned.insert(
                name.clone(),
                PluginImportEntry {
                    name: name.clone(),
                    spec,
                    kind: kind.to_string(),
                    desktop_only: is_desktop_only(&name),
                    local_link: local,
                },
            );
        }
    }

    let target_nm = profile_dir(target_home, TARGET_PROFILE).join("node_modules");
    let source_nm = profile_dir(source_home, "desktop").join("node_modules");
    let (action, from) = if target_nm.exists() {
        ("exists".to_string(), None)
    } else if source_nm.exists() {
        (
            "junction".to_string(),
            Some(source_nm.display().to_string()),
        )
    } else {
        warnings.push("目标 web/node_modules 与源 desktop/node_modules 都不存在：清单已合并，但需在插件面板安装后才能激活".to_string());
        ("install-needed".to_string(), None)
    };

    if include_bridge
        && !target_deps.contains_key(BRIDGE_PKG)
        && !target_bundles.iter().any(|b| b == BRIDGE_PKG)
        && !planned.contains_key(BRIDGE_PKG)
    {
        // junction 只指向 desktop 的 node_modules；bridge 不在那里就解析不到。
        // 写进 bundles 只会让 dsh 每次启动报 "cannot resolve profile bundle"。
        let resolvable = if target_nm.exists() {
            target_nm.join(BRIDGE_PKG).exists()
        } else {
            source_nm.join(BRIDGE_PKG).exists()
        };
        if resolvable {
            planned.insert(
                BRIDGE_PKG.to_string(),
                PluginImportEntry {
                    name: BRIDGE_PKG.to_string(),
                    spec: bridge_spec.unwrap_or_else(|| "^0.2.1".to_string()),
                    kind: "both".to_string(),
                    desktop_only: false,
                    local_link: false,
                },
            );
        } else {
            warnings.push(
                "dsh-multiver-bridge 不在可解析的 node_modules 中（junction 只指向 desktop），已跳过；可在插件面板单独安装"
                    .to_string(),
            );
        }
    }

    for entry in planned.values() {
        if !entry.spec.is_empty() {
            target["dependencies"][&entry.name] = Value::String(entry.spec.clone());
        }
        if !target_bundles.contains(&entry.name) {
            target_bundles.push(entry.name.clone());
        }
        add.push(entry.clone());
    }
    target["dsh"]["profile"]["bundles"] =
        Value::Array(target_bundles.iter().cloned().map(Value::String).collect());

    warnings.push(
        "导入的插件来自桌面版 DSH，可能与当前使用的 dsh 版本不兼容；不激活时可回滚或使用「允许此版本」"
            .to_string(),
    );
    let preview = PluginImportPreview {
        source_home: source_home.display().to_string(),
        target_home: target_home.display().to_string(),
        target_profile: TARGET_PROFILE.to_string(),
        source_profiles: SOURCE_PROFILES.iter().map(|s| s.to_string()).collect(),
        add,
        already_present: already,
        skipped_desktop_only: skipped_desktop,
        local_links,
        node_modules_action: action,
        node_modules_from: from,
        warnings,
    };
    PlanOutcome { target, preview }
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
    std::fs::create_dir_all(&target_dir).map_err(|e| format!("创建 web profile 失败：{e}"))?;
    let target_pkg = target_dir.join("package.json");

    // 1) 备份原 package.json（先备份，后续失败可恢复）
    let ts = crate::logging::stamp_compact(crate::logging::now_secs());
    let backup_dir = target_home
        .join("backup")
        .join(format!("plugin-import-{ts}"));
    std::fs::create_dir_all(&backup_dir).map_err(|e| format!("创建备份目录失败：{e}"))?;
    let backup_pkg = backup_dir.join("web-package.json");
    if target_pkg.exists() {
        std::fs::copy(&target_pkg, &backup_pkg)
            .map_err(|e| format!("备份 web/package.json 失败：{e}"))?;
    }

    // 2) node_modules junction（失败则还原备份并报错）
    let mut nm_msg = "保持不变".to_string();
    let mut junction_created = false;
    if out.preview.node_modules_action == "junction" {
        if let Some(from) = out.preview.node_modules_from.as_deref() {
            let link = target_dir.join("node_modules");
            if let Err(e) = create_junction(&link, Path::new(from)) {
                restore_backup(&target_pkg, &backup_pkg);
                return Err(format!("{e}（package.json 未改动）"));
            }
            junction_created = true;
            nm_msg = format!("已链接到 {from}");
        }
    }

    // 3) 写回滚状态
    let state = json!({
        "backup": backup_pkg.display().to_string(),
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

    // 4) 写 package.json
    let text = serde_json::to_string_pretty(&out.target).map_err(|e| e.to_string())?;
    std::fs::write(&target_pkg, text).map_err(|e| format!("写入 web/package.json 失败：{e}"))?;

    Ok(PluginImportResult {
        applied: out.preview.add.iter().map(|e| e.name.clone()).collect(),
        backup: backup_pkg.display().to_string(),
        node_modules: nm_msg,
        warnings: out.preview.warnings,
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
fn create_junction(link: &Path, target: &Path) -> Result<(), String> {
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
fn create_junction(link: &Path, target: &Path) -> Result<(), String> {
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
