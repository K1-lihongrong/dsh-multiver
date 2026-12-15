//! 启动位置防呆（v0.4.1 F-1，GAP-021）。
//!
//! 便携版把配置、数据与 WebView2 缓存放在 exe 同目录（或数据根）。目录不可写时
//! WebView2 初始化会直接失败（0x800700AA / 0x8000FFFF），用户只看到窗口不出现。
//! 本模块在 Tauri / WebView2 初始化**之前**探测可写性，失败时用 Win32 原生
//! MessageBoxW（不依赖 WebView2）说明原因与正确放置位置，然后干净退出。
//!
//! 设计约束（见 docs/开发缺口.md GAP-021）：
//! - 不修 ACL、不提权、不自动搬目录，只提示；
//! - 正常目录零行为变化：毫秒级探测，不残留文件；
//! - 提示中英双语，系统 UI 为中文时中文在前。

use std::path::Path;

/// 目录是否带「低完整性 + 禁止向上写」标签（DSH workspace 的沙箱标记）。
///
/// 实测（2026-12-10）：DSH workspace 根目录带
/// `Mandatory Label\Low Mandatory Level:(OI)(CI)(NW)`；在其下**新建**的子目录会继承该标签，
/// WebView2 主窗口初始化以 `0x800700AA` 失败；而 workspace 里早于该标签创建的旧目录
/// （如 src-tauri/target/release）没有该标签，程序可以正常启动。
/// 文件级可写性探测发现不了它，必须直接读 mandatory label。
#[cfg(windows)]
pub fn dir_has_low_integrity_no_write_up(dir: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{
        GetAce, ACE_HEADER, ACL, LABEL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    };
    const SYSTEM_MANDATORY_LABEL_ACE_TYPE: u8 = 0x11;
    const SYSTEM_MANDATORY_LABEL_NO_WRITE_UP: u32 = 0x1;
    const LOW_INTEGRITY_RID: u32 = 0x1000;

    let wide: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut sacl: *mut ACL = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let rc = unsafe {
        GetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            LABEL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sacl,
            &mut sd,
        )
    };
    if rc != 0 || sacl.is_null() {
        return false;
    }
    let mut found = false;
    let mut index = 0u32;
    loop {
        let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
        if unsafe { GetAce(sacl, index, &mut ace) } == 0 {
            break;
        }
        let header = unsafe { &*(ace as *const ACE_HEADER) };
        if header.AceType == SYSTEM_MANDATORY_LABEL_ACE_TYPE && header.AceSize >= 20 {
            // ACE 布局：Header(4) + Mask(4) + SID；SID 布局：rev(1)+count(1)+authority(6)+subauth(n*4)
            let mask = unsafe { std::ptr::read_unaligned((ace as *const u8).add(4) as *const u32) };
            let sid = unsafe { (ace as *const u8).add(8) };
            let subauth_count = unsafe { *sid.add(1) } as usize;
            let authority = unsafe { std::slice::from_raw_parts(sid.add(2), 6) };
            let is_label_authority = authority == [0, 0, 0, 0, 0, 16];
            let rid = if subauth_count >= 1 {
                Some(unsafe { std::ptr::read_unaligned(sid.add(8) as *const u32) })
            } else {
                None
            };
            if is_label_authority
                && rid == Some(LOW_INTEGRITY_RID)
                && mask & SYSTEM_MANDATORY_LABEL_NO_WRITE_UP != 0
            {
                found = true;
                break;
            }
        }
        index += 1;
    }
    unsafe {
        LocalFree(sd as _);
    }
    found
}

#[cfg(not(windows))]
pub fn dir_has_low_integrity_no_write_up(_dir: &Path) -> bool {
    false
}

