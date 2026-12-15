import { call, commands } from "./client.js";

export const setRoot = (root) => call(commands.set_root(root));
export const setUseOfficialHome = (enabled) =>
  call(commands.set_use_official_home(enabled));
export const getOfficialHome = () => call(commands.get_official_home());

// v0.4.1：把官方 DSH 的 desktop/web profile 插件清单导入当前 home 的 web profile
export const pluginImportPreview = (includeDesktopOnly = null, includeBridge = null) =>
  call(commands.plugin_import_preview(includeDesktopOnly, includeBridge));
export const pluginImportApply = (includeDesktopOnly = null, includeBridge = null) =>
  call(commands.plugin_import_apply(includeDesktopOnly, includeBridge));
export const pluginImportRollback = () => call(commands.plugin_import_rollback());
// v0.4.2 H1 / H3：storages 分流向导与未分流一次性提示
export const storagesSplitPreview = () => call(commands.storages_split_preview());
export const storagesSplitApply = () => call(commands.storages_split_apply());
export const storagesSplitRollback = () => call(commands.storages_split_rollback());
export const storagesBackupLegacy = () => call(commands.storages_backup_legacy());
export const officialHomeGuard = () => call(commands.official_home_guard());
export const dismissOfficialHomeGuard = () => call(commands.dismiss_official_home_guard());
export const setIsolated = (version, isolated) =>
  call(commands.set_isolated(version, isolated));
