//! 启动位置防呆（v0.4.1 F-1，GAP-021）。
//!
//! 便携版把配置、数据与 WebView2 缓存放在 exe 同目录（或数据根）。目录不可写时
//! WebView2 初始化会直接失败（0x800700AA / 0x8000FFFF），用户只看到窗口不出现。
//! 本模块在 Tauri / WebView2 初始化**之前**探测可写性，失败时用 Win32 原生
//! MessageBoxW（不依赖 WebView2）说明原因与正确放置位置，然后干净退出。
//!
//! 设计约束（见 docs/后续版本路线图.md §10.3）：
//! - 不修 ACL、不提权、不自动搬目录，只提示；
//! - 正常目录零行为变化：毫秒级探测，不残留文件；
//! - 提示中英双语，系统 UI 为中文时中文在前。

use std::path::Path;

/// 探测目录可写性：创建 → 写入 → 重命名 → 删除 唯一临时文件。
///
/// 任一步失败即判定不可写。返回直接展示给用户的原因（不展开 ACL 术语）。
pub fn probe_writable(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err("程序所在目录不存在或不是目录".to_string());
    }

    // 唯一名：进程号 + 纳秒。create_new 保证绝不覆盖用户已有文件。
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let base = format!(".dsh-multiver-write-probe-{}-{}", std::process::id(), stamp);
    let probe = dir.join(&base);
    let renamed = dir.join(format!("{base}.renamed"));

    let result = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)?;
        file.write_all(b"dsh-multiver")?;
        file.sync_all()?;
        drop(file);
        // 重命名覆盖「能创建但不能改名/删除」的 partial-write 目录。
        std::fs::rename(&probe, &renamed)?;
        Ok(())
    })();

    // 无论成败都清理，避免在用户目录里留垃圾。
    let _ = std::fs::remove_file(&probe);
    let _ = std::fs::remove_file(&renamed);

    result.map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => {
            "拒绝写入（目录只读、被沙箱 ACL 限制，或位于需要管理员权限的位置）".to_string()
        }
        std::io::ErrorKind::AlreadyExists => "临时探测文件已存在（目录状态异常）".to_string(),
        _ => format!("写入测试失败：{e}"),
    })
}

/// 拼装原生提示文案（中英双语；`zh_first` 决定顺序）。
///
/// 抽成纯函数便于单测：不依赖 Win32，也不依赖系统语言。
pub fn hint_text(exe_dir: &Path, log_dir: &Path, reason: &str, zh_first: bool) -> String {
    let zh = format!(
        "DSH 版本管理器无法在当前目录读写。\n\n\
         程序目录：\n  {}\n\n\
         失败原因：\n  {}\n\n\
         本工具是便携版：配置、数据与 WebView2 缓存放在程序目录旁，目录不可写时界面无法初始化。\n\
         这不是程序损坏。请把 dsh-multiver.exe 移到普通可写目录后重新打开，例如桌面、下载目录或任意用户目录。\n\
         不要放在 DSH workspace（沙箱 ACL 会拒绝写入）、C:\\Program Files 或只读目录。\n\n\
         日志位置：\n  {}",
        exe_dir.display(),
        reason,
        log_dir.display()
    );
    let en = format!(
        "DSH Version Manager cannot write to its current folder.\n\n\
         Program folder:\n  {}\n\n\
         Reason:\n  {}\n\n\
         This is a portable build: config, data and the WebView2 cache live next to the executable,\n\
         so the UI cannot start when the folder is not writable.\n\
         The program is not corrupted. Move dsh-multiver.exe to a normal writable folder\n\
         (Desktop, Downloads, any user folder) and open it again.\n\
         Do not use a DSH workspace (its sandbox ACL denies writes), C:\\Program Files, or a read-only folder.\n\n\
         Logs:\n  {}",
        exe_dir.display(),
        reason,
        log_dir.display()
    );
    if zh_first {
        format!("{zh}\n\n────────────────────\n\n{en}")
    } else {
        format!("{en}\n\n────────────────────\n\n{zh}")
    }
}

/// 系统 UI 语言是否为中文（决定提示语言顺序）。
///
/// 用 LANGID 主语言 id 判断：0x04 = 中文。取不到时按英文优先（更保守，
/// 中英都在同一段文案里，顺序只影响可读性）。
#[cfg(windows)]
pub fn ui_is_chinese() -> bool {
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    let langid = unsafe { GetUserDefaultUILanguage() };
    (langid & 0x03FF) == 0x04
}

#[cfg(not(windows))]
pub fn ui_is_chinese() -> bool {
    true
}

/// 弹出原生阻塞提示。Windows 用 MessageBoxW（不依赖 WebView2）；其他平台打到 stderr。
#[cfg(windows)]
pub fn show_blocking_hint(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    const CAPTION: &str = "DSH 版本管理器 / DSH Version Manager";
    let wtext: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let wcap: Vec<u16> = CAPTION.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wtext.as_ptr(),
            wcap.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
pub fn show_blocking_hint(text: &str) {
    eprintln!("{text}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "dsh-placement-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn probe_succeeds_and_leaves_no_files() {
        let dir = temp_dir("ok");
        assert!(probe_writable(&dir).is_ok());
        let leftovers: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert!(leftovers.is_empty(), "探测后不应残留文件：{leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_fails_on_missing_dir() {
        let dir = temp_dir("missing");
        let missing = dir.join("does-not-exist");
        let err = probe_writable(&missing).unwrap_err();
        assert!(err.contains("不存在"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_fails_when_target_is_a_file() {
        let dir = temp_dir("file");
        let file = dir.join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        let err = probe_writable(&file).unwrap_err();
        assert!(err.contains("不存在"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hint_is_bilingual_and_ordered() {
        let exe = Path::new(r"E:\Tools\dsh-multiver");
        let log = Path::new(r"E:\Tools\dsh-multiver\logs");
        let zh = hint_text(exe, log, "拒绝写入", true);
        assert!(zh.contains("普通可写目录"));
        assert!(zh.contains("Program Files"));
        assert!(
            zh.find("程序目录").unwrap() < zh.find("Program folder").unwrap(),
            "中文优先时中文应在英文前"
        );
        assert!(zh.contains(&exe.display().to_string()));

        let en = hint_text(exe, log, "denied", false);
        assert!(en.contains("writable folder"));
        assert!(
            en.find("Program folder").unwrap() < en.find("程序目录").unwrap(),
            "英文优先时英文应在中文前"
        );
        assert!(en.contains(&log.display().to_string()));
    }
}
