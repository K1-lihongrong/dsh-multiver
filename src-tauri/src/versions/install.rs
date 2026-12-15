//! 安装 / 卸载 / 错误分类（D5 拆分：原 versions.rs 的 install 相关）。
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// 安装进度事件（推给前端渲染阶段进度条 + 动态数字）。
#[derive(Debug, Clone, Serialize)]
pub struct ProgressEvent {
    /// 阶段序号（1-based）
    pub step: usize,
    /// 阶段总数（固定）
    pub total: usize,
    /// 阶段名（中文）
    pub stage: String,
    /// 阶段内动态细节（如 "已解析 234 个包"），可能为空
    pub detail: String,
    /// 当前阶段内的完成比例（0.0-1.0）。无法确定时为 0.0。
    /// 用于让进度条在阶段内平滑推进（如写入阶段按 added/总数）。
    pub fraction: f32,
}

/// 安装阶段序列（固定 8 步）。step 即阶段序号。
pub const INSTALL_TOTAL_STEPS: usize = 8;

/// 每个阶段名（下标 = step - 1）。
const STAGE_NAMES: [&str; INSTALL_TOTAL_STEPS] = [
    "准备目录",
    "写入配置",
    "启动 pnpm",
    "解析依赖",
    "下载依赖",
    "写入文件",
    "构建原生模块",
    "完成",
];

/// 构造一个 ProgressEvent。
pub(crate) fn progress(step: usize, detail: String, fraction: f32) -> ProgressEvent {
    ProgressEvent {
        step,
        total: INSTALL_TOTAL_STEPS,
        stage: STAGE_NAMES
            .get(step.saturating_sub(1))
            .copied()
            .unwrap_or("")
            .to_string(),
        detail,
        fraction: fraction.clamp(0.0, 1.0),
    }
}

/// 安装日志每个版本保留的份数（超出按文件名时间序删最旧）。
const MAX_INSTALL_LOGS_PER_VERSION: usize = 8;
/// 全部版本安装日志的总份数上限（按文件名时间序删最旧，防止版本多时无限增长）。
const MAX_INSTALL_LOGS_TOTAL: usize = 32;
/// 安装失败时回显给用户的 pnpm 输出上限（字符数）；完整输出始终在安装日志里。
const MAX_ERROR_OUTPUT_CHARS: usize = 8000;
/// 启动维护清理超时 staging 的阈值：24 小时。
pub const STAGING_MAX_AGE_SECS: u64 = 24 * 3600;

/// 把版本号等转成安全的文件名片段（只保留 ASCII 字母数字与 `._-`）。
fn sanitize_component(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() {
        "unknown".to_string()
    } else {
        out
    }
}

/// staging 目录名：以 `.` 开头，`list()` / `exists()` 一律忽略。
fn staging_dir_name(version: &str) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!(
        ".staging-{}-{}-{}",
        sanitize_component(version),
        std::process::id(),
        millis
    )
}

/// 安装日志路径：`<root>/logs/install-<version>-<stamp>-<pid>.log`。
fn install_log_path(logs_dir: &Path, version: &str) -> PathBuf {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let stamp = format!(
        "{}-{:03}",
        crate::logging::stamp_compact(now.as_secs()),
        now.subsec_millis()
    );
    logs_dir.join(format!(
        "install-{}-{}-{}.log",
        sanitize_component(version),
        stamp,
        std::process::id()
    ))
}

/// 全局保留最近 `keep` 份 `install-*.log`（跨版本），避免版本多时日志无限堆积。
fn prune_install_logs_total(logs_dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(logs_dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("install-") && n.ends_with(".log"))
                .unwrap_or(false)
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort();
    let remove = files.len() - keep;
    for p in files.into_iter().take(remove) {
        let _ = std::fs::remove_file(p);
    }
}

/// 最近一份安装日志路径（供 UI「打开/复制安装日志」）。
pub fn latest_install_log(logs_dir: &Path) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(logs_dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("install-") && n.ends_with(".log"))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    files.pop()
}

/// 安装日志写入器（I2 / GAP-031）。
///
/// 记录 pnpm 原始输出、每个观测到的阶段起止与耗时、退出码与总耗时。
/// 所有写入失败静默，不得影响安装主流程。
struct InstallLogger {
    path: PathBuf,
    file: Option<std::fs::File>,
    start: Instant,
    stages: Vec<(usize, Instant)>,
}

