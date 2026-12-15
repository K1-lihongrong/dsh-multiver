<script setup>
import { ref, watch } from "vue";
import {
  setRoot,
  setUseOfficialHome,
  pluginImportPreview,
  pluginImportApply,
  pluginImportRollback,
  storagesSplitPreview,
  storagesSplitApply,
  storagesSplitRollback,
  storagesBackupLegacy,
} from "../api/settings.js";
import { runMaintenance, setAutoMaintenance } from "../api/scan.js";
import { exportBackup as exportBackupApi, previewImport, applyImport } from "../api/backup.js";
import { save, open, ask } from "@tauri-apps/plugin-dialog";
import { useToast } from "../composables/useToast.js";
import { useSharedHomeWarn } from "../composables/useSharedHomeWarn.js";
import { themeMode, setTheme } from "../composables/useTheme.js";
import { langMode, setLang, t } from "../composables/useI18n.js";

// 路径设置 + 维护面板。
// state 由父组件传入（用于显示各目录路径与维护状态）；动作自包含（自己 invoke + emit refresh）。
const props = defineProps({
  state: { type: Object, default: null },
  defaultVersion: { type: String, default: null },
});
const emit = defineEmits(["refresh", "open-dir", "clear-default"]);

const { notify } = useToast();
const { warnSharedHomeEnabled, setWarnSharedHome } = useSharedHomeWarn();

const rootInput = ref("");
const maintBusy = ref("");
// v0.4.1：插件导入（官方 desktop/web → 当前 home 的 web profile）
const importPreview = ref(null);
const lastImportResult = ref(null);
const importBusy = ref(false);
// v0.4.2 H1：storages 分流落地向导（读文件 → diff → 确认 → 备份 → 原子写入 → 回滚）
const splitOpen = ref(false);
const splitBusy = ref(false);
const splitPreview = ref(null);
const optDesktopOnly = ref(false);
const optBridge = ref(true);
const showAllDirs = ref(false); // 「展开全部」：显示 logs/webview/trash/assets

// state 变化时同步根目录输入框（初始 + 应用后刷新都会走到）
watch(
  () => props.state && props.state.root_dir,
  (v) => { if (v != null) rootInput.value = v; },
  { immediate: true }
);

async function applyRoot() {
  try {
    notify(await setRoot(rootInput.value.trim() || null));
    emit("refresh");
  } catch (e) { notify("" + e); }
}

async function resetRoot() {
  rootInput.value = "";
  await applyRoot();
}

/// 切换「复用官方配置目录（~/.dsh）」
async function toggleOfficialHome(on) {
  if (on) {
    // 防呆：首次开启时明确告知"不删数据、可恢复"
    const path = (props.state && props.state.official_home_dir) || "~/.dsh";
    const msg = t("paths.officialHomeConfirm", { path });
    const ok = await ask(msg, { title: t("paths.useOfficialHome"), kind: "info" });
    if (!ok) return;
    try {
      notify(await setUseOfficialHome(true));
      // 目录不存在时不静默：dsh 会自动创建，这里明确提示路径
      emit("refresh");
    } catch (e) {
      notify("" + e);
    }
  } else {
    try {
      notify(await setUseOfficialHome(false));
      emit("refresh");
    } catch (e) {
      notify("" + e);
    }
  }
}

async function openPluginImport() {
  importBusy.value = true;
  try {
    lastImportResult.value = null;
    importPreview.value = await pluginImportPreview(optDesktopOnly.value, optBridge.value);
  } catch (e) {
    notify("" + e);
  } finally {
    importBusy.value = false;
  }
}

async function refreshPluginPreview() {
  if (!importPreview.value) return;
  await openPluginImport();
}

async function applyPluginImport() {
  if (!importPreview.value) return;
  const ok = await ask(t("paths.pluginImportConfirm"), {
    title: t("paths.pluginImportPreview"),
    kind: "warning",
  });
  if (!ok) return;
  importBusy.value = true;
  try {
    const res = await pluginImportApply(optDesktopOnly.value, optBridge.value);
    lastImportResult.value = res;
    if (res.changed === false) {
      notify(t("paths.pluginImportNoChanges"));
    } else {
      const n = Array.isArray(res.applied) ? res.applied.length : 0;
      notify(t("paths.pluginImportDone", { n }));
    }
    importPreview.value = null;
    emit("refresh");
  } catch (e) {
    notify("" + e);
  } finally {
    importBusy.value = false;
  }
}