/// 探测目录可写性：创建 → 写入 → 重命名 → 删除 唯一临时文件。
///
/// 任一步失败即判定不可写。返回直接展示给用户的原因（不展开 ACL 术语）。
pub fn probe_writable(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err("程序所在目录不存在或不是目录".to_string());
    }

    // DSH workspace 一类受限目录：文件级操作可能成功，但目录带低完整性标签，
    // WebView2 初始化会以 0x800700AA 失败（实测，见函数注释）。
    if dir_has_low_integrity_no_write_up(dir) {
        return Err(
            "程序目录带低完整性标签（DSH workspace 的沙箱限制）；WebView2 无法初始化".to_string(),
        );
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

    result.map_err(|e| map_probe_error(e.kind(), &e.to_string()))
}

/// 把探测阶段的 IO 错误映射为用户可读原因（纯函数，便于单测各平台分支）。
pub fn map_probe_error(kind: std::io::ErrorKind, raw: &str) -> String {
    match kind {
        std::io::ErrorKind::PermissionDenied => {
            "拒绝写入（目录只读、被沙箱 ACL 限制，或位于需要管理员权限的位置）".to_string()
        }
        std::io::ErrorKind::AlreadyExists => "临时探测文件已存在（目录状态异常）".to_string(),
        _ => format!("写入测试失败：{raw}"),
    }
}

/// 拼装原生提示文案（中英双语；`zh_first` 决定顺序）。
///
/// 抽成纯函数便于单测：不依赖 Win32，也不依赖系统语言。
#[cfg_attr(not(windows), allow(dead_code))]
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
#[cfg_attr(not(windows), allow(dead_code))]
pub fn ui_is_chinese() -> bool {
    true
}

/// 管理器主窗口的 WebView2 用户数据目录（Tauri 默认：%LOCALAPPDATA%\\<identifier>）。
#[cfg(windows)]
pub fn webview_data_dir() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::PathBuf::from(base).join("io.github.K1-lihongrong.dsh-multiver"))
}

#[cfg(not(windows))]
pub fn webview_data_dir() -> Option<std::path::PathBuf> {
    None
}