impl InstallLogger {
    fn new(logs_dir: &Path, version: &str, registry: Option<&str>) -> Self {
        crate::logging::ensure_dir(logs_dir);
        let path = install_log_path(logs_dir, version);
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&path)
            .ok();
        let safe = sanitize_component(version);
        // 保留该版本最近 N 份安装日志（当前这份已在磁盘上，会被计入）。
        crate::logging::prune_old(
            logs_dir,
            &format!("install-{}-", safe),
            ".log",
            MAX_INSTALL_LOGS_PER_VERSION,
        );
        prune_install_logs_total(logs_dir, MAX_INSTALL_LOGS_TOTAL);
        let mut logger = Self {
            path,
            file,
            start: Instant::now(),
            stages: Vec::new(),
        };
        logger.line(
            "install",
            &format!(
                "开始安装 version={} registry={}",
                version,
                registry.unwrap_or("(默认)")
            ),
        );
        logger
    }

    fn path(&self) -> &Path {
        &self.path
    }

    /// pnpm 原始输出行（逐行落盘并 flush，进程被强杀也能留下已有输出）。
    fn raw(&mut self, line: &str) {
        if let Some(f) = self.file.as_mut() {
            let _ = writeln!(f, "[pnpm] {}", line);
            let _ = f.flush();
        }
    }

    /// 带时间戳 + 相对安装起点耗时的结构化日志行。
    fn line(&mut self, tag: &str, msg: &str) {
        let elapsed = self.start.elapsed().as_millis();
        if let Some(f) = self.file.as_mut() {
            let _ = writeln!(
                f,
                "[{}] [+{}ms] [{}] {}",
                crate::logging::stamp_compact(crate::logging::now_secs()),
                elapsed,
                tag,
                msg
            );
            let _ = f.flush();
        }
    }

    /// 观测到新阶段：给上一阶段记结束耗时，给新阶段记开始。
    fn begin_stage(&mut self, step: usize) {
        if self.stages.last().map(|(s, _)| *s) == Some(step) {
            return;
        }
        let now = Instant::now();
        let name = |s: usize| STAGE_NAMES.get(s.saturating_sub(1)).copied().unwrap_or("");
        if let Some((prev_step, prev_start)) = self.stages.last().copied() {
            let ms = now.saturating_duration_since(prev_start).as_millis();
            self.line(
                "stage",
                &format!("{} {} 结束 耗时={}ms", prev_step, name(prev_step), ms),
            );
        }
        self.stages.push((step, now));
        self.line("stage", &format!("{} {} 开始", step, name(step)));
    }

    /// 写入最后一阶段耗时与退出码汇总，并关闭文件。
    fn finish(&mut self, exit_code: Option<i32>, success: bool) {
        let now = Instant::now();
        let name = |s: usize| STAGE_NAMES.get(s.saturating_sub(1)).copied().unwrap_or("");
        if let Some((last_step, last_start)) = self.stages.last().copied() {
            let ms = now.saturating_duration_since(last_start).as_millis();
            self.line(
                "stage",
                &format!("{} {} 结束 耗时={}ms", last_step, name(last_step), ms),
            );
        }
        let total = self.start.elapsed().as_millis();
        self.line(
            "result",
            &format!(
                "success={} exit_code={} total={}ms",
                success,
                exit_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "none".to_string()),
                total
            ),
        );
        self.file = None;
    }
}

/// 失败时保留 pnpm 输出尾部（关键错误通常在末尾），加省略提示。
fn tail_excerpt(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let tail: String = s
        .chars()
        .rev()
        .take(max_chars)
        .collect::<Vec<char>>()
        .into_iter()
        .rev()
        .collect();
    format!("…（前文已省略，完整输出见安装日志）\n{}", tail)
}

/// 清理超过 `max_age` 的 `.staging-*` 半成品目录，返回被清理的目录名。
/// 正常版本目录与其他文件不受影响；读不到修改时间的目录不删（保守）。
pub fn cleanup_staging(versions_dir: &Path, max_age: Duration) -> Vec<String> {
    let mut removed = Vec::new();
    let Ok(rd) = std::fs::read_dir(versions_dir) else {
        return removed;
    };
    let now = SystemTime::now();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with(".staging-") || !e.path().is_dir() {
            continue;
        }
        let age = e
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| now.duration_since(t).ok());
        if let Some(age) = age {
            if age >= max_age && std::fs::remove_dir_all(e.path()).is_ok() {
                removed.push(name);
            }
        }
    }
    removed.sort();
    removed
}

/// 启动维护用：清理超过 24 小时的 staging 残留。
pub fn cleanup_stale_staging(versions_dir: &Path) -> Vec<String> {
    cleanup_staging(versions_dir, Duration::from_secs(STAGING_MAX_AGE_SECS))
}

/// 进度解析器（保存跨行状态，如依赖总数），供 install 逐行喂入。
pub struct ProgressParser {
    /// 从 `Packages: +N` 解析出的依赖总数，用于计算阶段内 fraction。
    total_packages: Option<u64>,
    /// 已到达的最大 step，用于防止阶段回退
    /// （pnpm 的 Packages/Progress 行交错出现会导致 step 反复横跳）。
    max_step: usize,
}

impl Default for ProgressParser {
    fn default() -> Self {
        Self::new()
    }
}

impl ProgressParser {
    pub fn new() -> Self {
        Self {
            total_packages: None,
            max_step: 0,
        }
    }

    /// 归一化 step：不允许小于已达到的最大值（防回退）。
    fn clamp_step(&mut self, step: usize) -> usize {
        if step > self.max_step {
            self.max_step = step;
        }
        self.max_step
    }

    /// 解析一行，返回 (step, detail, fraction)；无法识别返回 None。
    /// step 单调不减（防 pnpm 交错输出导致的回退）。
    pub fn parse(&mut self, line: &str) -> Option<(usize, String, f32)> {
        // 先算出本行的「原始 step 与 detail」，最后统一 clamp。
        let raw: Option<(usize, String, f32)> = 'p: {
            // Packages: +445  → 记下总数（本身不推进阶段，只更新总数）
            // 注意：pnpm 的输出可能带路径前缀
            // （.../profiles/web  | Progress: resolved 0, ...），
            // 故不能要求关键词在行首，必须用 contains / find。
            if let Some(idx) = line.find("Packages:") {
                if let Some(n) = extract_num(&line[idx..], "+") {
                    self.total_packages = Some(n);
                }
                // 不产生事件，避免与 Progress 行交错导致 step 回退
                break 'p None;
            }
            // Progress: resolved 234, reused 222, downloaded 5, added 0
            if let Some(idx) = line.find("Progress:") {
                let rest = &line[idx + "Progress:".len()..];
                let resolved = extract_num(rest, "resolved");
                let downloaded = extract_num(rest, "downloaded");
                let added = extract_num(rest, "added");
                if let Some(a) = added {
                    if a > 0 {
                        break 'p Some((6, format!("已写入 {} 个包", a), self.frac(a)));
                    }
                }
                if let Some(d) = downloaded {
                    if d > 0 {
                        break 'p Some((5, format!("已下载 {} 个包", d), self.frac(d)));
                    }
                }
                if let Some(r) = resolved {
                    // 解析阶段没有可靠总数（resolved 会超过实际包数），不细分
                    break 'p Some((4, format!("已解析 {} 个包", r), 0.0));
                }
                break 'p None;
            }
            // 原生模块构建
            if line.contains("node_modules/")
                && (line.contains("postinstall")
                    || line.contains("preinstall")
                    || line.contains("install:"))
            {
                break 'p Some((7, String::new(), 0.0));
            }
            if line.contains("Done in") {
                break 'p Some((8, String::new(), 0.0));
            }
            None
        };

