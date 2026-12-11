//! 诊断与导出（S-3）：收集环境/配置/日志摘要，导出脱敏诊断包。
//!
//! 约束：不收集遥测、不上传；日志与配置导出前必须脱敏（token / sk- / Cookie）。
//! 诊断包写到 `<manager_dir>/backup/diagnostics-<ts>.zip`，单文件尾部最多 512 KB，
//! 总量控制在 2 MB 以内。

use crate::config::Config;
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};

/// 环境摘要。
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct DiagEnv {
    pub os: String,
    pub arch: String,
    /// Windows 版本（ProductName + DisplayVersion + build）；其他平台为 None。
    pub windows: Option<String>,
    pub webview2: bool,
    pub disk_free_mb: Option<u64>,
}

/// 安全模式界面展示 + 诊断包内容。
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct Diagnostics {
    pub generated_at: u64,
    /// 进入安全模式的原因（手动 / 连续失败 / 配置损坏 / 白屏）。
    pub mode: String,
    pub exe: String,
    pub manager_dir: String,
    pub root: String,
    pub logs_dir: String,
    pub config_present: bool,
    pub broken_configs: Vec<String>,
    pub startup_failures: u32,
    pub clean_exit: bool,
    pub versions: Vec<String>,
    pub instance_count: usize,
    pub env: DiagEnv,
    /// app.log 尾部（已脱敏），供界面「最近错误」区展示。
    pub recent_errors: String,
}

/// 收集诊断信息。只读，不改任何数据。
pub fn collect(manager_dir: &Path, mode: impl Into<String>) -> Diagnostics {
    let cfg = Config::load(manager_dir);
    let root = cfg.resolve_root(manager_dir);
    let logs_dir = root.join("logs");

    let mut broken_configs = Vec::new();
    if let Ok(rd) = std::fs::read_dir(manager_dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(&format!("{}.broken-", Config::FILE_NAME)) {
                broken_configs.push(name);
            }
        }
    }
    broken_configs.sort();

    let mut versions: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root.join("versions")) {
        for entry in rd.flatten() {
            if entry.path().is_dir() {
                versions.push(entry.file_name().to_string_lossy().to_string());
            }
        }
    }
    versions.sort();

    let startup = crate::safe_mode::state::load(&root);
    let recent_errors = redact(&read_tail(&logs_dir.join("app.log"), 4096));

    Diagnostics {
        generated_at: crate::logging::now_secs(),
        mode: mode.into(),
        exe: std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "(unknown)".to_string()),
        manager_dir: manager_dir.display().to_string(),
        root: root.display().to_string(),
        logs_dir: logs_dir.display().to_string(),
        config_present: manager_dir.join(Config::FILE_NAME).exists(),
        broken_configs,
        startup_failures: startup.consecutive_failures,
        clean_exit: startup.clean_exit,
        versions,
        instance_count: cfg.instances.len(),
        env: collect_env(&root),
        recent_errors,
    }
}

/// 导出脱敏诊断包（zip），返回 zip 路径。
pub fn export_zip(manager_dir: &Path, diag: &Diagnostics) -> Result<PathBuf, String> {
    let backup = manager_dir.join("backup");
    std::fs::create_dir_all(&backup).map_err(|e| format!("创建备份目录失败：{e}"))?;
    let ts = crate::logging::stamp_compact(crate::logging::now_secs());
    let path = backup.join(format!("diagnostics-{ts}.zip"));
    let file = std::fs::File::create(&path).map_err(|e| format!("创建诊断包失败：{e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let diag_json = serde_json::to_vec_pretty(diag).map_err(|e| e.to_string())?;
    write_entry(&mut zip, opts, "diagnostics.json", &diag_json)?;

    let config_path = manager_dir.join(Config::FILE_NAME);
    let config_text = std::fs::read_to_string(&config_path).unwrap_or_else(|_| "{}".to_string());
    write_entry(
        &mut zip,
        opts,
        "config.redacted.json",
        redact(&config_text).as_bytes(),
    )?;

    let root = PathBuf::from(&diag.root);
    let startup_text = std::fs::read_to_string(root.join("state").join("startup.json"))
        .unwrap_or_else(|_| "{}".to_string());
    write_entry(&mut zip, opts, "startup.json", startup_text.as_bytes())?;

    let mut total: usize = diag_json.len() + config_text.len() + startup_text.len();
    const LIMIT: usize = 2 * 1024 * 1024;
    for name in [
        "app.log",
        "frontend.log",
        "maintenance.log",
        "launch-error.log",
    ] {
        if total >= LIMIT {
            break;
        }
        let text = read_tail(&root.join("logs").join(name), 512 * 1024);
        if text.is_empty() {
            continue;
        }
        let redacted = redact(&text);
        total += redacted.len();
        write_entry(&mut zip, opts, &format!("logs/{name}"), redacted.as_bytes())?;
    }

    zip.finish().map_err(|e| format!("写入诊断包失败：{e}"))?;
    Ok(path)
}

fn write_entry<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    opts: zip::write::SimpleFileOptions,
    name: &str,
    bytes: &[u8],
) -> Result<(), String> {
    zip.start_file(name, opts).map_err(|e| e.to_string())?;
    zip.write_all(bytes).map_err(|e| e.to_string())
}

fn read_tail(path: &Path, max: usize) -> String {
    let Ok(bytes) = std::fs::read(path) else {
        return String::new();
    };
    let slice = if bytes.len() > max {
        &bytes[bytes.len() - max..]
    } else {
        &bytes[..]
    };
    String::from_utf8_lossy(slice).to_string()
}

fn collect_env(root: &Path) -> DiagEnv {
    DiagEnv {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        windows: windows_version(),
        webview2: crate::runtime::webview2_installed(),
        disk_free_mb: disk_free_mb(root),
    }
}

#[cfg(windows)]
fn windows_version() -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    let subkey = wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let get = |name: &str| -> Option<String> {
        let key = wide(name);
        let mut buf = [0u16; 512];
        let mut size = (buf.len() * 2) as u32;
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                subkey.as_ptr(),
                key.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut _,
                &mut size,
            )
        };
        if rc != 0 {
            return None;
        }
        let len = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..len]))
    };
    let product = get("ProductName")?;
    let display = get("DisplayVersion").unwrap_or_default();
    let build = get("CurrentBuild").unwrap_or_default();
    Some(
        format!("{product} {display} (build {build})")
            .trim()
            .to_string(),
    )
}

