//! 插件导入命令（v0.4.1）：把官方 DSH 的 desktop/web profile 插件清单
//! 合并到当前生效 home 的 profiles/web（内嵌窗口读取的 profile）。
#![allow(unused_imports)]
use super::*;

#[tauri::command]
#[specta::specta]
pub(crate) fn plugin_import_preview(
    ctx: tauri::State<'_, crate::AppCtx>,
    include_desktop_only: Option<bool>,
    include_bridge: Option<bool>,
) -> Result<crate::plugin_import::PluginImportPreview, String> {
    crate::plugin_import::preview(
        ctx.manager_dir(),
        include_desktop_only.unwrap_or(false),
        include_bridge.unwrap_or(true),
    )
}

#[tauri::command]
#[specta::specta]
pub(crate) fn plugin_import_apply(
    ctx: tauri::State<'_, crate::AppCtx>,
    include_desktop_only: Option<bool>,
    include_bridge: Option<bool>,
) -> Result<crate::plugin_import::PluginImportResult, String> {
    crate::plugin_import::apply(
        ctx.manager_dir(),
        include_desktop_only.unwrap_or(false),
        include_bridge.unwrap_or(true),
    )
}

#[tauri::command]
#[specta::specta]
pub(crate) fn plugin_import_rollback(
    ctx: tauri::State<'_, crate::AppCtx>,
) -> Result<String, String> {
    crate::plugin_import::rollback(ctx.manager_dir())
}