        // 归一化：step 不倒退
        raw.map(|(step, detail, frac)| {
            let s = self.clamp_step(step);
            (s, detail, frac)
        })
    }

    /// 当前数字 / 总数 → fraction（总数未知时返回 0.0）。
    fn frac(&self, cur: u64) -> f32 {
        match self.total_packages {
            Some(t) if t > 0 => (cur as f32 / t as f32).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}

/// 从字符串里提取 `<key> <数字>` 的数字（key 如 "resolved"）。
pub(crate) fn extract_num(s: &str, key: &str) -> Option<u64> {
    let idx = s.find(key)?;
    let after = &s[idx + key.len()..];
    let digits: String = after
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// 按字节把流切成行的**流式**迭代器（保留不含换行符的原始字节）。
///
/// D16：不能用 `BufRead::lines()`——它按 UTF-8 解析，遇非法字节会**整行丢弃**，
/// 中文 Windows 下 pnpm 的报错行会直接消失。这里只按 \n 切分，解码交给调用方。
///
/// 回归教训（v0.3.6）：曾把本函数写成返回 `Vec<Vec<u8>>`——必须读到 EOF 才返回
/// 整个数组，调用方的 `for` 循环才开始，pnpm 的进度行全挤在进程结束时到达，
/// 进度条从 0.3.0 起卡在 step 3 不动（v0.2.14 用 `BufReader::lines()` 是流式的）。
/// 本类型每次 `read` 到换行就 yield 一行，恢复实时性。
struct LinesReader<R: std::io::Read> {
    reader: R,
    buf: Vec<u8>,
    chunk: [u8; 8192],
    chunk_len: usize,
    chunk_pos: usize,
    eof: bool,
}

impl<R: std::io::Read> LinesReader<R> {
    fn new(reader: R) -> Self {
        Self {
            reader,
            buf: Vec::new(),
            chunk: [0u8; 8192],
            chunk_len: 0,
            chunk_pos: 0,
            eof: false,
        }
    }

    /// 从底层流读更多字节到 chunk。返回 false 表示 EOF 或读失败。
    fn fill_chunk(&mut self) -> bool {
        if self.chunk_pos < self.chunk_len {
            return true;
        }
        if self.eof {
            return false;
        }
        match self.reader.read(&mut self.chunk) {
            Ok(0) | Err(_) => {
                self.eof = true;
                false
            }
            Ok(n) => {
                self.chunk_len = n;
                self.chunk_pos = 0;
                true
            }
        }
    }
}

impl<R: std::io::Read> Iterator for LinesReader<R> {
    type Item = Vec<u8>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if !self.fill_chunk() {
                // EOF：若 buf 还有残留（最后一行无换行）则吐出，否则结束
                if !self.buf.is_empty() {
                    let mut line = std::mem::take(&mut self.buf);
                    if line.last() == Some(&b'\r') {
                        line.pop();
                    }
                    return Some(line);
                }
                return None;
            }
            let b = self.chunk[self.chunk_pos];
            self.chunk_pos += 1;
            if b == b'\n' {
                if self.buf.last() == Some(&b'\r') {
                    self.buf.pop();
                }
                return Some(std::mem::take(&mut self.buf));
            }
            self.buf.push(b);
        }
    }
}

/// 便捷收集版：把整个流读成行数组。仅用于测试与一次性场景；
/// 需要实时处理输出的调用方应直接用 `LinesReader`（保持流式）。
#[cfg(test)]
fn read_lines_bytes<R: std::io::Read>(reader: R) -> Vec<Vec<u8>> {
    LinesReader::new(reader).collect()
}

/// pnpm 的公共参数（目录选项 + reporter + 构建开关）。
///
/// 抽成纯函数以便单测锁定三个易回归点：
///   - 目录选项必须用 `--config.xxx=value`（顶层 `--store-dir` 会报 Unknown option）
///   - 必须带 `--reporter=append-only`（默认 reporter 只发开始/完成两条 Progress，
///     阶段内 fraction 无从推进，进度会从 4% 直接跳到 90%）
///   - 必须显式传 `--config.node-linker=hoisted`（pnpm 11 不再从项目 `.npmrc`
///     读取该 pnpm 专属配置，只写 `.npmrc` 实际会按 isolated 安装）
fn pnpm_common_args(store_dir: &Path, cache_dir: &Path, state_dir: &Path) -> Vec<String> {
    vec![
        // 注意：pnpm add 不接受顶层 --state-dir（报 Unknown option），
        // 统一改用 --config.xxx=value 形式，既不报错也保持"不污染全局目录"的意图。
        format!("--config.store-dir={}", store_dir.to_string_lossy()),
        // I1（GAP-030）：pnpm 11.17 实测 `pnpm config get node-linker` 在只有项目
        // `.npmrc` 时返回 undefined，安装结果 `.modules.yaml` 为 isolated。
        // `--config.*` 是 pnpm add 接受的显式覆盖形式；保留 `.npmrc` 兼容旧 pnpm。
        "--config.node-linker=hoisted".to_string(),
        // v0.4.3：staging 在数据根下，若数据根恰好位于某个 pnpm workspace 内，
        // pnpm 会把 staging 当 workspace 子项目并因 store 不一致报 ERR_PNPM_UNEXPECTED_STORE。
        // 版本安装目录是独立目录，不属于任何用户的 workspace。
        "--ignore-workspace".to_string(),
        format!("--config.cache-dir={}", cache_dir.to_string_lossy()),
        format!("--config.state-dir={}", state_dir.to_string_lossy()),
        // append-only reporter 比默认多输出下载/写入过程中的中间 Progress 行
        // （实测 13 行 vs 8 行），让阶段内的 fraction 能真正推进。
        "--reporter=append-only".to_string(),
        "--config.confirmModulesPurge=false".to_string(),
    ]
}

