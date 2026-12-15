use serde::Serialize;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default, specta::Type)]
pub struct HealthSummary {
    pub scanned: usize,
    pub stale: usize,
    pub dangling: usize,
    pub duplicate: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, specta::Type)]
pub struct HealthIssue {
    pub kind: String,
    pub package: String,
    pub source_version: Option<String>,
    pub target: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, specta::Type)]
pub struct SharedHomeHealth {
    pub home: String,
    pub current_version: String,
    pub summary: HealthSummary,
    /// 旧版只读扫描结果（stale / dangling / duplicate 链接），保留兼容。
    pub issues: Vec<HealthIssue>,
    /// v0.4.2 H2：可操作清单（检测项 → 原因 / 风险 / 建议 / 动作）。
    pub items: Vec<HealthItem>,
}

/// H2 健康检查清单项。
#[derive(Debug, Clone, Serialize, PartialEq, Eq, specta::Type)]
pub struct HealthItem {
    /// 稳定标识（用于前端 key 与测试断言）。
    pub id: String,
    /// storages_split / node_modules / plugin_sync / cleanup / local_packages / incompatible / disk_io
    pub category: String,
    /// error / warning / info
    pub severity: String,
    pub title: String,
    /// 原因：检测到了什么。
    pub reason: String,
    /// 风险：不处理会怎样。
    pub risk: String,
    /// 建议：如何修复（含不自动处理的说明）。
    pub suggestion: String,
    /// 动作 id：open_storages_split / rebuild_node_modules / open_plugin_import / recycle_webview /
    /// recycle_idle_home / empty_trash / move_sensevoice_model / restore_sensevoice_model / open_plugin_panel；
    /// 空字符串表示只展示指引。
    pub action: String,
    pub action_label: String,
    /// 破坏性动作：前端必须先二次确认。
    pub secondary: bool,
    /// 动作目标（如 webview 相对路径）。
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LinkRecord {
    package: String,
    target: String,
    source_version: Option<String>,
    exists: bool,
}

pub fn scan(home: &Path, current_version: &str) -> SharedHomeHealth {
    let nm = home.join("profiles").join("node_modules");
    let mut links = Vec::new();
    collect_links(&nm, &mut links);
    analyze(home, current_version, links)
}

fn collect_links(nm: &Path, out: &mut Vec<LinkRecord>) {
    let Ok(entries) = std::fs::read_dir(nm) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('@') && !is_reparse_point(&path) {
            if let Ok(children) = std::fs::read_dir(&path) {
                for child in children.flatten() {
                    let child_path = child.path();
                    if is_reparse_point(&child_path) {
                        let package = format!("{}/{}", name, child.file_name().to_string_lossy());
                        push_link(&package, &child_path, out);
                    }
                }
            }
        } else if is_reparse_point(&path) {
            push_link(&name, &path, out);
        }
    }
}

fn push_link(package: &str, path: &Path, out: &mut Vec<LinkRecord>) {
    let Ok(target) = std::fs::read_link(path) else {
        return;
    };
    let target_string = target.to_string_lossy().to_string();
    let source_version = version_from_target(&target);
    let exists = target.exists();
    out.push(LinkRecord {
        package: package.to_string(),
        target: target_string,
        source_version,
        exists,
    });
}

fn version_from_target(target: &Path) -> Option<String> {
    let parts: Vec<String> = target
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    let idx = parts
        .iter()
        .position(|p| p.eq_ignore_ascii_case("versions"))?;
    parts.get(idx + 1).cloned()
}

fn analyze(home: &Path, current_version: &str, links: Vec<LinkRecord>) -> SharedHomeHealth {
    let mut issues = Vec::new();
    let mut summary = HealthSummary {
        scanned: links.len(),
        ..Default::default()
    };
    let mut by_package: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for link in &links {
        if !seen.insert((link.package.clone(), link.target.clone())) {
            continue;
        }
        if let Some(v) = &link.source_version {
            by_package
                .entry(link.package.clone())
                .or_default()
                .insert(v.clone());
        }
        if !link.exists {
            summary.dangling += 1;
            issues.push(HealthIssue {
                kind: "dangling_junction".into(),
                package: link.package.clone(),
                source_version: link.source_version.clone(),
                target: Some(link.target.clone()),
                detail: "链接目标已不存在".into(),
            });
        }
        if let Some(v) = &link.source_version {
            if v != current_version {
                summary.stale += 1;
                issues.push(HealthIssue {
                    kind: "stale_junction".into(),
                    package: link.package.clone(),
                    source_version: Some(v.clone()),
                    target: Some(link.target.clone()),
                    detail: format!("链接来自 DSH {}，当前运行 {}", v, current_version),
                });
            }
        }
    }
    for (package, versions) in by_package {
        if versions.len() > 1 {
            summary.duplicate += 1;
            issues.push(HealthIssue {
                kind: "duplicate_source".into(),
                package,
                source_version: None,
                target: None,
                detail: format!(
                    "同一包同时来自多个 DSH 版本：{}",
                    versions.into_iter().collect::<Vec<_>>().join(", ")
                ),
            });
        }
    }
    issues.sort_by(|a, b| a.package.cmp(&b.package).then(a.kind.cmp(&b.kind)));
    SharedHomeHealth {
        home: home.to_string_lossy().to_string(),
        current_version: current_version.to_string(),
        summary,
        issues,
        items: Vec::new(),
    }
}

// ───────────────────────── v0.4.2 H2 / I3：可操作健康检查清单 ─────────────────────────