async function rollbackPluginImport() {
  importBusy.value = true;
  try {
    notify(await pluginImportRollback());
    importPreview.value = null;
    lastImportResult.value = null;
    emit("refresh");
  } catch (e) {
    notify("" + e);
  } finally {
    importBusy.value = false;
  }
}

function openDir(which) {
  emit("open-dir", which);
}

/// 维护：手动触发
async function doMaintenance(kind) {
  maintBusy.value = kind;
  try {
    notify(await runMaintenance(kind));
    emit("refresh");
  } catch (e) {
    notify("" + e);
  } finally {
    maintBusy.value = "";
  }
}

/// 维护：切换自动维护开关
async function toggleAutoMaint(on) {
  try {
    await setAutoMaintenance(on);
    emit("refresh");
  } catch (e) {
    notify("" + e);
  }
}

/// 导出配置 + 版本清单（换机迁移用）
async function exportBackup() {
  try {
    const file = await save({
      title: t("paths.exportBackup"),
      defaultPath: "dsh-multiver-backup.json",
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (!file) return; // 用户取消
    notify(await exportBackupApi(file));
  } catch (e) {
    notify("" + e);
  }
}

/// 导入配置（换机迁移）
async function importBackup() {
  try {
    const file = await open({
      title: t("paths.importBackup"),
      multiple: false,
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (!file) return; // 用户取消
    const filePath = typeof file === "string" ? file : file.path;
    // 先预览
    const preview = await previewImport(filePath);
    const lines = [];
    lines.push(t("paths.importPreviewChanges"));
    lines.push(preview.changes.length ? preview.changes.map((c) => "· " + c).join("\n") : t("paths.importNoChanges"));
    if (preview.missing_versions.length) {
      lines.push("");
      lines.push(t("paths.importMissing", { list: preview.missing_versions.join(", ") }));
    }
    lines.push("");
    lines.push(t("paths.importConfirm"));
    const ok = await ask(lines.join("\n"), { title: t("paths.importBackup"), kind: "warning" });
    if (!ok) return;
    const applied = await applyImport(filePath);
    notify(applied.length ? t("paths.importDone", { list: applied.join("、") }) : t("paths.importNoChanges"));
    emit("refresh");
  } catch (e) {
    notify("" + e);
  }
}


// ── v0.4.2 H1：storages 分流向导 ──
async function openStoragesSplit() {
  splitOpen.value = true;
  splitBusy.value = true;
  try {
    splitPreview.value = await storagesSplitPreview();
  } catch (e) {
    splitPreview.value = null;
    notify("" + e);
  } finally {
    splitBusy.value = false;
  }
}

async function applyStoragesSplit() {
  if (!splitPreview.value) return;
  const ok = await ask(t("paths.storagesSplitConfirm"), {
    title: t("paths.storagesSplitTitle"),
    kind: "warning",
  });
  if (!ok) return;
  splitBusy.value = true;
  try {
    notify(await storagesSplitApply());
    emit("refresh");
    await openStoragesSplit();
  } catch (e) {
    notify("" + e);
  } finally {
    splitBusy.value = false;
  }
}

async function backupLegacyStorages() {
  const ok = await ask(t("paths.storagesLegacyBackupConfirm"), {
    title: t("paths.storagesSplitTitle"),
    kind: "info",
  });
  if (!ok) return;
  splitBusy.value = true;
  try {
    notify(await storagesBackupLegacy());
  } catch (e) {
    notify("" + e);
  } finally {
    splitBusy.value = false;
  }
}

async function rollbackStoragesSplit() {
  const ok = await ask(t("paths.storagesSplitRollbackConfirm"), {
    title: t("paths.storagesSplitTitle"),
    kind: "warning",
  });
  if (!ok) return;
  splitBusy.value = true;
  try {
    notify(await storagesSplitRollback());
    emit("refresh");
    await openStoragesSplit();
  } catch (e) {
    notify("" + e);
  } finally {
    splitBusy.value = false;
  }
}

defineExpose({ openStoragesSplit, openPluginImport });
/// unix 秒 -> 可读时间
function fmtTs(sec) {
  if (!sec) return t("paths.never");
  const d = new Date(sec * 1000);
  const p = (n) => String(n).padStart(2, "0");
  return d.getFullYear() + "-" + p(d.getMonth() + 1) + "-" + p(d.getDate()) + " " +
    p(d.getHours()) + ":" + p(d.getMinutes());
}
</script>

<template>
  <section class="panel">
    <div class="panel-head">
      <h2>{{ t("paths.title") }}</h2>
      <button class="btn small" @click="$emit('clear-default')" v-if="defaultVersion">{{ t("paths.clearDefault") }}</button>
    </div>

    <div class="field">
      <label>{{ t("paths.rootDir") }}</label>
      <div class="field-row">
        <input v-model="rootInput" :placeholder="t('paths.rootPlaceholder')" />
        <button class="btn primary" @click="applyRoot">{{ t("paths.apply") }}</button>
        <button class="btn" @click="resetRoot">{{ t("paths.reset") }}</button>
      </div>
    </div>

    <div class="field-row" style="margin-bottom: 14px;">
      <button class="btn small" @click="exportBackup">{{ t("paths.exportBackup") }}</button>
      <button class="btn small" @click="importBackup">{{ t("paths.importBackup") }}</button>
      <span class="hint" style="font-size: 12px;">{{ t("paths.exportBackupHint") }}</span>
    </div>

    <label class="checkbox-row">
      <input
        type="checkbox"
        :checked="warnSharedHomeEnabled"
        @change="setWarnSharedHome($event.target.checked)"
      />
      <span>{{ t("paths.warnSharedHome") }}</span>
    </label>

    <label class="checkbox-row">
      <input
        type="checkbox"
        :checked="state && state.use_official_dsh_home"
        @change="toggleOfficialHome($event.target.checked)"
        :disabled="!state"
      />
      <span>{{ t("paths.useOfficialHome") }}</span>
    </label>
    <!-- v0.4.2 H1：storages 分流落地向导（仅复用官方 DSH_HOME 时显示） -->
    <div class="maint-rules storages-split-box" style="margin-top: -8px; margin-bottom: 14px;" v-if="state && state.use_official_dsh_home">
      <div class="field-row">
        <button class="btn small" :disabled="splitBusy" @click="openStoragesSplit">{{ t("paths.storagesSplitOpen") }}</button>
        <span class="hint">{{ t("paths.storagesSplitHint") }}</span>
      </div>
      <div v-if="splitOpen && splitPreview" style="margin-top: 10px;">
        <div><strong>{{ t("paths.storagesSplitTitle") }}</strong></div>
        <template v-if="!splitPreview.applicable">
          <div class="hint">{{ splitPreview.reason }}</div>
        </template>
        <template v-else>
          <div class="hint">{{ t("paths.storagesSplitPatch") }}：<code class="inline-path">{{ splitPreview.patch_path }}</code></div>
          <div class="hint">
            {{ splitPreview.exists ? t("paths.storagesSplitFileExists") : t("paths.storagesSplitFileMissing") }}
            · {{ splitPreview.has_marker ? t("paths.storagesSplitHasMarker") : t("paths.storagesSplitNoMarker") }}
          </div>
          <div v-for="w in splitPreview.warnings" :key="w" class="hint plugin-import-warn">{{ w }}</div>
          <div v-if="splitPreview.changed" class="storages-split-diff">
            <div
              v-for="(d, i) in splitPreview.diff"
              :key="i"
              class="diff-line"
              :class="'diff-' + d.kind"
            >{{ d.kind === "add" ? "+ " : d.kind === "remove" ? "- " : "  " }}{{ d.text }}</div>
          </div>
          <div v-else class="hint">{{ t("paths.storagesSplitUpToDate") }}</div>
          <div v-if="splitPreview.backup_path" class="hint">
            {{ t("paths.storagesSplitBackup") }}：<code class="inline-path">{{ splitPreview.backup_path }}</code>
          </div>
          <div class="field-row" style="margin-top: 8px; flex-wrap: wrap;">
            <button class="btn primary" v-if="splitPreview.changed" :disabled="splitBusy" @click="applyStoragesSplit">{{ t("paths.storagesSplitApply") }}</button>
            <button class="btn" v-if="splitPreview.can_rollback" :disabled="splitBusy" @click="rollbackStoragesSplit">{{ t("paths.storagesSplitRollback") }}</button>
            <button class="btn" v-if="splitPreview.legacy_storages_nonempty" :disabled="splitBusy" @click="backupLegacyStorages">{{ t("paths.storagesLegacyBackup") }}</button>
            <button class="btn" @click="splitOpen = false">{{ t("paths.pluginImportCancel") }}</button>
          </div>
        </template>
      </div>
    </div>
    <div class="maint-rules" style="margin-top: -8px; margin-bottom: 14px;">
      <div>{{ t("paths.pluginImportHint") }}</div>
      <div class="field-row" style="margin-top: 8px;">
        <button class="btn small" :disabled="importBusy" @click="openPluginImport">{{ t("paths.pluginImport") }}</button>
        <button class="btn small" :disabled="importBusy" @click="rollbackPluginImport">{{ t("paths.pluginImportRollback") }}</button>
      </div>
      <div v-if="importPreview" style="margin-top: 10px;">
        <div><strong>{{ t("paths.pluginImportPreview") }}</strong></div>
        <div>{{ t("paths.pluginImportTarget") }}：<code class="inline-path">{{ importPreview.target_home }}\profiles\{{ importPreview.target_profile }}</code></div>
        <div v-if="importPreview.add.length">
          {{ t("paths.pluginImportAdd", { n: importPreview.add.length }) }}
          <div v-for="e in importPreview.add" :key="e.name">
            · {{ e.name }}<span v-if="e.local_link" class="hint"> (link)</span><span v-if="e.desktop_only" class="hint"> (desktop-only)</span>
          </div>
        </div>
        <div v-if="importPreview.change && importPreview.change.length">
          {{ t("paths.pluginImportChange", { n: importPreview.change.length }) }}
          <div v-for="e in importPreview.change" :key="e.name">
            · {{ e.name }}：<span class="hint">{{ e.current_spec || "—" }} → {{ e.spec || "—" }}</span>
            <span v-if="e.reason" class="hint">（{{ e.reason }}）</span>
          </div>
        </div>
        <div v-if="importPreview.skipped_desktop_only.length" class="hint">{{ t("paths.pluginImportSkipped", { n: importPreview.skipped_desktop_only.length }) }}</div>
        <div v-if="importPreview.already_present.length" class="hint">{{ t("paths.pluginImportAlready", { n: importPreview.already_present.length }) }}</div>
        <div v-if="importPreview.needs_reinstall && importPreview.needs_reinstall.length" class="hint plugin-import-warn">
          {{ t("paths.pluginImportNeedsReinstall", { n: importPreview.needs_reinstall.length }) }} {{ importPreview.needs_reinstall.join("、") }}
        </div>
        <div v-if="importPreview.node_modules_action === 'junction'" class="hint">{{ t("paths.pluginImportNodeModules") }}：<code class="inline-path">{{ importPreview.node_modules_from }}</code></div>
        <div v-for="w in importPreview.warnings" :key="w" class="hint">{{ w }}</div>
        <label class="checkbox-row"><input type="checkbox" v-model="optDesktopOnly" @change="refreshPluginPreview" /><span>{{ t("paths.pluginImportDesktopOnly") }}</span></label>
        <label class="checkbox-row"><input type="checkbox" v-model="optBridge" @change="refreshPluginPreview" /><span>{{ t("paths.pluginImportBridge") }}</span></label>
        <div class="field-row" style="margin-top: 8px;">
          <button class="btn primary" :disabled="importBusy || !(importPreview.add.length || (importPreview.change && importPreview.change.length) || importPreview.node_modules_action === 'junction')" @click="applyPluginImport">{{ t("paths.pluginImportApply") }}</button>
          <button class="btn" @click="importPreview = null">{{ t("paths.pluginImportCancel") }}</button>
        </div>
      </div>
      <div v-if="lastImportResult" class="maint-rules" style="margin-top: 10px;">
        <div><strong>{{ t("paths.pluginImportResult") }}</strong></div>
        <div class="hint">
          {{ t("paths.pluginImportResultSummary", {
            a: (lastImportResult.added || lastImportResult.applied || []).length,
            c: (lastImportResult.changed_plugins || []).length,
            s: (lastImportResult.already_consistent || []).length,
            k: (lastImportResult.skipped_desktop_only || []).length,
          }) }}
        </div>
        <div v-if="lastImportResult.needs_reinstall && lastImportResult.needs_reinstall.length" class="hint plugin-import-warn">
          {{ t("paths.pluginImportNeedsReinstall", { n: lastImportResult.needs_reinstall.length }) }} {{ lastImportResult.needs_reinstall.join("、") }}
        </div>
        <div class="hint plugin-import-restart">{{ t("paths.pluginImportRestartHint") }}</div>
      </div>
    </div>

    <div class="paths" v-if="state">
      <div class="path-item" @click="openDir('versions')">
        <span class="path-name">versions</span>
        <span class="path-desc">{{ t("paths.versionsDesc") }}</span>
        <code>{{ state.versions_dir }}</code>
      </div>
      <div class="path-item" @click="openDir('home')">
        <span class="path-name">home</span>
        <span class="path-desc">{{ t("paths.homeDesc") }}</span>
        <code>{{ state.home_dir }}</code>
      </div>
      <div class="path-item" @click="openDir('store')">
        <span class="path-name">store</span>
        <span class="path-desc">{{ t("paths.storeDesc") }}</span>
        <code>{{ state.store_dir }}</code>
      </div>
      <div class="path-item" @click="openDir('cache')">
        <span class="path-name">cache</span>
        <span class="path-desc">{{ t("paths.cacheDesc") }}</span>
        <code>{{ state.cache_dir }}</code>
      </div>
      <div class="path-item" @click="openDir('state')">
        <span class="path-name">state</span>
        <span class="path-desc">{{ t("paths.stateDesc") }}</span>
        <code>{{ state.state_dir }}</code>
      </div>

      <!-- 展开后：额外目录（logs/webview/trash/assets） -->
      <template v-if="showAllDirs && state.extra_dirs">
        <div class="path-item" v-for="d in state.extra_dirs" :key="d.name" @click="openDir(d.name)">
          <span class="path-name">{{ d.name }}</span>
          <span class="path-desc">{{ d.desc }}</span>
          <code>{{ d.path }}</code>
        </div>
      </template>
    </div>
    <div class="paths-toggle">
      <button class="btn small" @click="showAllDirs = !showAllDirs">
        {{ showAllDirs ? t("paths.collapse") : t("paths.expandAll") }}
      </button>
      <span class="hint">{{ t("paths.clickToOpen") }}</span>
    </div>

    <!-- 外观与语言 -->
    <div class="maint">
      <label class="checkbox-row" style="margin-bottom: 8px;">
        <span style="font-weight: 600;">{{ t("paths.appearance") }}</span>
      </label>
      <div class="field-row" style="margin-bottom: 8px;">
        <label style="font-size: 12px; color: var(--text-3); min-width: 52px;">{{ t("paths.theme") }}</label>
        <select class="input" style="flex: 1;" :value="themeMode" @change="setTheme($event.target.value)">
          <option value="system">{{ t("paths.themeSystem") }}</option>
          <option value="light">{{ t("paths.themeLight") }}</option>
          <option value="dark">{{ t("paths.themeDark") }}</option>
        </select>
      </div>
      <div class="field-row">
        <label style="font-size: 12px; color: var(--text-3); min-width: 52px;">{{ t("paths.language") }}</label>
        <select class="input" style="flex: 1;" :value="langMode" @change="setLang($event.target.value)">
          <option value="system">{{ t("paths.langSystem") }}</option>
          <option value="zh-CN">简体中文</option>
          <option value="zh-TW">繁體中文</option>
          <option value="en-US">English</option>
          <option value="ja-JP">日本語</option>
          <option value="ko-KR">한국어</option>
        </select>
      </div>
    </div>

    <!-- 维护 -->
    <div class="maint" v-if="state">
      <label class="checkbox-row">
        <input type="checkbox" :checked="state.maintenance.auto_enabled" @change="toggleAutoMaint($event.target.checked)" />
        <span>{{ t("paths.autoMaintenance") }}</span>
      </label>
      <div class="maint-rules">
        <div>{{ t("paths.rule1") }}</div>
        <div>{{ t("paths.rule2") }}</div>
      </div>
      <div class="maint-status">
        <span>{{ t("paths.lastCleanup") }}：{{ fmtTs(state.maintenance.last_cleanup_at) }}（{{ state.maintenance.last_cleanup_count }}）</span>
        <span>{{ t("paths.lastPrune") }}：{{ fmtTs(state.maintenance.last_prune_at) }}</span>
      </div>
      <div class="maint-actions">
        <button class="btn small" @click="doMaintenance('cleanup')" :disabled="!!maintBusy">{{ maintBusy === 'cleanup' ? t("paths.cleaning") : t("paths.cleanup") }}</button>
        <button class="btn small" @click="doMaintenance('prune')" :disabled="!!maintBusy">{{ maintBusy === 'prune' ? t("paths.pruning") : t("paths.prune") }}</button>
        <button class="btn small" @click="openDir('logs')">{{ t("paths.openLogs") }}</button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.field { margin-bottom: 14px; }
.field label { display: block; font-size: 12px; color: var(--text-3); margin-bottom: 6px; }
.field-row { display: flex; gap: 8px; }
.field-row input {
  flex: 1; padding: 8px 12px; border: 1px solid var(--border);
  border-radius: 7px; font-size: 13px; outline: none;
  /* 路径输入框用等宽字体：避免日文字体把反斜杠渲染成 ¥ */
  font-family: ui-monospace, Consolas, "Courier New", monospace;
}
.field-row input:focus { border-color: var(--accent); }
.field-row select {
  flex: 1; padding: 8px 12px; border: 1px solid var(--border);
  border-radius: 7px; font-size: 13px; font-family: inherit; outline: none;
  background: var(--panel-bg); color: var(--text); cursor: pointer;
}
.field-row select:focus { border-color: var(--accent); }
.checkbox-row {
  display: flex; align-items: center; gap: 8px;
  font-size: 12px; color: var(--text-3); margin: 4px 0 14px; cursor: pointer;
}
.checkbox-row input { cursor: pointer; }
.paths { display: flex; flex-direction: column; gap: 6px; }
.path-item {
  display: flex; align-items: center; gap: 10px;
  padding: 8px 12px; border-radius: 8px; cursor: pointer;
  transition: background-color var(--motion-base) var(--ease-standard);
}
.path-item:hover { background: var(--accent-weak); }
.path-name {
  font-size: 12px; font-weight: 600; color: var(--accent);
  min-width: 64px; font-family: ui-monospace, Consolas, monospace;
}
.path-desc { font-size: 11px; color: var(--text-muted); min-width: 180px; }
.path-item code {
  font-size: 12px; color: var(--text-3); overflow: hidden;
  text-overflow: ellipsis; white-space: nowrap;
  /* 路径用等宽字体：避免日文字体把反斜杠渲染成 ¥ */
  font-family: ui-monospace, Consolas, "Courier New", monospace;
}
.inline-path {
  /* 同上：路径用等宽字体，避免日文字体把反斜杠渲染成 ¥ */
  font-family: ui-monospace, Consolas, "Courier New", monospace;
  font-size: 12px;
}
.hint { color: var(--text-muted); font-size: 13px; padding: 8px 0; }
.paths-toggle { display: flex; align-items: center; gap: 10px; padding: 6px 0 2px; }
.paths-toggle .hint { padding: 0; font-size: 12px; }
.maint { margin-top: 16px; padding-top: 14px; border-top: 1px solid var(--gray-chip); }
.maint-rules { font-size: 12px; color: var(--text-3); line-height: 1.8; margin: 4px 0 10px; }
.maint-status { font-size: 12px; color: var(--text-muted); line-height: 1.8; margin-bottom: 10px; }
.maint-status span { display: block; }
.maint-actions { display: flex; gap: 8px; flex-wrap: wrap; }
.maint-actions .btn { color: var(--accent); border-color: var(--accent-border); }
.maint-actions .btn:hover:not(:disabled) { background: var(--accent-weak); border-color: var(--accent); }
/* D22：维护按钮按下态跟随 .btn 统一（浅蓝底），此处仅保留主色描边 */
.maint-actions .btn:active:not(:disabled) { background: var(--accent-weak); border-color: var(--accent); }
.storages-split-diff { margin-top: 8px; max-height: 220px; overflow: auto; border: 1px solid var(--border, #3333); border-radius: 6px; padding: 6px 8px; font-family: ui-monospace, Consolas, monospace; font-size: 12px; line-height: 1.5; white-space: pre; }
.diff-add { color: #1a7f37; background: rgba(46, 160, 67, 0.12); }
.diff-remove { color: #cf222e; background: rgba(248, 81, 73, 0.12); }
.diff-same { color: var(--text-3, #888); }
</style>
