//! 安全模式窗口（S-2）：独立窗口 + 独立 WebView2 数据目录 + 静态页。
//!
//! 为什么必须独立 `data_directory`：主窗口缓存损坏时，兜底窗口不能复用同一份缓存，
//! 否则一起打不开（开发缺口 GAP-024）。数据目录放 `<root>/state/safe-mode-webview`，
//! 创建失败退回系统临时目录。

use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const LABEL: &str = "safe-mode";

/// 已存在的安全模式窗口。
pub fn existing(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

/// 打开（或聚焦）安全模式窗口。
pub fn open(app: &AppHandle) -> Result<WebviewWindow, String> {
    if let Some(win) = existing(app) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(win);
    }

    let root = app
        .try_state::<crate::AppCtx>()
        .map(|ctx| ctx.dirs_snapshot().root)
        .unwrap_or_else(crate::manager_dir_plain);
    let mut data_dir = root.join("state").join("safe-mode-webview");
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        crate::logging::log_app_error(
            &root,
            "safe-mode",
            &format!("安全模式 WebView2 数据目录创建失败（退回临时目录）：{e}"),
        );
        data_dir = std::env::temp_dir().join("dsh-multiver-safe-mode-webview");
        std::fs::create_dir_all(&data_dir).map_err(|e| format!("创建安全模式数据目录失败：{e}"))?;
    }

    let win = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("safe-mode.html".into()))
        .title("DSH 版本管理器 · 安全模式 / Safe Mode")
        .inner_size(760.0, 620.0)
        .min_inner_size(560.0, 420.0)
        .resizable(true)
        .center()
        .data_directory(data_dir)
        .build()
        .map_err(|e| format!("创建安全模式窗口失败：{e}"))?;

    #[cfg(windows)]
    if let Ok(img) = tauri::image::Image::from_app_icon_resource(256) {
        let _ = win.set_icon(img);
    }
    Ok(win)
}

/// 关闭安全模式窗口（不触发额外逻辑；没有主窗口时进程随之退出）。
pub fn close(app: &AppHandle) {
    if let Some(win) = existing(app) {
        let _ = win.close();
    }
}

/// 白屏看门狗：主窗口创建后 30 秒内若前端未握手 app_ready，则打开安全模式窗口。
///
/// 只打开兜底窗口，**不关闭主窗口**：主界面随后恢复时，用户可关掉安全模式继续用。
/// 调试开关：环境变量 `DSH_MULTIVER_APP_READY_TIMEOUT_SECS` 可改超时秒数（验收用）。
pub fn spawn_ready_watchdog(app: AppHandle, ctx: crate::AppCtx) {
    std::thread::spawn(move || {
        let secs: u64 = std::env::var("DSH_MULTIVER_APP_READY_TIMEOUT_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(30);
        std::thread::sleep(Duration::from_secs(secs.max(1)));

        let sm = ctx.safe_mode();
        if sm.is_app_ready() || sm.main_window_requested() || sm.active() {
            return;
        }
        use tauri::Manager;
        if app.get_webview_window("main").is_none() {
            // 主窗口已被关闭（例如精简启动流程），不触发看门狗
            return;
        }

        let reason = format!("主界面 {secs} 秒内未就绪（白屏看门狗）");
        sm.enter(reason.clone());
        let root = ctx.dirs_snapshot().root;
        crate::logging::log_app_error(&root, "safe-mode", &format!("自动进入安全模式：{reason}"));

        let app2 = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Err(e) = open(&app2) {
                crate::logging::log_app_error(
                    &app2
                        .try_state::<crate::AppCtx>()
                        .map(|c| c.dirs_snapshot().root)
                        .unwrap_or_else(crate::manager_dir_plain),
                    "safe-mode",
                    &format!("白屏看门狗打开安全模式窗口失败：{e}"),
                );
            }
        });
    });
}
