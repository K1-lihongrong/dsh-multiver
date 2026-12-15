//! H1 / H3（v0.4.2）：复用官方 DSH_HOME 时的 storages 分流落地向导与未分流一次性提示。
//!
//! H1 只维护 `~/.dsh/cordis.patch.yml` 中带标记的一段（`# dsh-multiver:storages-split:begin/end`），
//! 其余内容逐字节保留；写入前校验 YAML、先备份、临时文件原子替换；回滚可从备份逐字节还原。
//! H3 在复用官方 home、未分流、且启动过 ≥2 个不同版本时给出非阻塞提示；
//! 仅用户点「不再提示」时写状态文件，展示本身不写任何文件。
use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MARKER_BEGIN: &str = "# dsh-multiver:storages-split:begin";
pub const MARKER_END: &str = "# dsh-multiver:storages-split:end";
const SPLIT_STATE_FILE: &str = "storages-split.json";
const GUARD_STATE_FILE: &str = "official-home-guard.json";
const STORAGE_PATCH_LINES: [&str; 3] = [
    "- id: storage-json",
    "  config:",
    r#"    root: !!js "process.env.DSH_MULTIVER_VERSION ? process.env.DSH_MULTIVER_ROOT + '/data/storages/' + process.env.DSH_MULTIVER_VERSION : dshHomePath('storages')""#,
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq, specta::Type)]
pub struct DiffLine {
    /// same / add / remove
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct StoragesSplitPreview {
    /// 是否适用（仅「复用官方 DSH_HOME」开启且找到 ~/.dsh 时）。
    pub applicable: bool,
    pub reason: String,
    pub patch_path: String,
    pub exists: bool,
    pub before: String,
    pub after: String,
    pub diff: Vec<DiffLine>,
    /// 目标内容是否与当前文件不同；false 表示重复执行幂等，无需写入。
    pub changed: bool,
    pub has_marker: bool,
    pub can_rollback: bool,
    /// 上次应用时保存的原文件备份（仅在文件原先存在时有值）。
    pub backup_path: Option<String>,
    pub warnings: Vec<String>,
    /// 不支持 home 层补丁的已安装版本（如 0.1.x），应改用数据隔离。
    pub unsupported_versions: Vec<String>,
    /// 是否检测到未带标记的手工分流补丁（v0.4.3：写入会将其纳管为带标记段）。
    pub manual_split: bool,
    /// 旧共享 storages 目录是否非空（仅提示，不自动迁移/删除）。
    pub legacy_storages_nonempty: bool,
    /// 旧共享 storages 目录路径（不存在时为空）。
    pub legacy_storages_path: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct OfficialHomeGuard {
    pub show: bool,
    pub patch_path: String,
    pub started_versions: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct SplitState {
    #[serde(default)]
    applied: bool,
    #[serde(default)]
    patch: String,
    #[serde(default)]
    backup: Option<String>,
    #[serde(default)]
    existed_before: bool,
    #[serde(default)]
    at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct GuardState {
    #[serde(default)]
    started_versions: Vec<String>,
    #[serde(default)]
    dismissed: bool,
}

fn state_path(root: &Path, file: &str) -> PathBuf {
    root.join("state").join(file)
}

fn now_stamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "{}-{:03}",
        crate::logging::stamp_compact(now.as_secs()),
        now.subsec_millis()
    )
}

/// 临时文件 + 同目录 rename 原子替换。
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("路径没有父目录：{}", path.display()))?;
    std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let tmp = parent.join(format!(".{}.dsh-multiver-{}.tmp", name, std::process::id()));
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("写入临时文件失败：{e}"));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("原子替换失败：{e}"));
    }
    Ok(())
}