/// 在 Windows 上调用 pnpm 需要走 cmd，否则可能找不到 .cmd
#[cfg(windows)]
fn pnpm_command() -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let mut c = Command::new("cmd");
    c.arg("/C").arg("pnpm");
    // 静默运行，不弹终端黑框（安装时界面已有阶段式进度提示）
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

#[cfg(not(windows))]
fn pnpm_command() -> Command {
    Command::new("pnpm")
}

/// 安装阶段（旧版阶段文字；整合包分支仍在用，保留）
#[allow(dead_code)]
pub fn parse_stage(line: &str) -> Option<&'static str> {
    if line.contains("resolved") && line.contains("reused") {
        return Some("正在解析依赖...");
    }
    if line.starts_with("Packages:") || line.contains("Packages: +") {
        return Some("正在计算依赖树...");
    }
    if line.contains("Progress: resolved") && line.contains("downloaded") && !line.contains("added")
    {
        return Some("正在下载依赖包...");
    }
    if line.contains("Progress: resolved") && line.contains("added") {
        return Some("正在写入文件...");
    }
    if line.contains("node_modules/")
        && (line.contains("postinstall")
            || line.contains("preinstall")
            || line.contains("install:"))
    {
        return Some("正在构建原生模块...");
    }
    if line.contains("dependencies:") || line.contains("+ @deepseek-ai/dsh") {
        return Some("正在完成安装...");
    }
    if line.contains("Done in") {
        return Some("安装完成");
    }
    None
}