fn read_json(path: &Path) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn profile_plugin_names(home: &Path, profile: &str) -> Vec<String> {
    let Some(v) = read_json(&home.join("profiles").join(profile).join("package.json")) else {
        return Vec::new();
    };
    let mut out: BTreeSet<String> = BTreeSet::new();
    if let Some(deps) = v.get("dependencies").and_then(|d| d.as_object()) {
        for k in deps.keys() {
            out.insert(k.clone());
        }
    }
    if let Some(arr) = v.pointer("/dsh/profile/bundles").and_then(|b| b.as_array()) {
        for x in arr {
            if let Some(s) = x.as_str() {
                out.insert(s.to_string());
            }
        }
    }
    out.into_iter().collect()
}

fn find_profile_pkg_json(home: &Path, profile: &str, pkg: &str) -> Option<PathBuf> {
    let a = home
        .join("profiles")
        .join(profile)
        .join("node_modules")
        .join(pkg)
        .join("package.json");
    if a.exists() {
        return Some(a);
    }
    let b = home
        .join("profiles")
        .join("node_modules")
        .join(pkg)
        .join("package.json");
    if b.exists() {
        return Some(b);
    }
    None
}

fn compat_range_of(pkg: &serde_json::Value) -> Option<String> {
    pkg.pointer("/dsh/compatibility/dsh")
        .and_then(|v| v.as_str())
        .or_else(|| pkg.pointer("/engines/dsh").and_then(|v| v.as_str()))
        .or_else(|| {
            pkg.pointer("/dshhub/compatibility/dsh")
                .and_then(|v| v.as_str())
        })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn is_version_exempt(home: &Path, profile: &str, name: &str, version: &str, runtime: &str) -> bool {
    let v = read_json(
        &home
            .join("profiles")
            .join(profile)
            .join("compatibility.json"),
    );
    v.and_then(|x| x.get(format!("{name}@{version}")).cloned())
        .and_then(|a| a.as_array().cloned())
        .map(|arr| arr.iter().any(|x| x.as_str() == Some(runtime)))
        .unwrap_or(false)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<String>,
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let s = raw.trim().trim_start_matches('v');
    let s = s.split('+').next().unwrap_or(s);
    let (core, pre_part) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    let pre = pre_part
        .map(|p| p.split('.').map(|x| x.to_string()).collect())
        .unwrap_or_default();
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

fn cmp_pre(a: &[String], b: &[String]) -> Ordering {
    if a.is_empty() && b.is_empty() {
        return Ordering::Equal;
    }
    if a.is_empty() {
        return Ordering::Greater;
    }
    if b.is_empty() {
        return Ordering::Less;
    }
    for (x, y) in a.iter().zip(b.iter()) {
        let nx = x.parse::<u64>();
        let ny = y.parse::<u64>();
        let ord = match (nx, ny) {
            (Ok(ix), Ok(iy)) => ix.cmp(&iy),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => x.cmp(y),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

fn cmp_semver(a: &SemVer, b: &SemVer) -> Ordering {
    (a.major, a.minor, a.patch)
        .cmp(&(b.major, b.minor, b.patch))
        .then_with(|| cmp_pre(&a.pre, &b.pre))
}

fn plain_ver(major: u64, minor: u64, patch: u64) -> SemVer {
    SemVer {
        major,
        minor,
        patch,
        pre: Vec::new(),
    }
}

#[derive(Debug, Clone)]
struct PartialVer {
    major: Option<u64>,
    minor: Option<u64>,
    patch: Option<u64>,
    pre: Vec<String>,
}

fn parse_partial_part(tok: &str) -> Option<Option<u64>> {
    let t = tok.trim();
    if t.is_empty() || matches!(t, "x" | "X" | "*") {
        return Some(None);
    }
    t.parse::<u64>().ok().map(Some)
}

/// 解析可能带通配符/缺省分量的版本（如 `1`、`1.2`、`1.x`、`1.2.x`）。
fn parse_partial(raw: &str) -> Option<PartialVer> {
    let s = raw.trim().trim_start_matches('v');
    if s.is_empty() {
        return None;
    }
    let s = s.split('+').next().unwrap_or(s);
    let (core, pre_part) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let mut parts = core.split('.');
    let major = parse_partial_part(parts.next()?)?;
    let minor = match parts.next() {
        Some(t) => parse_partial_part(t)?,
        None => None,
    };
    let patch = match parts.next() {
        Some(t) => parse_partial_part(t)?,
        None => None,
    };
    // 一旦某段是通配符/缺省，后续段按缺省处理（1.x.3 视为 1.x）。
    let (minor, patch) = if major.is_none() || minor.is_none() {
        (None, None)
    } else {
        (minor, patch)
    };
    let pre = pre_part
        .map(|p| p.split('.').map(|x| x.to_string()).collect())
        .unwrap_or_default();
    Some(PartialVer {
        major,
        minor,
        patch,
        pre,
    })
}

fn partial_low(p: &PartialVer) -> Option<SemVer> {
    Some(SemVer {
        major: p.major?,
        minor: p.minor.unwrap_or(0),
        patch: p.patch.unwrap_or(0),
        pre: p.pre.clone(),
    })
}

fn satisfies_bare(v: &SemVer, p: &PartialVer) -> bool {
    let Some(maj) = p.major else {
        return true; // * / x
    };
    if p.minor.is_none() {
        let lo = plain_ver(maj, 0, 0);
        let hi = plain_ver(maj + 1, 0, 0);
        return cmp_semver(v, &lo) != Ordering::Less && cmp_semver(v, &hi) == Ordering::Less;
    }
    let min = p.minor.unwrap();
    if p.patch.is_none() {
        let lo = plain_ver(maj, min, 0);
        let hi = plain_ver(maj, min + 1, 0);
        return cmp_semver(v, &lo) != Ordering::Less && cmp_semver(v, &hi) == Ordering::Less;
    }
    let t = SemVer {
        major: maj,
        minor: min,
        patch: p.patch.unwrap(),
        pre: p.pre.clone(),
    };
    cmp_semver(v, &t) == Ordering::Equal
}

fn satisfies_single(v: &SemVer, comp: &str) -> bool {
    let c = comp.trim();
    if c.is_empty() || c == "*" || c == "x" || c == "X" {
        return true;
    }
    for (op, kind) in [(">=", 1i8), ("<=", 2), (">", 3), ("<", 4), ("=", 5)] {
        if let Some(rest) = c.strip_prefix(op) {
            let Some(p) = parse_partial(rest) else {
                return false;
            };
            if kind == 5 {
                return satisfies_bare(v, &p);
            }
            let Some(base) = partial_low(&p) else {
                return kind == 1; // >=*/>* 在通配符下退化为任意版本
            };
            let partial = p.patch.is_none();
            let ord = cmp_semver(v, &base);
            return match kind {
                1 => ord != Ordering::Less,
                2 => {
                    if partial {
                        // <=1.2 等价于 <1.3.0
                        let hi = if p.minor.is_none() {
                            plain_ver(base.major + 1, 0, 0)
                        } else {
                            plain_ver(base.major, base.minor + 1, 0)
                        };
                        cmp_semver(v, &hi) == Ordering::Less
                    } else {
                        ord != Ordering::Greater
                    }
                }
                3 => {
                    if partial {
                        // >1.2 等价于 >=1.3.0
                        let lo = if p.minor.is_none() {
                            plain_ver(base.major + 1, 0, 0)
                        } else {
                            plain_ver(base.major, base.minor + 1, 0)
                        };
                        cmp_semver(v, &lo) != Ordering::Less
                    } else {
                        ord == Ordering::Greater
                    }
                }
                4 => ord == Ordering::Less,
                _ => ord == Ordering::Equal,
            };
        }
    }
    if let Some(rest) = c.strip_prefix('^') {
        let Some(p) = parse_partial(rest) else {
            return false;
        };
        let Some(low) = partial_low(&p) else {
            return true;
        };
        let upper = if low.major > 0 {
            plain_ver(low.major + 1, 0, 0)
        } else if p.minor.is_none() {
            plain_ver(1, 0, 0)
        } else if low.minor > 0 {
            plain_ver(0, low.minor + 1, 0)
        } else if p.patch.is_none() {
            plain_ver(0, 1, 0)
        } else {
            plain_ver(0, 0, low.patch + 1)
        };
        return cmp_semver(v, &low) != Ordering::Less && cmp_semver(v, &upper) == Ordering::Less;
    }
    if let Some(rest) = c.strip_prefix('~') {
        let Some(p) = parse_partial(rest) else {
            return false;
        };
        let Some(low) = partial_low(&p) else {
            return true;
        };
        let upper = if p.minor.is_none() {
            plain_ver(low.major + 1, 0, 0)
        } else {
            plain_ver(low.major, low.minor + 1, 0)
        };
        return cmp_semver(v, &low) != Ordering::Less && cmp_semver(v, &upper) == Ordering::Less;
    }
    parse_partial(c)
        .map(|p| satisfies_bare(v, &p))
        .unwrap_or(false)
}

/// 连字符范围：`1.2.3 - 2.3.4`（含边界）；上界为部分版本（`2.3` / `2.x`）时按下一边界开区间处理。
fn satisfies_hyphen(v: &SemVer, alt: &str) -> Option<bool> {
    let (left, right) = alt.split_once(" - ")?;
    let lp = parse_partial(left)?;
    let rp = parse_partial(right)?;
    let lower_ok = match lp.major {
        None => true,
        Some(_) => {
            let low = partial_low(&lp)?;
            cmp_semver(v, &low) != Ordering::Less
        }
    };
    let upper_ok = match (rp.major, rp.minor, rp.patch) {
        (Some(maj), Some(min), Some(patch)) => {
            let hi = SemVer {
                major: maj,
                minor: min,
                patch,
                pre: rp.pre.clone(),
            };
            cmp_semver(v, &hi) != Ordering::Greater
        }
        (Some(maj), Some(min), None) => {
            cmp_semver(v, &plain_ver(maj, min + 1, 0)) == Ordering::Less
        }
        (Some(maj), None, _) => cmp_semver(v, &plain_ver(maj + 1, 0, 0)) == Ordering::Less,
        (None, _, _) => true,
    };
    Some(lower_ok && upper_ok)
}
/// 轻量 semver 范围判断：支持比较符、^、~、||、*、x 通配、缺省分量与连字符范围（无第三方依赖）。
pub fn version_satisfies_range(version: &str, range: &str) -> bool {
    let Some(v) = parse_semver(version) else {
        return false;
    };
    range.split("||").any(|alt| {
        let alt = alt.trim();
        if alt.is_empty() {
            return false;
        }
        if let Some(res) = satisfies_hyphen(&v, alt) {
            return res;
        }
        let comps: Vec<&str> = alt.split_whitespace().collect();
        !comps.is_empty() && comps.iter().all(|c| satisfies_single(&v, c))
    })
}

fn dir_has_entries(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|mut rd| rd.next().is_some())
        .unwrap_or(false)
}

fn voice_input_enabled(home: &Path) -> bool {
    const MARKERS: [&str; 2] = [
        "dsh-experimental-voice-input-bundle",
        "dsh-experimental-speech-to-text-sensevoice",
    ];
    let pkg = std::fs::read_to_string(home.join("profiles/web/package.json")).unwrap_or_default();
    if MARKERS.iter().any(|m| pkg.contains(m)) {
        return true;
    }
    let patch =
        std::fs::read_to_string(home.join("profiles/web/cordis.patch.yml")).unwrap_or_default();
    MARKERS.iter().any(|m| patch.contains(m))
}

/// 在目录下找 >= min_bytes 的模型文件（优先 .onnx / 文件名含 model），返回最大的一个。
fn find_large_model(dir: &Path, min_bytes: u64) -> Option<(PathBuf, u64)> {
    let mut stack = vec![dir.to_path_buf()];
    let mut best: Option<(PathBuf, u64)> = None;
    let mut visited = 0usize;
    while let Some(cur) = stack.pop() {
        visited += 1;
        if visited > 20_000 {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&cur) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else {
                continue;
            };
            let path = e.path();
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() {
                let is_model = path
                    .extension()
                    .map(|x| x.eq_ignore_ascii_case("onnx"))
                    .unwrap_or(false)
                    || path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_lowercase().contains("model"))
                        .unwrap_or(false);
                if !is_model {
                    continue;
                }
                if let Ok(m) = e.metadata() {
                    if m.len() >= min_bytes
                        && best.as_ref().map(|(_, b)| m.len() > *b).unwrap_or(true)
                    {
                        best = Some((path, m.len()));
                    }
                }
            }
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn item_simple(
    id: &str,
    category: &str,
    severity: &str,
    title: &str,
    reason: String,
    risk: &str,
    suggestion: &str,
    action: &str,
    action_label: &str,
    secondary: bool,
    target: Option<String>,
) -> HealthItem {
    HealthItem {
        id: id.to_string(),
        category: category.to_string(),
        severity: severity.to_string(),
        title: title.to_string(),
        reason,
        risk: risk.to_string(),
        suggestion: suggestion.to_string(),
        action: action.to_string(),
        action_label: action_label.to_string(),
        secondary,
        target,
    }
}

/// H2：完整健康检查（基础链接扫描 + 可操作清单）。只读，不修改任何文件。
pub fn scan_full(
    home: &Path,
    current_version: &str,
    root: &Path,
    versions_dir: &Path,
    cfg: &crate::config::Config,
    official_home: Option<&Path>,
) -> SharedHomeHealth {
    let mut report = scan(home, current_version);
    let mut items: Vec<HealthItem> = Vec::new();

    // 1) 复用官方 home 但未分流（配合 H3 条件：启动过 >=2 个不同版本）。
    if cfg.use_official_dsh_home {
        if let Some(official) = official_home {
            let patch = official.join("cordis.patch.yml");
            let has_marker = std::fs::read_to_string(&patch)
                .map(|c| crate::storages_split::has_effective_split(&c))
                .unwrap_or(false);
            let guard = crate::storages_split::guard_status(root, Some(official), cfg);
            if !has_marker && guard.started_versions.len() >= 2 {
                items.push(item_simple(
                    "storages_split",
                    "storages_split",
                    "warning",
                    "复用官方 home 但 storages 未分流",
                    format!(
                        "已启动 {} 个版本共用官方 home，{} 不含分流标记",
                        guard.started_versions.len(),
                        patch.display()
                    ),
                    "新旧版本会互相升级 storages 数据，可能导致插件激活失败（stored version X != expected Y）",
                    "打开分流向导：预览 diff -> 确认写入 -> 自动备份，可一键回滚",
                    "open_storages_split",
                    "打开分流向导",
                    false,
                    None,
                ));
            }
        }
    }

    // 2) 旧版只读扫描结果逐个转为清单项。
    for issue in &report.issues {
        let (id, title, risk, suggestion) = match issue.kind.as_str() {
            "dangling_junction" => (
                format!("dangling_junction:{}", issue.package),
                format!("悬空链接：{}", issue.package),
                "该插件链接指向不存在的目标，dsh 解析时会失败".to_string(),
                "在插件面板重装对应插件，或清理失效链接（不自动删除）".to_string(),
            ),
            "stale_junction" => (
                format!("stale_junction:{}", issue.package),
                format!("链接来自其它 DSH 版本：{}", issue.package),
                "不同版本的包可能不兼容当前运行时".to_string(),
                "在插件面板按当前版本重装该插件（不自动修改）".to_string(),
            ),
            _ => (
                format!("duplicate_source:{}", issue.package),
                format!("同一包来自多个 DSH 版本：{}", issue.package),
                "版本来源不唯一，加载结果不确定".to_string(),
                "在插件面板重装，只保留一个来源（不自动删除）".to_string(),
            ),
        };
        items.push(item_simple(
            &id,
            "node_modules",
            "warning",
            &title,
            issue.detail.clone(),
            &risk,
            &suggestion,
            "open_plugin_panel",
            "打开插件面板",
            false,
            issue.target.clone(),
        ));
    }

    // 3) profiles/web/node_modules：悬空链接 / 非链接（可重建）。
    let web_nm = home.join("profiles").join("web").join("node_modules");
    if let Ok(meta) = std::fs::symlink_metadata(&web_nm) {
        if is_reparse_point(&web_nm) {
            if !web_nm.exists() {
                let target = std::fs::read_link(&web_nm)
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "(无法读取目标)".to_string());
                items.push(item_simple(
                    "web_node_modules_dangling",
                    "node_modules",
                    "error",
                    "profiles/web/node_modules 链接悬空",
                    format!("链接指向 {target}，目标不存在"),
                    "内嵌窗口读不到 desktop 的插件包",
                    "重建为指向 profiles/desktop/node_modules 的链接（写前二次确认，旧链接移入 trash）",
                    "rebuild_node_modules",
                    "重建链接",
                    true,
                    None,
                ));
            }
        } else if meta.is_dir() {
            items.push(item_simple(
                "web_node_modules_not_link",
                "node_modules",
                "warning",
                "profiles/web/node_modules 不是链接",
                "当前是独立目录，未指向 profiles/desktop/node_modules".to_string(),
                "desktop 新装的插件不会同步到内嵌窗口，且占用额外空间",
                "确认后可移入 trash 并重建链接（二次确认）",
                "rebuild_node_modules",
                "重建链接",
                true,
                None,
            ));
        }
    }

    // 4) 插件持续同步：desktop 有而 web 没有（分类口径与 H4 一致）。
    if let Some(official) = official_home {
        let pending = crate::plugin_import::pending_import_names(official, home);
        if !pending.is_empty() {
            let shown: Vec<&str> = pending.iter().take(8).map(String::as_str).collect();
            let more = if pending.len() > shown.len() {
                "…"
            } else {
                ""
            };
            items.push(item_simple(
                "plugin_sync",
                "plugin_sync",
                "warning",
                "桌面版有插件尚未同步到 web profile",
                format!("{} 个可导入：{}{}", pending.len(), shown.join(", "), more),
                "内嵌窗口看不到这些插件",
                "打开增量导入预览：只导入新增/变更，写前备份，可撤销",
                "open_plugin_import",
                "打开增量导入",
                false,
                None,
            ));
        }
    }

    // 5) 旧布局 EBWebView / 孤立 webview：回收进 trash。
    let orphans = crate::maintenance::list_orphan_webviews(
        versions_dir,
        &root.join("webview"),
        &cfg.mounted_map(),
    );
    for o in orphans {
        let legacy = o.ends_with("/EBWebView");
        let (id, title) = if legacy {
            (
                format!("legacy_webview:{o}"),
                "旧布局 WebView2 缓存残留".to_string(),
            )
        } else {
            (
                format!("orphan_webview:{o}"),
                "孤立 WebView2 缓存".to_string(),
            )
        };
        items.push(item_simple(
            &id,
            "cleanup",
            "warning",
            &title,
            format!("webview/{o} 已不再使用"),
            "持续占用磁盘空间（可能数百 MB 至数 GB）",
            "移入 trash/（二次确认；启动维护会清空回收站）",
            "recycle_webview",
            "回收（移入 trash）",
            true,
            Some(o),
        ));
    }

    // 6) 复用官方 home 后，管理器共享 home 闲置。
    let idle_home = root.join("home");
    if cfg.use_official_dsh_home && idle_home.is_dir() && dir_has_entries(&idle_home) {
        let size = crate::versions::dir_size(&idle_home);
        items.push(item_simple(
            "idle_home",
            "cleanup",
            "info",
            "共享 home 闲置",
            format!(
                "已复用官方 DSH_HOME，{} 不再被使用（{:.1} MB）",
                idle_home.display(),
                mb(size)
            ),
            "占用磁盘空间；移入 trash 后启动维护会清空，切回共享模式前需确认",
            "确认不再需要后移入 trash/（二次确认）",
            "recycle_idle_home",
            "移入 trash",
            true,
            Some(idle_home.display().to_string()),
        ));
    }

    // 7) 回收站体积。
    let trash = root.join("trash");
    if trash.is_dir() {
        let size = crate::versions::dir_size(&trash);
        if size > 0 || dir_has_entries(&trash) {
            items.push(item_simple(
                "trash_nonempty",
                "cleanup",
                "info",
                "回收站占用磁盘",
                format!("{}（{:.1} MB）", trash.display(), mb(size)),
                "下次启动自动维护会清空；手动清空后不可恢复",
                "可立即清空回收站释放空间（二次确认）",
                "empty_trash",
                "清空回收站",
                true,
                None,
            ));
        }
    }

    // 8) 本地包路径失效（@local/* / link: / file:）——只列不删。
    let profile_dir = home.join("profiles").join("web");
    if let Some(pkg) = read_json(&profile_dir.join("package.json")) {
        if let Some(deps) = pkg.get("dependencies").and_then(|d| d.as_object()) {
            for (name, spec_v) in deps {
                let spec = spec_v.as_str().unwrap_or("");
                let local = name.starts_with("@local/")
                    || spec.starts_with("link:")
                    || spec.starts_with("file:");
                if !local {
                    continue;
                }
                let in_profile = profile_dir.join("node_modules").join(name).exists();
                let in_parent = home
                    .join("profiles")
                    .join("node_modules")
                    .join(name)
                    .exists();
                if !in_profile && !in_parent {
                    items.push(item_simple(
                        &format!("local_link_invalid:{name}"),
                        "local_packages",
                        "warning",
                        &format!("本地包路径失效：{name}"),
                        format!("web profile 依赖 {name} 为 {spec}，但 node_modules 中不存在"),
                        "dsh 启动时无法解析该插件/包，可能整条 profile 激活失败",
                        "修好本地包路径后重装，或从 profile 的 dependencies/bundles 移除（不会自动删除）",
                        "open_plugin_panel",
                        "打开插件面板",
                        false,
                        None,
                    ));
                }
            }
        }
    }

    // 9) 不兼容当前 dsh 的 profile bundles（如 dsh-ops / dsh-cost-meter）。
    for name in profile_plugin_names(home, "web") {
        let Some(pkg_json_path) = find_profile_pkg_json(home, "web", &name) else {
            continue;
        };
        let Some(pkg_json) = read_json(&pkg_json_path) else {
            continue;
        };
        let version = pkg_json
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let Some(range) = compat_range_of(&pkg_json) else {
            continue;
        };
        if version_satisfies_range(current_version, &range) {
            continue;
        }
        if is_version_exempt(home, "web", &name, version, current_version) {
            continue;
        }
        items.push(item_simple(
            &format!("incompatible_bundle:{name}"),
            "incompatible",
            "warning",
            &format!("插件不兼容当前 DSH：{name}"),
            format!(
                "web profile 的 {}@{} 要求 dsh {}，当前 {}",
                name,
                if version.is_empty() {
                    "(未知)"
                } else {
                    version
                },
                range,
                current_version
            ),
            "dsh 启动时会跳过该 bundle，插件功能不生效",
            "升级插件到支持当前 DSH 的版本，或在插件面板禁用/卸载（不会自动卸载）",
            "open_plugin_panel",
            "打开插件面板",
            false,
            None,
        ));
    }

    // 10) I3：SenseVoice 大模型每次启动完整校验（只检测 / 提示，不自动移动）。
    if let Some(st) = read_sensevoice_state(root) {
        if Path::new(&st.backup).exists() {
            items.push(item_simple(
                "sensevoice_moved",
                "disk_io",
                "info",
                "SenseVoice 模型已移入备份",
                format!("原路径 {}；备份 {}", st.original, st.backup),
                "语音输入在模型恢复前不可用",
                "需要时点「恢复模型」移回原路径（不自动删除）",
                "restore_sensevoice_model",
                "恢复模型",
                false,
                Some(st.original),
            ));
        }
    } else if cfg.use_official_dsh_home && voice_input_enabled(home) {
        if let Some((model, size)) =
            find_large_model(&home.join("speech-to-text"), 100 * 1024 * 1024)
        {
            items.push(item_simple(
                "sensevoice_model",
                "disk_io",
                "info",
                &format!("SenseVoice 模型启动时会完整校验（{:.1} MB）", mb(size)),
                format!("web profile 已启用 voice-input，模型：{}", model.display()),
                "dsh 每次启动都会完整读取该模型并做 SHA-256 校验；与冷启动叠加时会明显拉长启动时间并占满磁盘 IO",
                "确认后可将模型移入数据根 backup/（保留原路径与恢复入口，不自动删除）",
                "move_sensevoice_model",
                "移入 backup（可恢复）",
                true,
                None,
            ));
        }
    }

    report.items = items;
    report
}

// ───────────── I3：SenseVoice 模型可逆移入 <root>/backup/ ─────────────

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SenseVoiceState {
    original: String,
    backup: String,
    at: u64,
}

fn sensevoice_state_path(root: &Path) -> PathBuf {
    root.join("state").join("sensevoice-move.json")
}

fn read_sensevoice_state(root: &Path) -> Option<SenseVoiceState> {
    let text = std::fs::read_to_string(sensevoice_state_path(root)).ok()?;
    serde_json::from_str(&text).ok()
}

fn local_stamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "{}-{:03}",
        crate::logging::stamp_compact(now.as_secs()),
        now.subsec_millis()
    )
}

fn move_file(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建备份目录失败：{e}"))?;
    }
    if std::fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    std::fs::copy(src, dst).map_err(|e| format!("复制模型到备份失败：{e}"))?;
    std::fs::remove_file(src).map_err(|e| format!("移除原模型失败：{e}"))?;
    Ok(())
}

/// I3：把检测到的大型 SenseVoice 模型移入数据根 backup/，保留原路径以便恢复。
pub fn move_sensevoice_model(root: &Path, home: &Path) -> Result<String, String> {
    if let Some(st) = read_sensevoice_state(root) {
        if Path::new(&st.backup).exists() {
            return Err(format!("模型已移至备份：{}（可先恢复）", st.backup));
        }
    }
    if !voice_input_enabled(home) {
        return Err("web profile 未启用 voice-input，不执行模型迁移".to_string());
    }
    let Some((model, size)) = find_large_model(&home.join("speech-to-text"), 100 * 1024 * 1024)
    else {
        return Err("未找到超过 100 MB 的 SenseVoice 模型".to_string());
    };
    let rel = model
        .strip_prefix(home)
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|_| PathBuf::from(model.file_name().unwrap_or_default()));
    let backup = root
        .join("backup")
        .join("sensevoice")
        .join(format!("{}-{}", local_stamp(), std::process::id()))
        .join(&rel);
    move_file(&model, &backup)?;
    let st = SenseVoiceState {
        original: model.display().to_string(),
        backup: backup.display().to_string(),
        at: crate::logging::now_secs(),
    };
    let path = sensevoice_state_path(root);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&st).unwrap_or_default())
        .map_err(|e| format!("写入状态失败：{e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("保存状态失败：{e}"))?;
    Ok(format!(
        "已将 SenseVoice 模型（{:.1} MB）移至 {}；原路径已记录，可随时恢复",
        mb(size),
        backup.display()
    ))
}

/// I3：从备份恢复 SenseVoice 模型到原路径，并清除迁移状态。
pub fn restore_sensevoice_model(root: &Path) -> Result<String, String> {
    let st = read_sensevoice_state(root)
        .ok_or_else(|| "没有已移走的 SenseVoice 模型记录".to_string())?;
    let backup = PathBuf::from(&st.backup);
    if !backup.exists() {
        return Err(format!("备份模型不存在：{}", backup.display()));
    }
    let original = PathBuf::from(&st.original);
    move_file(&backup, &original)?;
    let _ = std::fs::remove_file(sensevoice_state_path(root));
    Ok(format!("已恢复 SenseVoice 模型到 {}", original.display()))
}

#[cfg(windows)]
fn is_reparse_point(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    std::fs::symlink_metadata(path)
        .map(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn is_reparse_point(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(package: &str, version: Option<&str>, exists: bool) -> LinkRecord {
        LinkRecord {
            package: package.into(),
            target: format!(
                "versions/{}/node_modules/{}",
                version.unwrap_or("x"),
                package
            ),
            source_version: version.map(|v| v.to_string()),
            exists,
        }
    }

    #[test]
    fn analyzes_stale_dangling_and_duplicate() {
        let links = vec![
            rec("@scope/a", Some("0.0.1-rc.5"), true),
            rec("@scope/a", Some("0.2.2-rc.1"), false),
            rec("@scope/b", Some("0.0.1-rc.5"), true),
        ];
        let report = analyze(Path::new("E:/home"), "0.2.2-rc.1", links);
        assert_eq!(report.summary.scanned, 3);
        assert!(report.issues.iter().any(|i| i.kind == "stale_junction"));
        assert!(report.issues.iter().any(|i| i.kind == "dangling_junction"));
        assert!(report.issues.iter().any(|i| i.kind == "duplicate_source"));
        assert!(report.issues.iter().any(|i| i.package == "@scope/a"));
    }

    #[test]
    fn clean_links_have_no_issues() {
        let links = vec![rec("pkg", Some("0.2.2-rc.1"), true)];
        let report = analyze(Path::new("E:/home"), "0.2.2-rc.1", links);
        assert_eq!(report.summary.stale, 0);
        assert_eq!(report.summary.dangling, 0);
        assert!(report.issues.is_empty());
    }
}

#[cfg(test)]
mod h2_health_tests {
    use super::*;
    use crate::config::Config;

    fn tmp(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let d =
            std::env::temp_dir().join(format!("dsh-health-{tag}-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, text).unwrap();
    }

    fn ids(report: &SharedHomeHealth) -> Vec<String> {
        report.items.iter().map(|i| i.id.clone()).collect()
    }

    #[test]
    fn semver_range_handles_prerelease_or_and_caret() {
        assert!(version_satisfies_range(
            "0.2.2-rc.5",
            ">=0.2.0-rc.1 <0.3.0-0"
        ));
        assert!(!version_satisfies_range(
            "0.3.0-rc.1",
            ">=0.2.0-rc.1 <0.3.0-0"
        ));
        assert!(version_satisfies_range(
            "0.2.1-rc.2",
            ">=0.2.0-rc.1 <0.3.0-0 || >=0.2.1-0 <0.3.0-0"
        ));
        assert!(!version_satisfies_range(
            "0.1.5-rc.3",
            ">=0.2.0-rc.1 <0.3.0-0"
        ));
        assert!(version_satisfies_range("1.2.3", "^1.0.0"));
        assert!(version_satisfies_range("0.2.5", "^0.2.0"));
        assert!(!version_satisfies_range("0.3.0", "^0.2.0"));
        assert!(version_satisfies_range("0.2.9", "~0.2.0"));
        // v0.4.3：通配符、缺省分量与连字符范围
        assert!(version_satisfies_range("1.2.3", "1.x"));
        assert!(version_satisfies_range("1.2.3", "1.2.x"));
        assert!(!version_satisfies_range("2.0.0", "1.x"));
        assert!(version_satisfies_range("1.5.0", "1"));
        assert!(version_satisfies_range("1.2.9", "1.2"));
        assert!(!version_satisfies_range("1.3.0", "1.2"));
        assert!(version_satisfies_range("1.2.3", ">=1.2.x <1.3.0"));
        assert!(version_satisfies_range("1.2.3", "1.2.0 - 1.3.0"));
        assert!(version_satisfies_range("1.3.0", "1.2.0 - 1.3.0"));
        assert!(!version_satisfies_range("1.3.1", "1.2.0 - 1.3.0"));
        assert!(version_satisfies_range("1.0.5", "1.0 - 1.1"));
        assert!(!version_satisfies_range("1.2.0", "1.0 - 1.1"));
        assert!(version_satisfies_range("0.2.5", "^0.2.x"));
        assert!(!version_satisfies_range("0.3.0", "^0.2.x"));
    }

    #[test]
    fn dangling_web_node_modules_is_detected_with_rebuild_action() {
        let root = tmp("dangling");
        let home = root.join("home");
        let desktop_nm = home.join("profiles").join("desktop").join("node_modules");
        std::fs::create_dir_all(&desktop_nm).unwrap();
        let web_nm = home.join("profiles").join("web").join("node_modules");
        std::fs::create_dir_all(web_nm.parent().unwrap()).unwrap();
        crate::plugin_import::create_junction(&web_nm, &desktop_nm).unwrap();
        std::fs::remove_dir_all(&desktop_nm).unwrap();
        let cfg = Config::default();
        let report = scan_full(
            &home,
            "0.2.2-rc.5",
            &root,
            &root.join("versions"),
            &cfg,
            None,
        );
        let item = report
            .items
            .iter()
            .find(|i| i.id == "web_node_modules_dangling")
            .unwrap_or_else(|| panic!("应检出悬空链接：{:?}", ids(&report)));
        assert_eq!(item.action, "rebuild_node_modules");
        assert!(item.secondary);
        // 模拟按动作修复：移除悬空链接并重建指向 desktop 的链接
        std::fs::remove_file(&web_nm)
            .or_else(|_| std::fs::remove_dir(&web_nm))
            .unwrap();
        std::fs::create_dir_all(&desktop_nm).unwrap();
        crate::plugin_import::create_junction(&web_nm, &desktop_nm).unwrap();
        let report2 = scan_full(
            &home,
            "0.2.2-rc.5",
            &root,
            &root.join("versions"),
            &cfg,
            None,
        );
        assert!(!ids(&report2)
            .iter()
            .any(|i| i.starts_with("web_node_modules")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unsplit_official_home_is_detected_until_marker_applied() {
        let root = tmp("unsplit");
        let official = root.join("official");
        std::fs::create_dir_all(&official).unwrap();
        let cfg = Config {
            use_official_dsh_home: true,
            ..Default::default()
        };
        crate::storages_split::record_version_launch(&root, "0.2.1-rc.2");
        crate::storages_split::record_version_launch(&root, "0.2.2-rc.5");
        let report = scan_full(
            &official,
            "0.2.2-rc.5",
            &root,
            &root.join("versions"),
            &cfg,
            Some(&official),
        );
        let item = report
            .items
            .iter()
            .find(|i| i.id == "storages_split")
            .unwrap_or_else(|| panic!("应检出未分流：{:?}", ids(&report)));
        assert_eq!(item.action, "open_storages_split");
        // 写入分流补丁后复扫不再报告
        crate::storages_split::split_apply(&root, Some(&official), &cfg, &root.join("versions"))
            .unwrap();
        let report2 = scan_full(
            &official,
            "0.2.2-rc.5",
            &root,
            &root.join("versions"),
            &cfg,
            Some(&official),
        );
        assert!(!ids(&report2).contains(&"storages_split".to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_ebwebview_is_detected_and_recycle_moves_to_trash() {
        let root = tmp("legacy-view");
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let versions = root.join("versions");
        std::fs::create_dir_all(versions.join("v1").join("node_modules")).unwrap();
        let legacy = root.join("webview").join("v1").join("EBWebView");
        std::fs::create_dir_all(&legacy).unwrap();
        let cfg = Config::default();
        let report = scan_full(&home, "0.2.2-rc.5", &root, &versions, &cfg, None);
        let item = report
            .items
            .iter()
            .find(|i| i.id == "legacy_webview:v1/EBWebView")
            .unwrap_or_else(|| panic!("应检出旧布局 webview：{:?}", ids(&report)));
        assert_eq!(item.action, "recycle_webview");
        assert_eq!(item.target.as_deref(), Some("v1/EBWebView"));
        assert!(item.secondary);
        // 模拟动作：移入 trash 后旧布局项消失（此时回收站非空，清空后完全干净）
        let trash = root.join("trash");
        std::fs::create_dir_all(&trash).unwrap();
        std::fs::rename(&legacy, trash.join("health-webview-v1_EBWebView")).unwrap();
        let report2 = scan_full(&home, "0.2.2-rc.5", &root, &versions, &cfg, None);
        assert!(!ids(&report2)
            .iter()
            .any(|i| i.starts_with("legacy_webview")));
        assert!(ids(&report2).contains(&"trash_nonempty".to_string()));
        let _ = std::fs::remove_dir_all(&trash);
        let report3 = scan_full(&home, "0.2.2-rc.5", &root, &versions, &cfg, None);
        assert!(report3.items.is_empty(), "{:?}", ids(&report3));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn incompatible_bundle_is_detected_with_range_and_clears_when_compatible_or_exempt() {
        let root = tmp("incompat");
        let home = root.join("home");
        write(
            &home.join("profiles/web/package.json"),
            r#"{"dependencies":{},"dsh":{"profile":{"bundles":["dsh-cost-meter"]}}}"#,
        );
        write(
            &home.join("profiles/web/node_modules/dsh-cost-meter/package.json"),
            r#"{"name":"dsh-cost-meter","version":"1.9.62","dsh":{"compatibility":{"dsh":">=0.2.0-rc.1 <0.3.0-0"}}}"#,
        );
        let cfg = Config::default();
        let report = scan_full(
            &home,
            "0.3.0-rc.1",
            &root,
            &root.join("versions"),
            &cfg,
            None,
        );
        let item = report
            .items
            .iter()
            .find(|i| i.id == "incompatible_bundle:dsh-cost-meter")
            .unwrap_or_else(|| panic!("应检出不兼容 bundle：{:?}", ids(&report)));
        assert!(item.reason.contains(">=0.2.0-rc.1 <0.3.0-0"));
        assert!(item.reason.contains("1.9.62"));
        assert_eq!(item.action, "open_plugin_panel");
        // 换到兼容版本 → 不再报告
        let report2 = scan_full(
            &home,
            "0.2.2-rc.5",
            &root,
            &root.join("versions"),
            &cfg,
            None,
        );
        assert!(!ids(&report2)
            .iter()
            .any(|i| i.starts_with("incompatible_bundle")));
        // 不兼容版本但用户已允许此版本 → 也不再报告
        write(
            &home.join("profiles/web/compatibility.json"),
            r#"{"dsh-cost-meter@1.9.62":["0.3.0-rc.1"]}"#,
        );
        let report3 = scan_full(
            &home,
            "0.3.0-rc.1",
            &root,
            &root.join("versions"),
            &cfg,
            None,
        );
        assert!(!ids(&report3)
            .iter()
            .any(|i| i.starts_with("incompatible_bundle")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sensevoice_model_is_detected_moved_to_backup_and_restored() {
        let root = tmp("sensevoice");
        let official = root.join("official");
        write(
            &official.join("profiles/web/package.json"),
            r#"{"dependencies":{},"dsh":{"profile":{"bundles":["@deepseek-ai/dsh-experimental-voice-input-bundle"]}}}"#,
        );
        let model =
            official.join("speech-to-text/sensevoice/models/sensevoice-onnx/model.int8.onnx");
        std::fs::create_dir_all(model.parent().unwrap()).unwrap();
        {
            let f = std::fs::File::create(&model).unwrap();
            f.set_len(101 * 1024 * 1024).unwrap();
        }
        let cfg = Config {
            use_official_dsh_home: true,
            ..Default::default()
        };
        let report = scan_full(
            &official,
            "0.2.2-rc.5",
            &root,
            &root.join("versions"),
            &cfg,
            Some(&official),
        );
        let item = report
            .items
            .iter()
            .find(|i| i.id == "sensevoice_model")
            .unwrap_or_else(|| panic!("应识别 SenseVoice 大模型：{:?}", ids(&report)));
        assert_eq!(item.action, "move_sensevoice_model");
        assert!(item.secondary);
        assert!(item.title.contains("MB"));
        // 用户确认后移入 backup（可恢复）
        let msg = move_sensevoice_model(&root, &official).unwrap();
        assert!(msg.contains("backup"));
        assert!(!model.exists());
        let report2 = scan_full(
            &official,
            "0.2.2-rc.5",
            &root,
            &root.join("versions"),
            &cfg,
            Some(&official),
        );
        assert!(ids(&report2).contains(&"sensevoice_moved".to_string()));
        assert!(!ids(&report2).contains(&"sensevoice_model".to_string()));
        // 恢复入口：移回原路径
        restore_sensevoice_model(&root).unwrap();
        assert!(model.exists());
        assert_eq!(std::fs::metadata(&model).unwrap().len(), 101 * 1024 * 1024);
        assert!(read_sensevoice_state(&root).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
