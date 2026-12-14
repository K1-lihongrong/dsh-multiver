//! 安全模式命令（v0.4.1 S-1 ~ S-4）：诊断、导出、修复意图、继续正常启动。
//!
//! 这些命令只被安全模式静态页调用（safe-mode.html），不参与主界面。
//! 应用自有命令不受 capability 限制；安全模式窗口的 capability 只需事件与窗口控制权限。
#![allow(unused_imports)]
use super::*;
use tauri::Manager;

/// 安全模式界面首屏数据：原因 + 诊断摘要。
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct SafeModeInfo {
    pub manual: bool,
    pub config_broken: bool,
    pub reason: String,
    pub diag: crate::safe_mode::diagnose::Diagnostics,
}

fn mode_text(ctx: &crate::AppCtx) -> String {
    ctx.safe_mode()
        .reason()
        .unwrap_or_else(|| "未知".to_string())
}

fn root_of(ctx: &crate::AppCtx) -> std::path::PathBuf {
    ctx.dirs_snapshot().root
}

#[tauri::command]
#[specta::specta]
pub(crate) fn safe_mode_info(ctx: tauri::State<'_, crate::AppCtx>) -> SafeModeInfo {
    let manager_dir = ctx.manager_dir().clone();
    let reason = mode_text(&ctx);
    let diag = crate::safe_mode::diagnose::collect(&manager_dir, reason.clone());
    SafeModeInfo {
        manual: ctx.safe_mode().manual(),
        config_broken: ctx.safe_mode().config_broken(),
        reason,
        diag,
    }
}

/// 首屏就绪握手（主界面 main.js 挂载后调用）：清零失败计数、通知安全模式窗口主界面已恢复。
#[tauri::command]
#[specta::specta]
pub(crate) fn safe_mode_app_ready(
    app: tauri::AppHandle,
    ctx: tauri::State<'_, crate::AppCtx>,
) -> Result<(), String> {
    // 验收调试开关：DSH_MULTIVER_BLOCK_APP_READY=1 时忽略前端握手，
    // 用于验证「白屏看门狗」确实会在超时后打开安全模式窗口（开发缺口 GAP-024）。
    if std::env::var("DSH_MULTIVER_BLOCK_APP_READY")
        .ok()
        .as_deref()
        == Some("1")
    {
        return Ok(());
    }
    ctx.safe_mode().mark_app_ready();
    crate::safe_mode::state::mark_ready(&root_of(&ctx));
    use tauri::Emitter;
    if let Some(win) = app.get_webview_window(crate::safe_mode::window::LABEL) {
        let _ = win.emit("safe-mode:main-recovered", ());
    }
    Ok(())
}

/// 重新采集诊断信息（「刷新」按钮）。
#[tauri::command]
#[specta::specta]
pub(crate) fn safe_mode_diagnostics(
    ctx: tauri::State<'_, crate::AppCtx>,
) -> crate::safe_mode::diagnose::Diagnostics {
    let manager_dir = ctx.manager_dir().clone();
    crate::safe_mode::diagnose::collect(&manager_dir, mode_text(&ctx))
}

/// 导出脱敏诊断包，返回 zip 路径。
#[tauri::command]
#[specta::specta]
pub(crate) fn safe_mode_export(ctx: tauri::State<'_, crate::AppCtx>) -> Result<String, String> {
    let manager_dir = ctx.manager_dir().clone();
    let diag = crate::safe_mode::diagnose::collect(&manager_dir, mode_text(&ctx));
    let path = crate::safe_mode::diagnose::export_zip(&manager_dir, &diag)?;
    Ok(path.display().to_string())
}

/// 记录修复意图；真正执行在下一次启动最前面。
#[tauri::command]
#[specta::specta]
pub(crate) fn safe_mode_repair(
    ctx: tauri::State<'_, crate::AppCtx>,
    action: String,
) -> Result<String, String> {
    let root = root_of(&ctx);
    crate::safe_mode::repair::write_intent(&root, &action)?;
    Ok(format!("修复动作「{action}」已记录，重启后生效"))
}

/// 「继续正常启动」：清空失败计数、创建/显示主窗口、关闭安全模式窗口。
#[tauri::command]
#[specta::specta]
pub(crate) fn safe_mode_continue(
    app: tauri::AppHandle,
    ctx: tauri::State<'_, crate::AppCtx>,
) -> Result<String, String> {
    let root = root_of(&ctx);
    crate::safe_mode::state::clear(&root);
    ctx.safe_mode().mark_main_window_requested();

    match app.get_webview_window("main") {
        Some(main) => {
            let _ = main.unminimize();
            let _ = main.show();
            let _ = main.set_focus();
        }
        None => {
            crate::window::create_main_window(&app).map_err(|e| format!("主窗口创建失败：{e}"))?;
        }
    }
    // 主窗口已起来：退出安全模式状态并关闭兜底窗口（没有主窗口时不会误退进程）。
    ctx.safe_mode().leave();
    crate::safe_mode::window::close(&app);
    Ok("已继续正常启动".to_string())
}

/// 打开日志 / 数据根 / 诊断包目录。
#[tauri::command]
#[specta::specta]
pub(crate) fn safe_mode_open_path(
    ctx: tauri::State<'_, crate::AppCtx>,
    kind: String,
) -> Result<(), String> {
    let root = root_of(&ctx);
    let manager_dir = ctx.manager_dir().clone();
    let target = match kind.as_str() {
        "logs" => root.join("logs"),
        "backup" => manager_dir.join("backup"),
        _ => root.clone(),
    };
    let (ok, msg) = actions::open_folder(&target);
    if ok {
        Ok(())
    } else {
        Err(msg)
    }
}