/// 安装指定版本。on_progress 用于推送阶段进度。返回 (是否成功, 消息)
///
/// I2（GAP-031）：实际安装发生在 `versions/.staging-*`，全部成功后再原子 rename
/// 到 `versions/<version>`。失败/中断只会留下 staging（`list()` 忽略），不会把
/// 半成品当作已安装版本。过程日志写入 `<root>/logs/install-*.log`。
pub fn install(
    versions_dir: &Path,
    store_dir: &Path,
    cache_dir: &Path,
    state_dir: &Path,
    version: &str,
    on_progress: &dyn Fn(&ProgressEvent),
    registry: Option<&str>,
) -> (bool, String) {
    let target = versions_dir.join(version);
    if target.join("node_modules").exists() {
        return (false, format!("版本 {} 已安装", version));
    }
    let logs_dir = versions_dir
        .parent()
        .map(|p| p.join("logs"))
        .unwrap_or_else(|| versions_dir.to_path_buf());
    let mut logger = InstallLogger::new(&logs_dir, version, registry);

    // 旧版本遗留的半成品目录（无 node_modules）：清掉后再装，避免挡住 rename。
    if target.exists() {
        logger.line("cleanup", &format!("清理旧半成品目录 {}", target.display()));
        if let Err(e) = std::fs::remove_dir_all(&target) {
            let msg = format!(
                "清理旧半成品目录失败: {}\n\n安装日志：{}",
                e,
                logger.path().display()
            );
            logger.line("error", &msg);
            logger.finish(None, false);
            return (false, msg);
        }
    }

    let staging = versions_dir.join(staging_dir_name(version));
    if staging.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }

    on_progress(&progress(1, String::new(), 0.0));
    logger.begin_stage(1);
    logger.line("staging", &format!("staging={}", staging.display()));
    if let Err(e) = std::fs::create_dir_all(&staging) {
        let msg = format!(
            "创建目录失败: {}\n\n安装日志：{}",
            e,
            logger.path().display()
        );
        logger.line("error", &msg);
        logger.finish(None, false);
        return (false, msg);
    }

    logger.begin_stage(2);
    // 写入一个最小的 package.json
    let pkg = format!(
        "{{\n  \"name\": \"dsh-{}\",\n  \"private\": true,\n  \"version\": \"0.0.0\"\n}}\n",
        version
    );
    if let Err(e) = std::fs::write(staging.join("package.json"), pkg) {
        let _ = std::fs::remove_dir_all(&staging);
        let msg = format!(
            "写入 package.json 失败: {}\n\n安装日志：{}",
            e,
            logger.path().display()
        );
        logger.line("error", &msg);
        logger.finish(None, false);
        return (false, msg);
    }
    // 关键：hoisted 链接模式。dsh 的运行时按 Node 常规方式解析依赖，
    // pnpm 默认的符号链接结构会导致 "Cannot find package" 错误。
    // hoisted 生成扁平化的真实 node_modules（兼容 dsh），
    // 同时底层仍用 store 硬链接，保持磁盘去重。
    // 注意：pnpm 11 不再从项目 .npmrc 读取该配置，真正生效的是
    // pnpm_common_args 里的 `--config.node-linker=hoisted`；此处保留 .npmrc 兼容旧 pnpm。
    if let Err(e) = std::fs::write(
        staging.join(".npmrc"),
        "node-linker=hoisted
",
    ) {
        let _ = std::fs::remove_dir_all(&staging);
        let msg = format!(
            "写入 .npmrc 失败: {}\n\n安装日志：{}",
            e,
            logger.path().display()
        );
        logger.line("error", &msg);
        logger.finish(None, false);
        return (false, msg);
    }

    on_progress(&progress(2, String::new(), 0.0));

    let spec = format!("@deepseek-ai/dsh@{}", version);
    let mut cmd = pnpm_command();
    cmd.current_dir(&staging)
        .arg("add")
        .arg(&spec)
        .args(pnpm_common_args(store_dir, cache_dir, state_dir))
        // 其余固定参数见 pnpm_common_args（抽出以便单测锁定回归点）
        .arg("--config.dangerouslyAllowAllBuilds=true");
    // 可选：自定义 npm 源（换源重试用）
    let mut registry_label = "(默认)".to_string();
    if let Some(reg) = registry {
        if !reg.trim().is_empty() {
            cmd.arg(format!("--config.registry={}", reg.trim()));
            registry_label = reg.trim().to_string();
        }
    }
    logger.line(
        "command",
        &format!("pnpm add {} registry={}", spec, registry_label),
    );
    // 运行时适配（v0.2.9）：若系统缺 Node/pnpm，把便携运行时目录注入子进程 PATH，
    // 使 pnpm 能用便携 Node 运行（root 由 versions_dir 的父目录推出）。
    if let Some(root) = versions_dir.parent() {
        if let Some(new_path) = crate::runtime::path_env_additions(root) {
            cmd.env("PATH", new_path);
        }
    }
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    on_progress(&progress(3, String::new(), 0.0));
    logger.begin_stage(3);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            let msg = format!(
                "启动 pnpm 失败: {}\n\n安装日志：{}",
                e,
                logger.path().display()
            );
            logger.line("error", &msg);
            logger.finish(None, false);
            return (false, msg);
        }
    };

    // pnpm 的 Progress 行实际走 **stdout**（实测），错误信息走 stderr。
    // 两个流都必须读（否则管道填满会假死），且都要解析进度。
    // on_progress 是 &dyn Fn（非 Send），只能在主线程调用——
    // 故两个读线程通过 channel 把「行」发回主线程，主线程统一解析 + 回调。
    // D16：不能用 BufRead::lines()——它按 UTF-8 解析，遇到 GBK 字节会整行丢弃
    // （中文 Windows 下 pnpm 的报错行直接消失）。改为按字节读到 \n，再用统一解码。
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let tx_out = tx.clone();
    let h_out = child.stdout.take().map(move |stdout| {
        std::thread::spawn(move || {
            // 必须用流式 LinesReader（逐行到达就转发），不能 collect 成 Vec——
            // 否则主线程要等进程 EOF 才收到第一行，进度事件全挤在安装结束时。
            for line in LinesReader::new(stdout) {
                let _ = tx_out.send(crate::console_decode::decode_console(&line));
            }
        })
    });
    let h_err = child.stderr.take().map(move |stderr| {
        std::thread::spawn(move || {
            for line in LinesReader::new(stderr) {
                let _ = tx.send(crate::console_decode::decode_console(&line));
            }
        })
    });

    // 主线程消费两个流（所有 sender drop 后 rx 循环自然结束）
    let mut last_step = 0usize;
    let mut last_detail = String::new();
    let mut last_frac = -1.0f32;
    let mut collected = String::new();
    let mut parser = ProgressParser::new();
    for line in rx {
        // 先落原始输出：即使后面解析/分类失败，也有完整现场。
        logger.raw(&line);
        collected.push_str(&line);
        collected.push('\n');
        if let Some((step, detail, frac)) = parser.parse(&line) {
            logger.begin_stage(step);
            let advanced = step > last_step;
            let detail_changed = detail != last_detail;
            let frac_moved = (frac - last_frac).abs() >= 0.003;
            if advanced || detail_changed || frac_moved {
                last_step = step;
                last_detail = detail.clone();
                last_frac = frac;
                on_progress(&progress(step, detail, frac));
            }
        }
    }
    if let Some(h) = h_out {
        let _ = h.join();
    }
    if let Some(h) = h_err {
        let _ = h.join();
    }

    let status = child.wait();
    let ok = matches!(&status, Ok(s) if s.success());
    let exit_code = status.as_ref().ok().and_then(|s| s.code());
    if ok {
        // 成功：原子 rename 到正式版本目录（同一卷内瞬时完成）。
        match std::fs::rename(&staging, &target) {
            Ok(()) => {
                logger.line("rename", &format!("staging -> {}", target.display()));
                logger.begin_stage(INSTALL_TOTAL_STEPS);
                logger.finish(exit_code, true);
                on_progress(&progress(INSTALL_TOTAL_STEPS, String::new(), 1.0));
                (true, format!("已安装 {}", version))
            }
            Err(e) => {
                logger.line("error", &format!("staging 落盘失败: {}", e));
                let cleaned = std::fs::remove_dir_all(&staging);
                logger.line("cleanup", &format!("清理 staging：{:?}", cleaned));
                logger.finish(exit_code, false);
                let msg = format!(
                    "安装完成但无法写入版本目录: {}\n\n安装日志：{}",
                    e,
                    logger.path().display()
                );
                (false, msg)
            }
        }
    } else {
        // 失败/被打断：只清理 staging，不碰正式版本目录。
        logger.line("error", &format!("pnpm 退出异常: {:?}", status));
        let cleaned = std::fs::remove_dir_all(&staging);
        logger.line("cleanup", &format!("清理 staging：{:?}", cleaned));
        logger.finish(exit_code, false);
        let mut msg = friendly_error(collected.trim());
        msg.push_str(&format!("\n\n安装日志：{}", logger.path().display()));
        (false, msg)
    }
}
/// 错误分类（供前端决定弹哪种提示）。
pub fn classify_error(raw: &str) -> &'static str {
    // 私有包下架：ERR_PNPM_FETCH_404 且涉及 @deepseek-ai/*
    if (raw.contains("ERR_PNPM_FETCH_404") || raw.contains("Not Found - 404"))
        && raw.contains("@deepseek-ai")
    {
        return "private-package";
    }
    // 版本不完整（子包缺失或整包缺失）
    // - NO_MATCHING_VERSION：包有、但所需版本没有（镜像版本滞后）
    // - NO_VERSIONS：整包都没有（镜像未同步该子包）
    // 两者根因相同、用户对策相同（换源重试），故归为一类。R-12。
    if raw.contains("ERR_PNPM_NO_MATCHING_VERSION")
        || raw.contains("No matching version found")
        || raw.contains("ERR_PNPM_NO_VERSIONS")
    {
        return "incomplete-version";
    }
    // 网络类
    if raw.contains("ERR_PNPM_FETCH")
        || raw.contains("UND_ERR")
        || raw.contains("ETIMEDOUT")
        || raw.contains("ECONNRESET")
        || raw.contains("ENOTFOUND")
    {
        return "network";
    }
    "unknown"
}

