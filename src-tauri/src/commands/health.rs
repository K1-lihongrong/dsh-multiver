//! H2 / I3 健康检查动作命令（v0.4.2）：重建链接、回收进 trash、清空回收站、
//! 可逆移动/恢复 SenseVoice 模型。破坏性动作由前端二次确认后调用。
#![allow(unused_imports)]
use super::*;
use std::path::{Component, Path, PathBuf};

fn health_stamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "{}-{:03}",
        crate::logging::stamp_compact(now.as_secs()),
        now.subsec_millis()
    )
}

fn move_into_trash(trash: &Path, src: &Path, tag: &str) -> Result<PathBuf, String> {
    if std::fs::symlink_metadata(src).is_err() {
        return Err(format!("目标不存在：{}", src.display()));
    }
    std::fs::create_dir_all(trash).map_err(|e| format!("创建回收站失败：{e}"))?;
    let name = src
        .file_name()
        .map(|n| n.to_string_lossy().replace(['/', '\\'], "_"))
        .unwrap_or_else(|| "item".to_string());
    let dst = trash.join(format!("{}-{}-{}", tag, health_stamp(), name));
    std::fs::rename(src, &dst).map_err(|e| format!("移入回收站失败（{}）：{e}", src.display()))?;
    Ok(dst)
}

/// 重建 profiles/web/node_modules：旧目录/悬空链接先移入 trash，再链接到 desktop。
#[tauri::command]
#[specta::specta]
pub(crate) fn ds_health_rebuild_web_node_modules(
    ctx: tauri::State<'_, crate::AppCtx>,
    version: String,
) -> Result<String, String> {
    let (cfg, dirs) = ctx.config_dirs();
    let home = crate::paths::resolve_home(&cfg, &dirs, &version);
    let web_dir = home.join("profiles").join("web");
    let web_nm = web_dir.join("node_modules");
    let desktop_nm = home.join("profiles").join("desktop").join("node_modules");
    if !desktop_nm.is_dir() {
        return Err(format!(
            "desktop profile 的 node_modules 不存在：{}；请先运行一次桌面版 DSH 或检查路径",
            desktop_nm.display()
        ));
    }
    std::fs::create_dir_all(&web_dir).map_err(|e| format!("创建 web profile 失败：{e}"))?;
    let moved = if std::fs::symlink_metadata(&web_nm).is_ok() {
        Some(move_into_trash(
            &dirs.trash,
            &web_nm,
            "health-web-node-modules",
        )?)
    } else {
        None
    };
    crate::plugin_import::create_junction(&web_nm, &desktop_nm)?;
    if !web_nm.exists() {
        return Err("链接已创建但无法访问目标，请检查 desktop profile 的 node_modules".to_string());
    }
    Ok(match moved {
        Some(p) => format!(
            "已重建 profiles/web/node_modules -> {}（旧内容移至 {}）",
            desktop_nm.display(),
            p.display()
        ),
        None => format!(
            "已创建 profiles/web/node_modules -> {}",
            desktop_nm.display()
        ),
    })
}

/// 回收旧布局 EBWebView 或孤立 webview 目录：移入 trash/。
#[tauri::command]
#[specta::specta]
pub(crate) fn ds_health_recycle_webview(
    ctx: tauri::State<'_, crate::AppCtx>,
    target: String,
) -> Result<String, String> {
    let (_cfg, dirs) = ctx.config_dirs();
    let rel = Path::new(&target);
    if target.trim().is_empty()
        || rel.is_absolute()
        || !rel.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("非法 webview 目标路径".to_string());
    }
    let src = dirs.webview.join(rel);
    let tag = format!("health-webview-{}", target.replace(['/', '\\'], "_"));
    let dst = move_into_trash(&dirs.trash, &src, &tag)?;
    Ok(format!(
        "已将 webview/{} 移入回收站：{}",
        target,
        dst.display()
    ))
}

/// 复用官方 home 时，将闲置的共享 home 移入 trash/（二次确认后由前端调用）。
#[tauri::command]
#[specta::specta]
pub(crate) fn ds_health_recycle_idle_home(
    ctx: tauri::State<'_, crate::AppCtx>,
) -> Result<String, String> {
    let (cfg, dirs) = ctx.config_dirs();
    if !cfg.use_official_dsh_home {
        return Err("仅在复用官方 DSH_HOME 时才能回收闲置的共享 home".to_string());
    }
    if !dirs.home.is_dir() {
        return Err("共享 home 不存在或已回收".to_string());
    }
    let dst = move_into_trash(&dirs.trash, &dirs.home, "health-home")?;
    logging::log_maintenance(&dirs.root, &format!("回收闲置共享 home：{}", dst.display()));
    Ok(format!("已将闲置共享 home 移入回收站：{}", dst.display()))
}

/// 清空回收站（不可恢复；前端二次确认）。
#[tauri::command]
#[specta::specta]
pub(crate) fn ds_health_empty_trash(
    ctx: tauri::State<'_, crate::AppCtx>,
) -> Result<String, String> {
    let (_cfg, dirs) = ctx.config_dirs();
    let n = crate::maintenance::cleanup_trash(&dirs.trash);
    logging::log_maintenance(&dirs.root, &format!("手动清空回收站：{} 项", n));
    Ok(format!("已清空回收站（{} 项）", n))
}

/// I3：把 SenseVoice 大模型移入 <root>/backup/（可恢复，不删除）。
#[tauri::command]
#[specta::specta]
pub(crate) fn ds_health_move_sensevoice_model(
    ctx: tauri::State<'_, crate::AppCtx>,
    version: String,
) -> Result<String, String> {
    let (cfg, dirs) = ctx.config_dirs();
    let home = crate::paths::resolve_home(&cfg, &dirs, &version);
    let msg = crate::shared_home::move_sensevoice_model(&dirs.root, &home)?;
    logging::log_maintenance(&dirs.root, &msg);
    Ok(msg)
}

/// I3：从 backup 恢复 SenseVoice 模型到原路径。
#[tauri::command]
#[specta::specta]
pub(crate) fn ds_health_restore_sensevoice_model(
    ctx: tauri::State<'_, crate::AppCtx>,
) -> Result<String, String> {
    let (_cfg, dirs) = ctx.config_dirs();
    let msg = crate::shared_home::restore_sensevoice_model(&dirs.root)?;
    logging::log_maintenance(&dirs.root, &msg);
    Ok(msg)
}
