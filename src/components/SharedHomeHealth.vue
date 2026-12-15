<script setup>
import { onMounted, ref } from "vue";
import {
  sharedHomeHealth,
  dsHealthRebuildWebNodeModules,
  dsHealthRecycleWebview,
  dsHealthRecycleIdleHome,
  dsHealthEmptyTrash,
  dsHealthMoveSensevoiceModel,
  dsHealthRestoreSensevoiceModel,
} from "../api/plugins.js";
import { ask } from "@tauri-apps/plugin-dialog";
import { scanHomeObservability } from "../api/instances.js";
import { t } from "../composables/useI18n.js";
import { useToast } from "../composables/useToast.js";
import { withTimeout } from "../composables/useAsyncTimeout.js";

const props = defineProps({
  version: { type: String, required: true },
});
const emit = defineEmits(["close"]);
const { notify } = useToast();
const loading = ref(false);
const report = ref(null);
const error = ref("");
const busyAction = ref("");
// H6：健康检查内的折叠区（按需扫描；不读会话内容）
const obs = ref(null);
const obsBusy = ref(false);

async function loadObs(force) {
  if (obsBusy.value) return;
  obsBusy.value = true;
  try {
    obs.value = await scanHomeObservability(!!force);
  } catch (e) {
    notify("" + e);
  } finally {
    obsBusy.value = false;
  }
}
function fmtObsBytes(n) {
  const mb = (n || 0) / 1024 / 1024;
  return mb >= 1024 ? (mb / 1024).toFixed(2) + " GB" : mb.toFixed(1) + " MB";
}
function fmtObsDate(sec) {
  if (!sec) return "";
  const d = new Date(sec * 1000);
  const p = (n) => String(n).padStart(2, "0");
  return d.getFullYear() + "-" + p(d.getMonth() + 1) + "-" + p(d.getDate());
}