/// 把原始错误转成更易懂的提示
fn friendly_error(raw: &str) -> String {
    // 分类基于完整原文；展示给用户的原始信息按上限截断（完整内容在安装日志里）。
    let shown = tail_excerpt(raw, MAX_ERROR_OUTPUT_CHARS);
    if raw.contains("ERR_PNPM_NO_MATCHING_VERSION")
        || raw.contains("No matching version found")
        || raw.contains("ERR_PNPM_NO_VERSIONS")
    {
        format!(
            "该版本依赖的子包在当前 npm 源缺失（可能是镜像源未同步，或版本发布不完整），无法安装。\n可切换官方源重试；若仍失败请换一个版本。\n\n原始信息：\n{}",
            shown
        )
    } else if raw.contains("ERR_PNPM_FETCH") || raw.contains("UND_ERR") || raw.contains("ETIMEDOUT")
    {
        format!(
            "网络连接失败，请检查网络或稍后重试。\n\n原始信息：\n{}",
            shown
        )
    } else {
        format!("安装失败：\n{}", shown)
    }
}

/// 快速卸载：把版本目录 **rename** 到回收站（瞬时），实际删除交给后台。
///
/// Windows 上 `remove_dir_all` 删 26000 个文件可能要几十秒（NTFS + Defender），
/// 用户盯着"卸载中..."干等。rename 只改目录项，**瞬时完成**；真正的删除放到后台，
/// 由 `maintenance::cleanup_trash`（启动时）或本函数的后台线程负责。
///
/// 返回：(是否成功, 消息)。成功时版本目录已"消失"（rename 到了 trash）。
/// 若 rename 失败（跨卷/被占用），回退到直接 `remove_dir_all`。
pub fn uninstall_fast(versions_dir: &Path, trash_dir: &Path, version: &str) -> (bool, String) {
    let target = versions_dir.join(version);
    if !target.exists() {
        return (false, format!("版本 {} 不存在", version));
    }

    // 确保回收站存在
    let _ = std::fs::create_dir_all(trash_dir);
    // 唯一名：<版本>-<时间戳>-<pid>，避免同名冲突
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dest = trash_dir.join(format!("{}-{}-{}", version, stamp, std::process::id()));

    match std::fs::rename(&target, &dest) {
        Ok(_) => {
            // 后台线程慢慢删回收站里的这份（不阻塞命令返回）
            std::thread::spawn(move || {
                let _ = std::fs::remove_dir_all(&dest);
            });
            (true, format!("已卸载 {}", version))
        }
        Err(_) => {
            // rename 失败（跨卷等）→ 回退直接删（可能慢，但保证功能）
            match std::fs::remove_dir_all(&target) {
                Ok(_) => (true, format!("已卸载 {}", version)),
                Err(e) => {
                    let hint = if e.raw_os_error() == Some(32) {
                        "\n\n可能该版本的 dsh 进程正在运行，持有文件。\n请先关闭对应的 dsh 窗口/终端，再重试。"
                    } else {
                        ""
                    };
                    (false, format!("卸载失败: {}{}", e, hint))
                }
            }
        }
    }
}

/// 查询某个版本是否有效。
/// `.` 开头的目录（如 `.staging-*` 半成品）一律不算已安装版本。
pub fn exists(versions_dir: &Path, version: &str) -> bool {
    if version.is_empty() || version.starts_with('.') {
        return false;
    }
    versions_dir.join(version).join("node_modules").exists()
}

#[cfg(test)]
mod read_lines_bytes_tests {
    use super::{pnpm_common_args, read_lines_bytes};