#[cfg(not(windows))]
fn windows_version() -> Option<String> {
    None
}

#[cfg(windows)]
fn disk_free_mb(path: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut free: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok != 0 {
        Some(free / 1024 / 1024)
    } else {
        None
    }
}

#[cfg(not(windows))]
fn disk_free_mb(_path: &Path) -> Option<u64> {
    None
}

/// 脱敏：token=...、sk-...、Cookie/Authorization 整行值。
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        out.push_str(&redact_line(line));
        out.push('\n');
    }
    out
}

fn redact_line(line: &str) -> String {
    let mut result = redact_after_marker(line, "token=");
    result = redact_secret_prefix(&result, "sk-");
    // Cookie / Authorization：值整体替换
    for marker in ["Cookie:", "cookie:", "Authorization:", "authorization:"] {
        if let Some(i) = result.find(marker) {
            let head = &result[..i + marker.len()];
            result = format!("{head} ***");
            break;
        }
    }
    result
}

fn redact_after_marker(line: &str, marker: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find(marker) {
        out.push_str(&rest[..i + marker.len()]);
        out.push_str("***");
        let after = &rest[i + marker.len()..];
        let end = after
            .find(|c: char| c == '&' || c.is_whitespace() || c == '"' || c == '\'')
            .unwrap_or(after.len());
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn redact_secret_prefix(line: &str, prefix: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find(prefix) {
        out.push_str(&rest[..i + prefix.len()]);
        out.push_str("***");
        let after = &rest[i + prefix.len()..];
        let end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(after.len());
        rest = &after[end..];
    }
    out.push_str(rest);
    out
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
            "dsh-safe-diag-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn redacts_tokens_and_keys() {
        let text = "GET http://127.0.0.1:1/?token=abcdef&x=1\nkey=sk-1234567890abcdef\nCookie: a=b";
        let out = redact(text);
        assert!(!out.contains("abcdef&"), "{out}");
        assert!(out.contains("token=***&x=1"), "{out}");
        assert!(!out.contains("1234567890abcdef"), "{out}");
        assert!(out.contains("sk-***"), "{out}");
        assert!(out.contains("Cookie: ***"), "{out}");
    }

    #[test]
    fn collect_reports_versions_and_broken_configs() {
        let root = tmp("collect");
        std::fs::create_dir_all(root.join("versions").join("0.2.0")).unwrap();
        std::fs::create_dir_all(root.join("versions").join("0.1.7")).unwrap();
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::write(root.join("logs").join("app.log"), b"boom token=secret").unwrap();
        std::fs::write(root.join("config.json.broken-20260101"), b"{}").unwrap();
        let diag = collect(&root, "手动");
        assert_eq!(
            diag.versions,
            vec!["0.1.7".to_string(), "0.2.0".to_string()]
        );
        assert_eq!(diag.broken_configs.len(), 1);
        assert!(diag.recent_errors.contains("token=***"));
        assert!(!diag.recent_errors.contains("secret"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn export_zip_contains_redacted_config() {
        let root = tmp("export");
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::write(root.join("logs").join("app.log"), b"token=leakme").unwrap();
        std::fs::write(
            root.join(Config::FILE_NAME),
            br#"{"root_dir":null,"default_version":"sk-shouldhide"}"#,
        )
        .unwrap();
        let diag = collect(&root, "test");
        let zip_path = export_zip(&root, &diag).unwrap();
        let file = std::fs::File::open(&zip_path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut names = Vec::new();
        for i in 0..archive.len() {
            names.push(archive.by_index(i).unwrap().name().to_string());
        }
        assert!(names.contains(&"diagnostics.json".to_string()));
        assert!(names.contains(&"config.redacted.json".to_string()));
        assert!(names.contains(&"logs/app.log".to_string()));
        let mut cfg = String::new();
        use std::io::Read;
        archive
            .by_name("config.redacted.json")
            .unwrap()
            .read_to_string(&mut cfg)
            .unwrap();
        assert!(!cfg.contains("shouldhide"), "{cfg}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
