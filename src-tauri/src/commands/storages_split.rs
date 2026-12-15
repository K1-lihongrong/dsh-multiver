//! H1 / H3：storages 分流向导与未分流提示命令（v0.4.2）。
#![allow(unused_imports)]
use super::*;

#[tauri::command]
#[specta::specta]
pub(crate) fn storages_split_preview(
    ctx: tauri::State<'_, crate::AppCtx>,
) -> Result<crate::storages_split::StoragesSplitPreview, String> {
    let (cfg, dirs) = ctx.config_dirs();
    let official = crate::paths::official_dsh_home();
    crate::storages_split::split_preview(&dirs.root, official.as_deref(), &cfg, &dirs.versions)
}

#[tauri::command]
#[specta::specta]
pub(crate) fn storages_split_apply(ctx: tauri::State<'_, crate::AppCtx>) -> Result<String, String> {
    let (cfg, dirs) = ctx.config_dirs();
    let official = crate::paths::official_dsh_home();
    crate::storages_split::split_apply(&dirs.root, official.as_deref(), &cfg, &dirs.versions)
}

/// v0.4.3：把旧共享 `~/.dsh/storages` 复制到 `<root>/backup/legacy-storages-<stamp>/`（不删除源）。
#[tauri::command]
#[specta::specta]
pub(crate) fn storages_backup_legacy(
    ctx: tauri::State<'_, crate::AppCtx>,
) -> Result<String, String> {
    let (_cfg, dirs) = ctx.config_dirs();
    let official = crate::paths::official_dsh_home();
    crate::storages_split::backup_legacy_storages(&dirs.root, official.as_deref())
}

#[tauri::command]
#[specta::specta]
pub(crate) fn storages_split_rollback(
    ctx: tauri::State<'_, crate::AppCtx>,
) -> Result<String, String> {
    let (_cfg, dirs) = ctx.config_dirs();
    crate::storages_split::split_rollback(&dirs.root)
}

/// H3：是否显示「复用官方 home 但未分流」提示条。只读，不写文件。
#[tauri::command]
#[specta::specta]
pub(crate) fn official_home_guard(
    ctx: tauri::State<'_, crate::AppCtx>,
) -> crate::storages_split::OfficialHomeGuard {
    let (cfg, dirs) = ctx.config_dirs();
    let official = crate::paths::official_dsh_home();
    crate::storages_split::guard_status(&dirs.root, official.as_deref(), &cfg)
}

/// H3：用户点击「不再提示」后持久化忽略状态。
#[tauri::command]
#[specta::specta]
pub(crate) fn dismiss_official_home_guard(
    ctx: tauri::State<'_, crate::AppCtx>,
) -> Result<String, String> {
    let (_cfg, dirs) = ctx.config_dirs();
    crate::storages_split::guard_dismiss(&dirs.root)
}