    #[test]
    fn splits_on_lf() {
        let got = read_lines_bytes(&b"a\nb\nc"[..]);
        assert_eq!(got, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
    }

    #[test]
    fn strips_crlf() {
        let got = read_lines_bytes(&b"a\r\nb\r\n"[..]);
        assert_eq!(got, vec![b"a".to_vec(), b"b".to_vec()]);
    }

    #[test]
    fn keeps_trailing_line_without_newline() {
        let got = read_lines_bytes(&b"a\nb"[..]);
        assert_eq!(got, vec![b"a".to_vec(), b"b".to_vec()]);
    }

    #[test]
    fn preserves_non_utf8_bytes() {
        // GBK 的 "安装失败"，必须原样保留，不丢行
        let raw: &[u8] = &[0xB0, 0xB2, 0xD7, 0xB0, 0xCA, 0xA7, 0xB0, 0xDC];
        let got = read_lines_bytes(raw);
        assert_eq!(got, vec![raw.to_vec()]);
    }

    #[test]
    fn empty_input_yields_no_lines() {
        assert!(read_lines_bytes(&b""[..]).is_empty());
    }

    #[test]
    fn blank_line_is_kept() {
        let got = read_lines_bytes(&b"a\n\nb"[..]);
        assert_eq!(got, vec![b"a".to_vec(), Vec::new(), b"b".to_vec()]);
    }

    /// 回归测试（v0.3.6）：pnpm 参数必须含 append-only reporter。
    ///
    /// 默认 reporter 只发「开始（added 0）」与「完成（added N, done）」两条
    /// Progress 行，阶段内 fraction 无从推进，进度条会从 4% 直接跳到 90%
    /// ——这正是 v0.3.0 起进度条卡住的两个根因之一。任何人把它删掉都应被此测试拦住。
    #[test]
    fn pnpm_args_include_append_only_reporter() {
        let dir = std::path::Path::new("/tmp/x");
        let args = pnpm_common_args(dir, dir, dir);
        assert!(
            args.iter().any(|a| a == "--reporter=append-only"),
            "缺少 append-only reporter，进度条会失去阶段内推进：{:?}",
            args
        );
    }

    /// 回归测试（v0.4.2 I1 / GAP-030）：必须显式传 `--config.node-linker=hoisted`。
    ///
    /// pnpm 11 起不再从项目 `.npmrc` 读取 `node-linker`，只写 `.npmrc` 实际会按
    /// isolated 安装（数万硬链接 + 数千 junction）。该参数是 dsh 正常解析依赖的前提。
    #[test]
    fn pnpm_args_enable_hoisted_node_linker() {
        let dir = std::path::Path::new("/tmp/x");
        let args = pnpm_common_args(dir, dir, dir);
        assert!(
            args.iter().any(|a| a == "--config.node-linker=hoisted"),
            "缺少 --config.node-linker=hoisted（pnpm 11 会按 isolated 安装）：{:?}",
            args
        );
        assert_eq!(
            args.iter()
                .filter(|a| a.starts_with("--config.node-linker"))
                .count(),
            1,
            "node-linker 参数应只出现一次：{:?}",
            args
        );
    }

    /// 回归测试（v0.4.3）：必须传 `--ignore-workspace`。
    ///
    /// 数据根若位于某个 pnpm workspace 内（例如用户把工具放在 JS 项目目录），
    /// pnpm 会把 staging 识别成 workspace 子项目并使用错误 store，
    /// 实测报 ERR_PNPM_UNEXPECTED_STORE。安装目录必须始终独立安装。
    #[test]
    fn pnpm_args_ignore_outer_workspace() {
        let dir = std::path::Path::new("/tmp/x");
        let args = pnpm_common_args(dir, dir, dir);
        assert!(
            args.iter().any(|a| a == "--ignore-workspace"),
            "缺少 --ignore-workspace（祖先目录有 pnpm-workspace.yaml 时安装会报 ERR_PNPM_UNEXPECTED_STORE）：{:?}",
            args
        );
    }
    /// 回归测试：目录选项必须用 `--config.xxx=value` 形式。
    ///
    /// pnpm add 不接受顶层 `--store-dir` 等（报 Unknown option），
    /// 一旦有人改回顶层形式，安装会直接失败。
    #[test]
    fn pnpm_args_use_config_prefix_for_dirs() {
        let dir = std::path::Path::new("/tmp/x");
        let args = pnpm_common_args(dir, dir, dir);
        for key in ["store-dir", "cache-dir", "state-dir"] {
            let prefix = format!("--config.{}=", key);
            assert!(
                args.iter().any(|a| a.starts_with(&prefix)),
                "缺少 {} 参数（必须用 --config 前缀，不能用顶层选项）：{:?}",
                key,
                args
            );
        }
        assert!(
            !args.iter().any(|a| a.starts_with("--store-dir")
                || a.starts_with("--cache-dir")
                || a.starts_with("--state-dir")),
            "不得使用顶层目录选项（pnpm 会报 Unknown option）：{:?}",
            args
        );
    }

    /// 回归测试（v0.3.6）：必须**流式**——第一行在流尚未结束时就要能取到。
    ///
    /// v0.3.0 曾把切行实现成"读到 EOF 返回 Vec"，导致 pnpm 进度事件全挤在
    /// 安装结束时到达，进度条卡在 step 3 不动（0.2.13/0.2.14 正常）。
    #[test]
    fn lines_reader_is_streaming() {
        use super::LinesReader;
        use std::io::{Cursor, Read};
        use std::sync::{Arc, Mutex};

        // 分块 Read：第一次只给 "first\n"，之后才给 "second\n"。
        // 记录每次 read 的调用，证明取第一行时没有把整个流读完。
        struct ChunkedRead {
            chunks: Vec<Vec<u8>>,
            idx: usize,
            reads: Arc<Mutex<usize>>,
        }
        impl Read for ChunkedRead {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                *self.reads.lock().unwrap() += 1;
                if self.idx >= self.chunks.len() {
                    return Ok(0);
                }
                let c = &self.chunks[self.idx];
                self.idx += 1;
                let n = c.len().min(buf.len());
                buf[..n].copy_from_slice(&c[..n]);
                Ok(n)
            }
        }

        let reads = Arc::new(Mutex::new(0));
        let src = ChunkedRead {
            chunks: vec![b"first\n".to_vec(), b"second\n".to_vec()],
            idx: 0,
            reads: reads.clone(),
        };
        let mut it = LinesReader::new(src);
        // 取第一行后，底层只应读过 1 次（尚未触及第二块/EOF）
        assert_eq!(it.next(), Some(b"first".to_vec()));
        assert_eq!(*reads.lock().unwrap(), 1, "取第一行后不应继续读流");
        assert_eq!(it.next(), Some(b"second".to_vec()));
        assert_eq!(it.next(), None);

        // 对照：collect 版本语义不变（一次性收集）
        let collected = read_lines_bytes(Cursor::new(b"x\ny\n"));
        assert_eq!(collected, vec![b"x".to_vec(), b"y".to_vec()]);
    }
}

#[cfg(test)]
mod classify_tests {
    use super::{classify_error, friendly_error};

    #[test]
    fn no_matching_version_is_incomplete() {
        let raw =
            "ERR_PNPM_NO_MATCHING_VERSION  No matching version found for @aws-sdk/types@^3.975.0";
        assert_eq!(classify_error(raw), "incomplete-version");
        assert!(friendly_error(raw).contains("npm 源缺失"));
    }

    #[test]
    fn no_versions_is_incomplete() {
        // R-12：镜像完全没发布该子包，此前被归为 unknown，只弹 toast
        let raw = "ERR_PNPM_NO_VERSIONS  No versions available for @aws-sdk/types";
        assert_eq!(classify_error(raw), "incomplete-version");
        assert!(friendly_error(raw).contains("npm 源缺失"));
    }

    #[test]
    fn fetch_404_on_deepseek_is_private_package() {
        let raw =
            "ERR_PNPM_FETCH_404  GET https://registry.npmjs.org/@deepseek-ai/foo - Not Found - 404";
        assert_eq!(classify_error(raw), "private-package");
    }