fn read_patch(path: &Path) -> Result<String, String> {
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map_err(|_| format!("补丁文件不是有效的 UTF-8 文本：{}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("读取 {} 失败：{e}", path.display())),
    }
}

fn read_split_state(root: &Path) -> Option<SplitState> {
    let text = std::fs::read_to_string(state_path(root, SPLIT_STATE_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_split_state(root: &Path, st: &SplitState) -> Result<(), String> {
    let text = serde_json::to_string_pretty(st).map_err(|e| e.to_string())?;
    atomic_write(&state_path(root, SPLIT_STATE_FILE), text.as_bytes())
}

fn read_guard_state(root: &Path) -> GuardState {
    std::fs::read_to_string(state_path(root, GUARD_STATE_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn write_guard_state(root: &Path, st: &GuardState) -> Result<(), String> {
    let text = serde_json::to_string_pretty(st).map_err(|e| e.to_string())?;
    atomic_write(&state_path(root, GUARD_STATE_FILE), text.as_bytes())
}

/// 生成带标记的分流段（含结尾换行）。
fn split_block(nl: &str) -> String {
    let mut s = String::new();
    s.push_str(MARKER_BEGIN);
    s.push_str(nl);
    for line in STORAGE_PATCH_LINES {
        s.push_str(line);
        s.push_str(nl);
    }
    s.push_str(MARKER_END);
    s.push_str(nl);
    s
}

/// 扫描标记段：返回 begin 行首 .. end 行尾（含行尾换行）的字节范围。
/// 没有标记返回 Ok(None)；标记不完整或重复返回 Err（不猜测、不覆盖）。
fn marker_range(content: &str) -> Result<Option<(usize, usize)>, String> {
    let mut begin: Option<(usize, usize)> = None;
    let mut end: Option<(usize, usize)> = None;
    let mut begin_count = 0usize;
    let mut end_count = 0usize;
    let mut offset = 0usize;
    for line in content.split_inclusive('\n') {
        let clean = line.trim_end_matches(['\r', '\n']).trim();
        if clean == MARKER_BEGIN {
            begin_count += 1;
            if begin.is_none() {
                begin = Some((offset, offset + line.len()));
            }
        } else if clean == MARKER_END {
            end_count += 1;
            if end.is_none() {
                end = Some((offset, offset + line.len()));
            }
        }
        offset += line.len();
    }
    match (begin_count, end_count) {
        (0, 0) => Ok(None),
        (1, 1) => {
            let (bs, _) = begin.unwrap();
            let (_, ee) = end.unwrap();
            if bs >= ee {
                return Err("分流标记顺序异常（end 出现在 begin 之前）".to_string());
            }
            Ok(Some((bs, ee)))
        }
        _ => Err(format!(
            "检测到不完整或重复的分流标记段（begin {begin_count} 个 / end {end_count} 个）；为避免写坏配置，请先手动修复 {} 中的标记",
            MARKER_BEGIN
        )),
    }
}

/// 当前文件是否包含完整的分流标记段。
pub fn has_split_marker(content: &str) -> bool {
    matches!(marker_range(content), Ok(Some(_)))
}

/// 检测是否已存在「手工写入」的分流补丁（无 dsh-multiver 标记段）：
/// 例如用户按 v0.4.1 手册手写的 `- id: storage-json` + `DSH_MULTIVER_VERSION` 表达式。
/// 这类内容属于用户配置：向导不接管、不重复追加、不修改。
pub fn has_manual_split_patch(content: &str) -> bool {
    content.contains("id: storage-json")
        && content.contains("DSH_MULTIVER_VERSION")
        && content.contains("data/storages/")
}

/// 有效分流：带标记段，或已有等价的手工分流补丁。
pub fn has_effective_split(content: &str) -> bool {
    has_split_marker(content) || has_manual_split_patch(content)
}
/// 扫描顶层 `- id: storage-json` 列表项的字节范围（含该条目及其缩进子行，不含尾部空行）。
/// 用于把用户手工写入的分流补丁纳管为带标记段；只识别顶层条目，避免误改嵌套结构。
fn top_level_storage_blocks(content: &str) -> Vec<(usize, usize)> {
    let mut blocks: Vec<(usize, usize)> = Vec::new();
    let mut current: Option<(usize, usize)> = None;
    let mut offset = 0usize;
    for line in content.split_inclusive('\n') {
        let raw = line.trim_end_matches(['\r', '\n']);
        let start = offset;
        let end = offset + line.len();
        let is_top_level = !raw.starts_with(' ') && !raw.starts_with('\t');
        let trimmed = raw.trim_end();
        let is_storage_item = is_top_level
            && (trimmed == "- id: storage-json"
                || trimmed.starts_with("- id: storage-json ")
                || trimmed.starts_with("- id: storage-json#")
                || trimmed.starts_with("- id: 'storage-json'")
                || trimmed.starts_with("- id: \"storage-json\""));
        if let Some((_, ce)) = current.as_mut() {
            let indented = raw.starts_with(' ') || raw.starts_with('\t');
            if indented && !raw.trim().is_empty() {
                *ce = end;
            } else if !raw.trim().is_empty() {
                blocks.push(current.take().unwrap());
            }
        }
        if is_storage_item {
            current = Some((start, end));
        }
        offset = end;
    }
    if let Some(b) = current {
        blocks.push(b);
    }
    blocks
}

/// 手工分流补丁纳管目标：若恰有一个顶层 `- id: storage-json` 条目，替换为带标记段；其余内容原样保留。
fn adopt_manual_target(before: &str) -> Result<String, String> {
    let blocks = top_level_storage_blocks(before);
    if blocks.len() != 1 {
        return Err(format!(
            "检测到 {} 个顶层 storage-json 条目，无法自动纳管；请先手动备份并只保留一个",
            blocks.len()
        ));
    }
    let nl = if before.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let (start, end) = blocks[0];
    let mut out = String::with_capacity(before.len() + 256);
    out.push_str(&before[..start]);
    out.push_str(&split_block(nl));
    out.push_str(&before[end..]);
    Ok(out)
}

fn legacy_storages_dir(official_home: &Path) -> PathBuf {
    official_home.join("storages")
}

fn dir_nonempty(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|mut it| it.next().is_some())
        .unwrap_or(false)
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("创建备份目录失败：{e}"))?;
    for entry in std::fs::read_dir(src).map_err(|e| format!("读取 {} 失败：{e}", src.display()))?
    {
        let entry = entry.map_err(|e| format!("读取目录项失败：{e}"))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let ty = entry
            .file_type()
            .map_err(|e| format!("读取类型失败：{e}"))?;
        if ty.is_dir() {
            copy_tree(&from, &to)?;
        } else if ty.is_file() {
            std::fs::copy(&from, &to).map_err(|e| format!("复制 {} 失败：{e}", from.display()))?;
        }
        // 符号链接（如 pnpm 硬链接/链接）不跟随复制，避免把外部文件带进备份或成环。
    }
    Ok(())
}

/// 把旧共享 `~/.dsh/storages` 复制到 `<root>/backup/legacy-storages-<stamp>/`。不删除原目录。
pub fn backup_legacy_storages(root: &Path, official_home: Option<&Path>) -> Result<String, String> {
    let Some(official) = official_home else {
        return Err("未找到官方 DSH 目录（~/.dsh）".to_string());
    };
    let src = legacy_storages_dir(official);
    if !src.is_dir() {
        return Err(format!("旧 storages 目录不存在：{}", src.display()));
    }
    if !dir_nonempty(&src) {
        return Err("旧 storages 目录为空，无需备份".to_string());
    }
    let backup_root = root.join("backup");
    std::fs::create_dir_all(&backup_root).map_err(|e| format!("创建备份目录失败：{e}"))?;
    let dst = backup_root.join(format!("legacy-storages-{}", now_stamp()));
    copy_tree(&src, &dst)?;
    Ok(format!("旧 storages 已备份到 {}", dst.display()))
}
/// 计算目标内容：只替换带标记段；无标记则在文件末尾追加；其余字节不变。
fn compute_target(before: &str) -> Result<String, String> {
    let nl = if before.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let block = split_block(nl);
    match marker_range(before)? {
        Some((start, end)) => Ok(format!("{}{}{}", &before[..start], block, &before[end..])),
        None => {
            if before.is_empty() {
                Ok(block)
            } else if before.ends_with('\n') {
                Ok(format!("{before}{block}"))
            } else {
                Ok(format!("{before}{nl}{block}"))
            }
        }
    }
}

/// 轻量 YAML 结构校验（无第三方依赖）：
/// 禁止 Tab 缩进、顶层必须是列表项、引号/方括号配平、跳过块标量内容。
/// 目标文件包含 `!!js` 表达式，完整 YAML 解析器会引入额外依赖；这里拦住常见写坏情形。
fn validate_patch_yaml(content: &str) -> Result<(), String> {
    let mut block_indent: Option<usize> = None;
    for (idx, raw) in content.lines().enumerate() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - trimmed.len();
        if line[..indent].contains('\t') {
            return Err(format!("第 {} 行缩进包含 Tab（YAML 不允许）", idx + 1));
        }
        if let Some(bi) = block_indent {
            if indent > bi {
                continue;
            }
            block_indent = None;
        }
        if trimmed == "---" || trimmed == "..." {
            continue;
        }
        if indent == 0 && !(trimmed == "-" || trimmed.starts_with("- ")) {
            return Err(format!(
                "第 {} 行：顶层必须是 YAML 列表项（- ...）",
                idx + 1
            ));
        }
        let mut stack: Vec<char> = Vec::new();
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let mut chars = trimmed.chars().peekable();
        while let Some(c) = chars.next() {
            if let Some(q) = quote {
                if q == '"' && escaped {
                    escaped = false;
                    continue;
                }
                if q == '"' && c == '\\' {
                    escaped = true;
                    continue;
                }
                if c == q {
                    quote = None;
                }
                continue;
            }
            match c {
                '\'' | '"' => quote = Some(c),
                '#' if chars.peek().map(|p| p.is_whitespace()).unwrap_or(true) => break,
                '[' | '{' => stack.push(c),
                ']' if stack.pop() != Some('[') => {
                    return Err(format!("第 {} 行：多余的 ]", idx + 1));
                }
                '}' if stack.pop() != Some('{') => {
                    return Err(format!("第 {} 行：多余的 }}", idx + 1));
                }
                _ => {}
            }
        }
        if quote.is_some() {
            return Err(format!("第 {} 行：引号未闭合", idx + 1));
        }
        if !stack.is_empty() {
            return Err(format!("第 {} 行：括号未闭合", idx + 1));
        }
        let last = trimmed.rsplit([' ', '\t']).next().unwrap_or("");
        if matches!(last, "|" | ">" | "|-" | ">-" | "|+" | ">+") {
            block_indent = Some(indent);
        }
    }
    Ok(())
}

/// 行级 diff（LCS）；文件过大时退化为全删全加。
fn diff_lines(before: &str, after: &str) -> Vec<DiffLine> {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let (n, m) = (a.len(), b.len());
    if n.saturating_mul(m) > 2_000_000 {
        let mut out: Vec<DiffLine> = a
            .iter()
            .map(|t| DiffLine {
                kind: "remove".into(),
                text: (*t).to_string(),
            })
            .collect();
        out.extend(b.iter().map(|t| DiffLine {
            kind: "add".into(),
            text: (*t).to_string(),
        }));
        return out;
    }
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(DiffLine {
                kind: "same".into(),
                text: a[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(DiffLine {
                kind: "remove".into(),
                text: a[i].to_string(),
            });
            i += 1;
        } else {
            out.push(DiffLine {
                kind: "add".into(),
                text: b[j].to_string(),
            });
            j += 1;
        }
    }
    while i < n {
        out.push(DiffLine {
            kind: "remove".into(),
            text: a[i].to_string(),
        });
        i += 1;
    }
    while j < m {
        out.push(DiffLine {
            kind: "add".into(),
            text: b[j].to_string(),
        });
        j += 1;
    }
    out
}

fn version_tuple(v: &str) -> (u64, u64, u64) {
    let nums: Vec<u64> = v
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u64>().ok())
        .take(3)
        .collect();
    (
        nums.first().copied().unwrap_or(0),
        nums.get(1).copied().unwrap_or(0),
        nums.get(2).copied().unwrap_or(0),
    )
}

/// 已安装且不支持 home 层补丁的版本（< 0.2.1，例如 0.1.5-rc.3）。
fn unsupported_versions(versions_dir: &Path, cfg: &Config) -> Vec<String> {
    let isolated = cfg.isolated_version_names();
    crate::versions::list(versions_dir, cfg.default_version.as_deref(), &isolated)
        .into_iter()
        .filter(|v| version_tuple(&v.version) < (0, 2, 1))
        .map(|v| v.version)
        .collect()
}

fn not_applicable(patch_path: String, reason: String) -> StoragesSplitPreview {
    StoragesSplitPreview {
        applicable: false,
        reason,
        patch_path,
        exists: false,
        before: String::new(),
        after: String::new(),
        diff: Vec::new(),
        changed: false,
        has_marker: false,
        can_rollback: false,
        backup_path: None,
        warnings: Vec::new(),
        unsupported_versions: Vec::new(),
        manual_split: false,
        legacy_storages_nonempty: false,
        legacy_storages_path: String::new(),
    }
}

/// H1 预览：计算目标内容、diff、备份与回滚状态。不写任何文件。
pub fn split_preview(
    root: &Path,
    official_home: Option<&Path>,
    cfg: &Config,
    versions_dir: &Path,
) -> Result<StoragesSplitPreview, String> {
    let unsupported = unsupported_versions(versions_dir, cfg);
    if !cfg.use_official_dsh_home {
        return Ok(not_applicable(
            String::new(),
            "仅在「复用官方 DSH_HOME」开启时适用；当前使用管理器共享 home".to_string(),
        ));
    }
    let Some(official) = official_home else {
        return Ok(not_applicable(
            String::new(),
            "未找到官方 DSH 目录（~/.dsh）".to_string(),
        ));
    };
    let patch = official.join("cordis.patch.yml");
    let exists = patch.exists();
    let before = read_patch(&patch)?;
    let mut warnings_manual_err: Option<String> = None;
    let has_marker = marker_range(&before)?.is_some();
    let manual_split = !has_marker && has_manual_split_patch(&before);
    // v0.4.3：手工分流补丁可被「纳管」——预览显示替换为带标记段的 diff，
    // 确认后先备份原文件再原子写入；回滚按备份逐字节还原。
    let after = if manual_split {
        adopt_manual_target(&before).unwrap_or_else(|e| {
            warnings_manual_err = Some(e);
            before.clone()
        })
    } else {
        compute_target(&before)?
    };
    let changed = after != before;
    let diff = diff_lines(&before, &after);
    let mut warnings = Vec::new();
    if let Some(e) = warnings_manual_err {
        warnings.push(format!("手工分流补丁无法自动纳管：{e}"));
    } else if manual_split && changed {
        warnings.push(
            "检测到已有的手工分流补丁（未带 dsh-multiver 标记段）：确认写入会先备份原文件，再将其纳管为带标记段（之后可 diff / 回滚）；其余内容逐字节保留。"
                .to_string(),
        );
    }
    let legacy = legacy_storages_dir(official);
    let legacy_nonempty = dir_nonempty(&legacy);
    if legacy_nonempty {
        warnings.push(format!(
            "检测到旧共享 storages 目录非空（{}）：开启分流后各版本将改用各自目录，旧数据不会自动删除也不会自动迁移；可先点「备份旧 storages」。",
            legacy.display()
        ));
    }
    if !unsupported.is_empty() {
        warnings.push(format!(
            "以下已安装版本不支持 home 层补丁，请改用数据隔离：{}",
            unsupported.join(", ")
        ));
    }
    let state = read_split_state(root);
    let can_rollback = state.as_ref().map(|s| s.applied).unwrap_or(false);
    let backup_path = state.and_then(|s| s.backup);
    Ok(StoragesSplitPreview {
        applicable: true,
        reason: String::new(),
        patch_path: patch.display().to_string(),
        exists,
        before,
        after,
        diff,
        changed,
        has_marker,
        can_rollback,
        backup_path,
        warnings,
        unsupported_versions: unsupported,
        manual_split,
        legacy_storages_nonempty: legacy_nonempty,
        legacy_storages_path: if legacy.is_dir() {
            legacy.display().to_string()
        } else {
            String::new()
        },
    })
}

/// H1 应用：校验 → 备份 → 原子写入 → 记录状态。无变化时不写文件、不产生备份。
pub fn split_apply(
    root: &Path,
    official_home: Option<&Path>,
    cfg: &Config,
    versions_dir: &Path,
) -> Result<String, String> {
    let preview = split_preview(root, official_home, cfg, versions_dir)?;
    if !preview.applicable {
        return Err(preview.reason);
    }
    if !preview.changed {
        return Ok("分流补丁已是目标状态，无需写入".to_string());
    }
    validate_patch_yaml(&preview.after)?;
    let patch = PathBuf::from(&preview.patch_path);
    let backup = if preview.exists {
        let dir = root.join("backup");
        std::fs::create_dir_all(&dir).map_err(|e| format!("创建备份目录失败：{e}"))?;
        let bp = dir.join(format!("cordis-patch-{}.yml", now_stamp()));
        std::fs::copy(&patch, &bp).map_err(|e| format!("备份 cordis.patch.yml 失败：{e}"))?;
        Some(bp)
    } else {
        None
    };
    atomic_write(&patch, preview.after.as_bytes())?;
    let state = SplitState {
        applied: true,
        patch: preview.patch_path.clone(),
        backup: backup.as_ref().map(|p| p.display().to_string()),
        existed_before: preview.exists,
        at: crate::logging::now_secs(),
    };
    if let Err(e) = write_split_state(root, &state) {
        // 状态写失败：尽力恢复原文件，避免出现"写入了但无法回滚"的状态。
        if preview.exists {
            if let Some(bp) = backup.as_ref() {
                if let Ok(bytes) = std::fs::read(bp) {
                    let _ = atomic_write(&patch, &bytes);
                }
            }
        } else {
            let _ = std::fs::remove_file(&patch);
        }
        return Err(format!("写入分流状态失败，已恢复原文件：{e}"));
    }
    Ok(match backup {
        Some(bp) => format!("已写入 storages 分流补丁；原文件已备份到 {}", bp.display()),
        None => "已写入 storages 分流补丁（原文件不存在）".to_string(),
    })
}

/// H1 回滚：先把当前文件另存一份，再从上次备份逐字节还原（原先不存在则删除）。
pub fn split_rollback(root: &Path) -> Result<String, String> {
    let state = read_split_state(root)
        .filter(|s| s.applied)
        .ok_or_else(|| "没有可回滚的分流写入记录".to_string())?;
    let patch = PathBuf::from(&state.patch);
    let current_exists = patch.exists();
    let original_bytes = if state.existed_before {
        let bp = state
            .backup
            .as_ref()
            .ok_or_else(|| "回滚记录缺少原文件备份路径".to_string())?;
        Some(std::fs::read(bp).map_err(|e| format!("读取原文件备份失败：{e}"))?)
    } else {
        None
    };
    let rollback_backup = if current_exists {
        let dir = root.join("backup");
        std::fs::create_dir_all(&dir).map_err(|e| format!("创建备份目录失败：{e}"))?;
        let bp = dir.join(format!("cordis-patch-rollback-{}.yml", now_stamp()));
        std::fs::copy(&patch, &bp).map_err(|e| format!("备份当前补丁失败：{e}"))?;
        Some(bp)
    } else {
        None
    };
    match original_bytes {
        Some(bytes) => atomic_write(&patch, &bytes)?,
        None => {
            if current_exists {
                std::fs::remove_file(&patch).map_err(|e| format!("删除分流补丁失败：{e}"))?;
            }
        }
    }
    let _ = std::fs::remove_file(state_path(root, SPLIT_STATE_FILE));
    Ok(match rollback_backup {
        Some(bp) => format!("已还原 {}；回滚前快照：{}", patch.display(), bp.display()),
        None => format!("已还原 {}", patch.display()),
    })
}

/// 记录某版本被 multiver 启动过（H3 触发条件：≥2 个不同版本）。
/// 同一版本重复启动不写盘。
pub fn record_version_launch(root: &Path, version: &str) {
    if version.trim().is_empty() {
        return;
    }
    let mut st = read_guard_state(root);
    if st.started_versions.iter().any(|v| v == version) {
        return;
    }
    st.started_versions.push(version.to_string());
    let _ = write_guard_state(root, &st);
}

/// 读取终端转发脚本记录的已启动版本（`<root>/state/launched/<version>`）。
/// 转发脚本直接 exec dsh，不经过 Rust；用空标记文件记录，避免日志无限增长。
fn terminal_launched_versions(root: &Path) -> Vec<String> {
    let dir = root.join("state").join("launched");
    let mut out: Vec<String> = std::fs::read_dir(&dir)
        .map(|it| {
            it.filter_map(|e| e.ok())
                .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| !n.starts_with('.') && !n.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}
/// H3 状态：是否显示未分流提示。只读，不写任何文件。
pub fn guard_status(root: &Path, official_home: Option<&Path>, cfg: &Config) -> OfficialHomeGuard {
    let st = read_guard_state(root);
    // 合并管理器启动记录与终端转发脚本启动标记（去重）。
    let mut started = st.started_versions.clone();
    for v in terminal_launched_versions(root) {
        if !started.iter().any(|x| x == &v) {
            started.push(v);
        }
    }
    let patch_path = official_home
        .map(|h| h.join("cordis.patch.yml"))
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let mut show = false;
    let reason;
    if !cfg.use_official_dsh_home {
        reason = "未开启复用官方 DSH_HOME".to_string();
    } else if official_home.is_none() {
        reason = "未找到官方 DSH 目录（~/.dsh）".to_string();
    } else if st.dismissed {
        reason = "已选择不再提示".to_string();
    } else if started.len() < 2 {
        reason = format!("已启动 {} 个版本（达到 2 个后提示）", started.len());
    } else {
        let has_marker = official_home
            .map(|h| h.join("cordis.patch.yml"))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|c| has_effective_split(&c))
            .unwrap_or(false);
        if has_marker {
            reason = "官方 home 已写入分流标记".to_string();
        } else {
            show = true;
            reason = "多个版本共用官方 home，storages 数据可能被较新版本升级而互相冲突".to_string();
        }
    }
    OfficialHomeGuard {
        show,
        patch_path,
        started_versions: started,
        reason,
    }
}

/// H3：用户点击「不再提示」才写状态文件。
pub fn guard_dismiss(root: &Path) -> Result<String, String> {
    let mut st = read_guard_state(root);
    st.dismissed = true;
    write_guard_state(root, &st)?;
    Ok("已关闭未分流提示".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let d = std::env::temp_dir().join(format!(
            "dsh-storages-split-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn official_home(root: &Path) -> PathBuf {
        let h = root.join("official");
        std::fs::create_dir_all(&h).unwrap();
        h
    }

    fn cfg_official() -> Config {
        Config {
            use_official_dsh_home: true,
            ..Default::default()
        }
    }

    #[test]
    fn empty_file_gets_marker_block_and_is_idempotent() {
        let root = tmp("empty");
        let home = official_home(&root);
        let versions = root.join("versions");
        let cfg = cfg_official();
        let preview = split_preview(&root, Some(&home), &cfg, &versions).unwrap();
        assert!(preview.applicable && preview.changed && !preview.exists);
        assert!(preview.after.contains(MARKER_BEGIN));
        assert!(preview.after.contains(MARKER_END));
        assert!(preview.after.contains("id: storage-json"));
        assert!(preview
            .diff
            .iter()
            .any(|d| d.kind == "add" && d.text.contains("storage-json")));
        validate_patch_yaml(&preview.after).unwrap();
        let msg = split_apply(&root, Some(&home), &cfg, &versions).unwrap();
        assert!(msg.contains("原文件不存在"));
        let patch = home.join("cordis.patch.yml");
        let written = std::fs::read_to_string(&patch).unwrap();
        assert_eq!(written, preview.after);
        let preview2 = split_preview(&root, Some(&home), &cfg, &versions).unwrap();
        assert!(preview2.has_marker);
        assert!(!preview2.changed, "重复预览应幂等");
        assert!(preview2.can_rollback);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn existing_content_is_preserved_byte_for_byte() {
        let root = tmp("preserve");
        let home = official_home(&root);
        let versions = root.join("versions");
        let patch = home.join("cordis.patch.yml");
        let original = "# 用户自己的补丁\n- id: custom-plugin\n  config:\n    enabled: true\n    note: \"keep me\"\n";
        std::fs::write(&patch, original).unwrap();
        let cfg = cfg_official();
        let preview = split_preview(&root, Some(&home), &cfg, &versions).unwrap();
        assert!(preview.exists && preview.changed);
        let msg = split_apply(&root, Some(&home), &cfg, &versions).unwrap();
        assert!(msg.contains("已备份到"));
        let after = std::fs::read_to_string(&patch).unwrap();
        assert!(after.starts_with(original), "原有内容必须逐字节保留在前");
        assert!(after.contains(MARKER_BEGIN));
        // 备份就是原文件
        let backup = preview_backup_path(&root).unwrap();
        assert_eq!(std::fs::read(&backup).unwrap(), original.as_bytes());
        // 回滚逐字节还原
        split_rollback(&root).unwrap();
        assert_eq!(std::fs::read(&patch).unwrap(), original.as_bytes());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn preview_backup_path(root: &Path) -> Option<PathBuf> {
        read_split_state(root)
            .and_then(|s| s.backup)
            .map(PathBuf::from)
    }

    #[test]
    fn replacing_marker_block_only_touches_marked_segment() {
        let root = tmp("replace");
        let home = official_home(&root);
        let versions = root.join("versions");
        let patch = home.join("cordis.patch.yml");
        let before = format!(
            "- id: before\n  config:\n    a: 1\n{MARKER_BEGIN}\n- id: old\n  config:\n    root: old\n{MARKER_END}\n- id: after\n  config:\n    b: 2\n"
        );
        std::fs::write(&patch, &before).unwrap();
        let cfg = cfg_official();
        let preview = split_preview(&root, Some(&home), &cfg, &versions).unwrap();
        let after = preview.after.clone();
        assert!(after.starts_with("- id: before\n  config:\n    a: 1\n"));
        assert!(after.ends_with("- id: after\n  config:\n    b: 2\n"));
        assert!(!after.contains("- id: old"));
        assert!(after.contains("id: storage-json"));
        validate_patch_yaml(&after).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn malformed_markers_are_rejected_without_writing() {
        let root = tmp("malformed");
        let home = official_home(&root);
        let versions = root.join("versions");
        let patch = home.join("cordis.patch.yml");
        let bad = format!("{MARKER_BEGIN}\n- id: x\n");
        std::fs::write(&patch, &bad).unwrap();
        let cfg = cfg_official();
        assert!(split_preview(&root, Some(&home), &cfg, &versions).is_err());
        assert!(split_apply(&root, Some(&home), &cfg, &versions).is_err());
        assert_eq!(std::fs::read_to_string(&patch).unwrap(), bad);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn yaml_validator_rejects_obvious_broken_content() {
        let ok_yaml = [
            "- id: ok",
            "  config:",
            "    root: !!js \"dshHomePath('storages')\"",
        ]
        .join("\n");
        assert!(validate_patch_yaml(&ok_yaml).is_ok());
        assert!(validate_patch_yaml("id: not-a-list\n").is_err());
        assert!(validate_patch_yaml("- id: x\n  config: [unclosed\n").is_err());
        assert!(validate_patch_yaml("- id: x\n  note: \"unclosed\n").is_err());
        assert!(validate_patch_yaml("-\tid: x\n").is_err());
    }

    #[test]
    fn shared_mode_is_not_applicable() {
        let root = tmp("shared");
        let home = official_home(&root);
        let cfg = Config::default();
        let p = split_preview(&root, Some(&home), &cfg, &root.join("versions")).unwrap();
        assert!(!p.applicable);
        assert!(p.reason.contains("复用官方"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unsupported_versions_are_flagged() {
        let root = tmp("unsupported");
        let home = official_home(&root);
        let versions = root.join("versions");
        std::fs::create_dir_all(versions.join("0.1.5-rc.3").join("node_modules")).unwrap();
        std::fs::create_dir_all(versions.join("0.2.1-rc.2").join("node_modules")).unwrap();
        let cfg = cfg_official();
        let p = split_preview(&root, Some(&home), &cfg, &versions).unwrap();
        assert_eq!(p.unsupported_versions, vec!["0.1.5-rc.3".to_string()]);
        assert!(p.warnings.iter().any(|w| w.contains("0.1.5-rc.3")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn guard_requires_two_started_versions_and_dismiss_is_persistent() {
        let root = tmp("guard");
        let home = official_home(&root);
        let cfg = cfg_official();
        record_version_launch(&root, "0.2.1-rc.2");
        let g = guard_status(&root, Some(&home), &cfg);
        assert!(!g.show, "只启动过 1 个版本不提示：{}", g.reason);
        record_version_launch(&root, "0.2.2-rc.5");
        let g = guard_status(&root, Some(&home), &cfg);
        assert!(g.show);
        assert_eq!(g.started_versions.len(), 2);
        // 展示本身不写文件：再次读取状态仍为未忽略
        guard_status(&root, Some(&home), &cfg);
        assert!(guard_status(&root, Some(&home), &cfg).show);
        guard_dismiss(&root).unwrap();
        assert!(!guard_status(&root, Some(&home), &cfg).show);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn guard_is_hidden_when_split_marker_applied() {
        let root = tmp("guard-marker");
        let home = official_home(&root);
        let versions = root.join("versions");
        let cfg = cfg_official();
        record_version_launch(&root, "0.2.1-rc.2");
        record_version_launch(&root, "0.2.2-rc.5");
        assert!(guard_status(&root, Some(&home), &cfg).show);
        split_apply(&root, Some(&home), &cfg, &versions).unwrap();
        assert!(!guard_status(&root, Some(&home), &cfg).show);
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn manual_split_patch_can_be_adopted_with_backup_rollback_and_hides_guard() {
        let root = tmp("manual");
        let home = official_home(&root);
        let versions = root.join("versions");
        let patch = home.join("cordis.patch.yml");
        let manual = [
            "# manual patch",
            "- id: storage-json",
            "  config:",
            "    root: !!js \"process.env.DSH_MULTIVER_VERSION ? process.env.DSH_MULTIVER_ROOT + '/data/storages/' + process.env.DSH_MULTIVER_VERSION : dshHomePath('storages')\"",
            "# trailing comment",
            "",
        ]
        .join("\n");
        std::fs::write(&patch, &manual).unwrap();
        let cfg = cfg_official();
        let preview = split_preview(&root, Some(&home), &cfg, &versions).unwrap();
        assert!(!preview.has_marker);
        assert!(preview.manual_split);
        assert!(preview.changed, "手工补丁应提供纳管 diff");
        assert_eq!(preview.after.matches("- id: storage-json").count(), 1);
        assert!(preview.after.contains(MARKER_BEGIN));
        assert!(preview.after.contains("# trailing comment"));
        assert!(preview.warnings.iter().any(|w| w.contains("手工分流补丁")));
        let msg = split_apply(&root, Some(&home), &cfg, &versions).unwrap();
        assert!(msg.contains("备份"), "msg={msg}");
        let applied = std::fs::read_to_string(&patch).unwrap();
        assert!(applied.contains(MARKER_BEGIN));
        assert_eq!(applied.matches("- id: storage-json").count(), 1);
        assert!(applied.contains("# trailing comment"));
        let rb = split_rollback(&root).unwrap();
        assert!(rb.contains("还原"), "rb={rb}");
        assert_eq!(
            std::fs::read_to_string(&patch).unwrap(),
            manual,
            "回滚必须逐字节还原手工补丁"
        );
        record_version_launch(&root, "0.2.1-rc.2");
        record_version_launch(&root, "0.2.2-rc.5");
        assert!(
            !guard_status(&root, Some(&home), &cfg).show,
            "手工分流已是有效分流，不应提示未分流"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_storages_warning_and_backup_copy_without_deleting_source() {
        let root = tmp("legacy-storages");
        let home = official_home(&root);
        let versions = root.join("versions");
        let legacy = home.join("storages").join("dsh");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("state.json"), b"{\"k\":1}").unwrap();
        let cfg = cfg_official();
        let preview = split_preview(&root, Some(&home), &cfg, &versions).unwrap();
        assert!(preview.legacy_storages_nonempty);
        assert_eq!(
            preview.legacy_storages_path,
            home.join("storages").display().to_string()
        );
        assert!(preview
            .warnings
            .iter()
            .any(|w| w.contains("旧共享 storages")));
        let msg = backup_legacy_storages(&root, Some(&home)).unwrap();
        assert!(msg.contains("已备份"), "msg={msg}");
        assert!(legacy.join("state.json").is_file(), "备份不得删除原数据");
        let backups: Vec<_> = std::fs::read_dir(root.join("backup"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("legacy-storages-")
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert!(backups[0].path().join("dsh").join("state.json").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn terminal_launch_markers_count_toward_guard_without_duplicates() {
        let root = tmp("terminal-launched");
        let home = official_home(&root);
        let cfg = cfg_official();
        let dir = root.join("state").join("launched");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("0.2.1-rc.2"), b"").unwrap();
        std::fs::write(dir.join("0.2.2-rc.5"), b"").unwrap();
        record_version_launch(&root, "0.2.1-rc.2"); // 同时有管理器记录 → 必须去重
        let g = guard_status(&root, Some(&home), &cfg);
        assert!(g.show, "两个版本经终端启动后应触发提示：{:?}", g);
        assert_eq!(g.started_versions.len(), 2);
        assert!(g.started_versions.contains(&"0.2.1-rc.2".to_string()));
        assert!(g.started_versions.contains(&"0.2.2-rc.5".to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }
}