async function run() {
  loading.value = true;
  error.value = "";
  try {
    report.value = await withTimeout(
      sharedHomeHealth(props.version),
      20000,
      t("dsplugins.healthTimeout"),
    );
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
}

async function copyReport() {
  if (!report.value) return;
  try {
    await navigator.clipboard.writeText(JSON.stringify(report.value, null, 2));
    notify(t("dsplugins.healthCopied"));
  } catch (_) {
    notify(t("dsplugins.healthCopyFailed"));
  }
}

function actionLabel(item) {
  const key = `dsplugins.healthAction_${item.action}`;
  const label = t(key);
  return label && label !== key ? label : (item.action_label || item.action);
}

/// H2：逐项动作。破坏性动作（secondary）先二次确认；不自动卸载/删除用户数据。
async function runAction(item) {
  if (!item.action || busyAction.value) return;
  if (item.action === "open_storages_split") {
    window.dispatchEvent(new CustomEvent("dsh-multiver-open-storages-split"));
    emit("close");
    return;
  }
  if (item.action === "open_plugin_import") {
    window.dispatchEvent(new CustomEvent("dsh-multiver-open-plugin-import"));
    emit("close");
    return;
  }
  if (item.action === "open_plugin_panel") {
    emit("close");
    return;
  }
  if (item.secondary) {
    const ok = await ask(t("dsplugins.healthConfirmAction", { title: item.title }), {
      title: t("dsplugins.healthTitle"),
      kind: "warning",
    });
    if (!ok) return;
  }
  busyAction.value = item.id;
  try {
    let msg = "";
    switch (item.action) {
      case "rebuild_node_modules":
        msg = await dsHealthRebuildWebNodeModules(props.version);
        break;
      case "recycle_webview":
        msg = await dsHealthRecycleWebview(item.target);
        break;
      case "recycle_idle_home":
        msg = await dsHealthRecycleIdleHome();
        break;
      case "empty_trash":
        msg = await dsHealthEmptyTrash();
        break;
      case "move_sensevoice_model":
        msg = await dsHealthMoveSensevoiceModel(props.version);
        break;
      case "restore_sensevoice_model":
        msg = await dsHealthRestoreSensevoiceModel();
        break;
      default:
        break;
    }
    if (msg) notify(msg);
    await run();
  } catch (e) {
    notify("" + e);
  } finally {
    busyAction.value = "";
  }
}

onMounted(run);
</script>

<template>
  <div class="dp-modal-mask" @click.self="emit('close')">
    <div class="dp-modal dp-health-modal">
      <div class="dp-modal-head">
        <span class="dp-modal-title">{{ t("dsplugins.healthTitle") }}</span>
        <button class="dp-icon-btn" @click="emit('close')">✕</button>
      </div>
      <div class="dp-modal-desc">{{ t("dsplugins.healthDesc") }}</div>
      <div v-if="loading" class="dp-modal-desc">
        <span class="dp-spinner"></span>
        <span style="margin-left: 6px">{{ t("dsplugins.healthScanning") }}</span>
      </div>
      <pre v-else-if="error" class="dp-log-body dp-modal-log">{{ error }}</pre>
      <template v-else-if="report">
        <div class="dp-health-summary">
          <span>{{ t("dsplugins.healthScanned", { n: report.summary.scanned }) }}</span>
          <span>{{ t("dsplugins.healthStale", { n: report.summary.stale }) }}</span>
          <span>{{ t("dsplugins.healthDangling", { n: report.summary.dangling }) }}</span>
          <span>{{ t("dsplugins.healthDuplicate", { n: report.summary.duplicate }) }}</span>
        </div>
        <div class="dp-health-home">{{ report.home }}</div>
        <details class="dp-health-obs" @toggle="$event.target.open && !obs && loadObs(false)">
          <summary>{{ t("observability.title") }}</summary>
          <div class="hint">{{ t("observability.hint") }}</div>
          <div class="hint">{{ t("observability.logicalHint") }}</div>
          <div v-if="obsBusy" class="hint">{{ t("observability.scanning") }}</div>
          <template v-else-if="obs">
            <div class="hint">
              {{ t("observability.attribVersions") }} {{ fmtObsBytes(obs.usage.versions_bytes) }} ·
              {{ t("observability.attribHomes") }} {{ fmtObsBytes(obs.usage.homes_bytes) }} ·
              {{ t("observability.attribStore") }} {{ fmtObsBytes(obs.usage.store_bytes) }} ·
              {{ t("observability.attribWebview") }} {{ fmtObsBytes(obs.usage.webview_bytes) }} ·
              {{ t("observability.attribSharedHome") }} {{ fmtObsBytes(obs.usage.shared_home_bytes) }} ·
            {{ t("observability.attribOfficialHome") }} {{ fmtObsBytes(obs.usage.official_home_bytes ?? 0) }} ·
            {{ t("observability.attribBackup") }} {{ fmtObsBytes(obs.usage.backup_bytes ?? 0) }} ·
            {{ t("observability.attribModpacks") }} {{ fmtObsBytes(obs.usage.modpacks_bytes ?? 0) }} ·
              {{ t("observability.attribTrash") }} {{ fmtObsBytes(obs.usage.trash_bytes) }}
            </div>
            <div v-for="h in obs.homes" :key="h.kind + h.id" class="hint">
              <code>{{ h.name }}</code>：{{ t("observability.sessions", { n: h.sessions }) }} ·
              {{ h.latest_session_at ? t("observability.latest", { t: fmtObsDate(h.latest_session_at) }) : t("observability.noSession") }} ·
              {{ fmtObsBytes(h.size_bytes) }}
            </div>
            <button class="dp-btn" @click="loadObs(true)" :disabled="obsBusy">{{ t("observability.refresh") }}</button>
          </template>
        </details>

        <!-- H2 可操作清单：检测项 → 原因 / 风险 / 建议 / 动作 -->
        <template v-if="Array.isArray(report.items)">
          <div v-if="!report.items.length" class="dp-modal-hint">{{ t("dsplugins.healthNoIssues") }}</div>
          <div v-else class="dp-health-list">
            <div class="dp-health-issue" v-for="item in report.items" :key="item.id">
              <div class="dp-health-issue-head">
                <strong>{{ item.title }}</strong>
                <span class="dp-badge">{{ t(`dsplugins.healthCat_${item.category}`) }}</span>
              </div>
              <div class="dp-modal-hint"><b>{{ t("dsplugins.healthReason") }}</b>：{{ item.reason }}</div>
              <div class="dp-modal-hint"><b>{{ t("dsplugins.healthRisk") }}</b>：{{ item.risk }}</div>
              <div class="dp-modal-hint"><b>{{ t("dsplugins.healthSuggestion") }}</b>：{{ item.suggestion }}</div>
              <div v-if="item.action" class="dp-modal-actions" style="justify-content: flex-start; margin-top: 6px;">
                <button
                  class="dp-btn"
                  :class="{ 'dp-btn-primary': !item.secondary }"
                  :disabled="!!busyAction"
                  @click="runAction(item)"
                >{{ busyAction === item.id ? t("dsplugins.healthWorking") : actionLabel(item) }}</button>
              </div>
            </div>
          </div>
        </template>
        <!-- 兼容旧后端 / 旧测试 mock：没有 items 字段时展示旧版 issues -->
        <template v-else>
          <div v-if="!report.issues.length" class="dp-modal-hint">{{ t("dsplugins.healthNoIssues") }}</div>
          <div v-else class="dp-health-list">
            <div class="dp-health-issue" v-for="(issue, i) in report.issues" :key="i">
              <div class="dp-health-issue-head">
                <code>{{ issue.package }}</code>
                <span class="dp-badge">{{ issue.kind }}</span>
              </div>
              <div class="dp-modal-hint">{{ issue.detail }}</div>
              <code v-if="issue.target" class="dp-meta-code">{{ issue.target }}</code>
            </div>
          </div>
        </template>
        <div class="dp-modal-hint">{{ t("dsplugins.healthRecommendation") }}</div>
      </template>
      <div class="dp-modal-actions">
        <button class="dp-btn" @click="copyReport" :disabled="!report">{{ t("dsplugins.healthCopy") }}</button>
        <button class="dp-btn" @click="run" :disabled="loading">{{ t("dsplugins.healthRetry") }}</button>
        <button class="dp-btn dp-btn-primary" @click="emit('close')">{{ t("dsplugins.close") }}</button>
      </div>
    </div>
  </div>
</template>