    #[test]
    fn network_errors_are_network() {
        for raw in [
            "ERR_PNPM_FETCH_500",
            "UND_ERR_SOCKET",
            "ETIMEDOUT",
            "ECONNRESET",
            "ENOTFOUND",
        ] {
            assert_eq!(classify_error(raw), "network", "raw = {raw}");
        }
    }

    #[test]
    fn unknown_falls_through() {
        assert_eq!(classify_error("something totally unexpected"), "unknown");
    }
}

#[cfg(test)]
mod i2_install_logging_tests {
    use super::*;

    fn tmp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "dsh-install-i2-{}-{}-{}",
            tag,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn staging_name_is_hidden_and_sanitized() {
        let name = staging_dir_name("0.3.0-rc.2");
        assert!(name.starts_with(".staging-"), "name={name}");
        assert!(name.contains("0.3.0-rc.2"));
        let weird = staging_dir_name("../evil/版本");
        assert!(weird.starts_with(".staging-"));
        assert!(
            !weird.contains('/') && !weird.contains('\\'),
            "name={weird}"
        );
    }

    #[test]
    fn log_path_is_sanitized_and_in_logs_dir() {
        let logs = tmp_dir("logpath");
        let p = install_log_path(&logs, "0.3.0/坏");
        assert_eq!(p.parent().unwrap(), logs.as_path());
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with("install-0.3.0__-"), "name={name}");
        assert!(name.ends_with(".log"), "name={name}");
        assert!(!name.contains('/'));
        let _ = std::fs::remove_dir_all(&logs);
    }

    #[test]
    fn cleanup_staging_only_removes_old_hidden_staging_dirs() {
        let base = tmp_dir("cleanup");
        let versions = base.join("versions");
        std::fs::create_dir_all(versions.join(".staging-0.3.0-1").join("node_modules")).unwrap();
        std::fs::create_dir_all(versions.join("0.1.0").join("node_modules")).unwrap();
        std::fs::write(versions.join("note.txt"), b"x").unwrap();

        // 阈值 1 小时：刚创建的 staging 不删。
        assert!(cleanup_staging(&versions, Duration::from_secs(3600)).is_empty());
        assert!(versions.join(".staging-0.3.0-1").exists());

        // 阈值 0：清理 staging，但不动正式版本与普通文件。
        let removed = cleanup_staging(&versions, Duration::ZERO);
        assert_eq!(removed, vec![".staging-0.3.0-1".to_string()]);
        assert!(!versions.join(".staging-0.3.0-1").exists());
        assert!(versions.join("0.1.0").join("node_modules").exists());
        assert!(versions.join("note.txt").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn list_and_exists_ignore_staging_half_products() {
        let base = tmp_dir("list");
        let versions = base.join("versions");
        // 半成品 staging 里已经有 node_modules，也不能被当作已安装版本
        std::fs::create_dir_all(versions.join(".staging-0.2.0-99").join("node_modules")).unwrap();
        std::fs::create_dir_all(versions.join("0.1.0").join("node_modules")).unwrap();

        let got = crate::versions::list(&versions, None, &[]);
        assert_eq!(got.len(), 1, "只应列出正式版本：{:?}", got);
        assert_eq!(got[0].version, "0.1.0");
        assert!(!crate::versions::exists(&versions, ".staging-0.2.0-99"));
        assert!(crate::versions::exists(&versions, "0.1.0"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn tail_excerpt_caps_and_keeps_tail() {
        let short = "hello";
        assert_eq!(tail_excerpt(short, 10), "hello");
        let long: String = "字".repeat(50) + "TAIL";
        let got = tail_excerpt(&long, 10);
        assert!(got.contains("前文已省略"));
        assert!(got.ends_with("TAIL"));
        // 截断后保留的原文部分不超过上限
        let kept = got.rsplit('\n').next().unwrap();
        assert_eq!(kept.chars().count(), 10);

        // 分类仍基于完整原文，不因展示截断而丢失错误码
        let raw = format!("ERR_PNPM_NO_MATCHING_VERSION {}", "x".repeat(20000));
        let msg = friendly_error(&raw);
        assert!(msg.contains("npm 源缺失"));
        assert!(msg.chars().count() < 9000, "len={}", msg.chars().count());
    }

    #[test]
    fn install_logger_records_raw_output_stages_and_result() {
        let logs = tmp_dir("logger");
        let mut logger =
            InstallLogger::new(&logs, "0.3.0-rc.2", Some("https://registry.npmjs.org"));
        logger.line("command", "pnpm add @deepseek-ai/dsh@0.3.0-rc.2");
        logger.begin_stage(3);
        logger.raw("Progress: resolved 1, reused 0, downloaded 1, added 0");
        logger.begin_stage(4);
        logger.finish(Some(0), true);
        let path = logger.path().to_path_buf();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("开始安装 version=0.3.0-rc.2"));
        assert!(text.contains("[pnpm] Progress: resolved 1"));
        assert!(text.contains("3 启动 pnpm 结束 耗时="));
        assert!(text.contains("4 解析依赖 开始"));
        assert!(text.contains("success=true exit_code=0 total="));
        let _ = std::fs::remove_dir_all(&logs);
    }
    #[test]
    fn global_install_log_cap_and_latest_path() {
        let logs = tmp_dir("globalcap");
        std::fs::create_dir_all(&logs).unwrap();
        for i in 0..6 {
            std::fs::write(
                logs.join(format!("install-0.{i}.0-20260101-000000-000-1.log")),
                b"x",
            )
            .unwrap();
        }
        std::fs::write(logs.join("app.log"), b"keep").unwrap();
        prune_install_logs_total(&logs, 3);
        let mut names: Vec<String> = std::fs::read_dir(&logs)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(names.len(), 4, "3 份安装日志 + app.log：{names:?}");
        assert!(names.contains(&"app.log".to_string()));
        assert_eq!(
            latest_install_log(&logs)
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy(),
            "install-0.5.0-20260101-000000-000-1.log"
        );
        let _ = std::fs::remove_dir_all(&logs);
    }
}