/// 主窗口创建失败时的原生提示文案（按错误码分流）。
///
/// 为什么分流：0x800700AA 是「WebView2 用户数据目录被占用」（残留进程），
/// 与「WebView2 未安装」无关；统一的「检查 WebView2 是否安装」会把人带偏。
pub fn main_window_failure_hint(err: &str, exe_dir: &Path, webview_dir: Option<&Path>) -> String {
    let data = webview_dir
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(未知)".to_string());
    let log_dir = exe_dir.join("logs");
    if err.contains("0x800700AA")
        || err.contains("在使用中")
        || err.to_ascii_lowercase().contains("in use")
    {
        format!(
            "主窗口无法创建：WebView2 用户数据目录正被占用（0x800700AA）。\n\n\
             通常是上一个管理器或残留的 msedgewebview2 进程还没退出：\n\
               1) 关闭所有 dsh-multiver 窗口；\n\
               2) 在任务管理器结束残留的 msedgewebview2.exe（只结束属于本程序的）；\n\
               3) 等 5~10 秒后重新启动。\n\n\
             WebView2 数据目录：\n  {}\n\n\
             若反复出现，请把 exe 放到普通可写目录后重试。\n\n\
             日志目录：\n  {}",
            data,
            log_dir.display()
        )
    } else if err.contains("0x8000FFFF") {
        format!(
            "主窗口无法创建：WebView2 初始化出现灾难性故障（0x8000FFFF）。\n\n\
             常见原因是 WebView2 数据目录损坏或被占用。可尝试：\n\
               1) 关闭所有 dsh-multiver / msedgewebview2 进程后重试；\n\
               2) 用 dsh-multiver.exe --safe-mode 进入安全模式，执行「重置 WebView2 数据」；\n\
               3) 仍无效时修复或重装 Microsoft Edge WebView2 运行时。\n\n\
             WebView2 数据目录：\n  {}\n\n\
             日志目录：\n  {}",
            data,
            log_dir.display()
        )
    } else {
        format!(
            "主窗口无法创建（WebView2 初始化失败）。\n\n{}\n\n\
             可尝试：检查 Microsoft Edge WebView2 运行时是否安装；把程序放到普通可写目录后重试。\n\n\
             日志目录：\n  {}",
            err,
            log_dir.display()
        )
    }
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
    fn probe_reports_low_integrity_label() {
        let dir = temp_dir("low-label");
        // 普通临时目录不带低完整性标签
        assert!(!dir_has_low_integrity_no_write_up(&dir));
        assert!(probe_writable(&dir).is_ok(), "普通目录不应被标签判定拦截");

        #[cfg(windows)]
        {
            // 给临时目录打上与 DSH workspace 等价的低完整性标签（需要管理员；
            // 命令失败时跳过，不把测试变成环境依赖）。
            let ok = std::process::Command::new("icacls")
                .arg(&dir)
                .arg("/setintegritylevel")
                .arg("(OI)(CI)Low")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            if ok {
                assert!(dir_has_low_integrity_no_write_up(&dir));
                let err = probe_writable(&dir).unwrap_err();
                assert!(err.contains("低完整性"), "{err}");
            }
        }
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
    fn main_window_failure_hint_branches_by_error_code() {
        let exe = Path::new(r"E:\Tools\dsh-multiver");
        let wv = Path::new(r"C:\Users\u\AppData\Local\io.github.K1-lihongrong.dsh-multiver");

        let busy = main_window_failure_hint(
            "WebView2 error: WindowsError(Error { code: HRESULT(0x800700AA), message: \"请求的资源在使用中。\" })",
            exe,
            Some(wv),
        );
        assert!(busy.contains("0x800700AA"), "{busy}");
        assert!(busy.contains("msedgewebview2"), "{busy}");
        assert!(busy.contains("5~10 秒"), "{busy}");
        assert!(
            busy.contains("io.github.K1-lihongrong.dsh-multiver"),
            "{busy}"
        );
        assert!(
            !busy.contains("是否安装"),
            "占用错误不应提示去检查安装: {busy}"
        );

        let fatal = main_window_failure_hint(
            "WebView2 error: WindowsError(Error { code: HRESULT(0x8000FFFF), message: \"灾难性故障\" })",
            exe,
            Some(wv),
        );
        assert!(fatal.contains("0x8000FFFF"), "{fatal}");
        assert!(fatal.contains("--safe-mode"), "{fatal}");

        let generic = main_window_failure_hint("some other error", exe, None);
        assert!(generic.contains("WebView2 运行时是否安装"), "{generic}");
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
    #[test]
    fn probe_error_mapping_keeps_readonly_acl_branch() {
        let msg = map_probe_error(std::io::ErrorKind::PermissionDenied, "denied");
        assert!(msg.contains("只读") && msg.contains("ACL"), "{msg}");
        let msg2 = map_probe_error(std::io::ErrorKind::AlreadyExists, "exists");
        assert!(msg2.contains("已存在"), "{msg2}");
        let msg3 = map_probe_error(std::io::ErrorKind::Other, "boom");
        assert!(msg3.contains("boom"), "{msg3}");
    }

    /// 目录只读时探测必须失败并给出提示，不得误判为可写；普通可写目录仍通过。
    #[test]
    fn probe_rejects_readonly_directory() {
        let dir = temp_dir("readonly");
        assert!(probe_writable(&dir).is_ok());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let old = std::fs::metadata(&dir).unwrap().permissions();
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
            let err = probe_writable(&dir).unwrap_err();
            assert!(err.contains("只读") || err.contains("拒绝写入"), "{err}");
            std::fs::set_permissions(&dir, old).unwrap();
        }
        #[cfg(windows)]
        {
            // 给临时目录加拒绝写入 ACL；icacls 失败（权限不足）时跳过，避免环境依赖。
            let deny = std::process::Command::new("icacls")
                .arg(&dir)
                .arg("/deny")
                .arg("Everyone:(OI)(CI)(W)")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            if deny {
                let err = probe_writable(&dir).unwrap_err();
                assert!(
                    err.contains("只读") || err.contains("ACL") || err.contains("拒绝写入"),
                    "{err}"
                );
                let _ = std::process::Command::new("icacls")
                    .arg(&dir)
                    .arg("/remove:d")
                    .arg("Everyone")
                    .output();
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
