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
export const setIsolated = (version, isolated) =>
  call(commands.set_isolated(version, isolated));
