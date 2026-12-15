import { test, expect } from "@playwright/test";
import { mockTauri, makeVersion, makeInstance } from "./helpers.js";

// v0.4.2：H1 分流向导 / H2 可操作体检 / H3 未分流提示 / I4 安装预期 / H6 会话与占用
const PROFILE = {
  name: "web",
  path: "D:/dsh/profiles/web",
  plugins: [],
};

const SPLIT_PREVIEW = {
  applicable: true,
  reason: "",
  patch_path: "C:/Users/u/.dsh/cordis.patch.yml",
  exists: true,
  before: "- id: user-plugin\n  config:\n    enabled: true",
  after: "- id: user-plugin\n  config:\n    enabled: true\n# dsh-multiver:storages-split:begin\n- id: storage-json\n  config:\n    root: !!js expr\n# dsh-multiver:storages-split:end",
  diff: [
    { kind: "same", text: "- id: user-plugin" },
    { kind: "same", text: "  config:" },
    { kind: "same", text: "    enabled: true" },
    { kind: "add", text: "# dsh-multiver:storages-split:begin" },
    { kind: "add", text: "- id: storage-json" },
    { kind: "add", text: "    root: !!js expr" },
    { kind: "add", text: "# dsh-multiver:storages-split:end" },
  ],
  changed: true,
  has_marker: false,
  can_rollback: false,
  backup_path: null,
  warnings: [],
  unsupported_versions: [],
};

const HEALTH_REPORT = {
  home: "D:/dsh",
  current_version: "0.3.0-rc.1",
  summary: { scanned: 0, stale: 0, dangling: 0, duplicate: 0 },
  issues: [],
  items: [
    {
      id: "web_node_modules_dangling",
      category: "node_modules",
      severity: "error",
      title: "profiles/web/node_modules 链接悬空",
      reason: "链接指向 D:/dsh/old/node_modules，目标不存在",
      risk: "内嵌窗口读不到 desktop 的插件包",
      suggestion: "重建为指向 profiles/desktop/node_modules 的链接",
      action: "rebuild_node_modules",
      action_label: "重建链接",
      secondary: true,
      target: null,
    },
    {
      id: "sensevoice_model",
      category: "disk_io",
      severity: "info",
      title: "SenseVoice 模型启动时会完整校验（228.2 MB）",
      reason: "web profile 已启用 voice-input",
      risk: "每次启动完整读取并做 SHA-256 校验",
      suggestion: "可移入 backup（可恢复）",
      action: "move_sensevoice_model",
      action_label: "移入 backup（可恢复）",
      secondary: true,
      target: null,
    },
  ],
};

test("H1 storages 分流向导：预览 diff → 确认写入 → 刷新为可回滚", async ({ page }) => {
  await mockTauri(page, {
    state: {
      version: "0.4.2", root_dir: "E:/data", default_version: null,
      isolated_versions: [], broken_versions: [], use_official_dsh_home: true,
      official_home_dir: "C:/Users/u/.dsh", runtime_prompt_dismissed: true,
      maintenance: { auto: false, last_cleanup_at: null, last_prune_at: null },
    },
    extra: {
      storages_split_preview:
        "(args) => Promise.resolve(" + JSON.stringify(SPLIT_PREVIEW) + ")",
      storages_split_apply:
        "(args) => { window.__applyCalls=(window.__applyCalls||0)+1; return Promise.resolve('已写入 storages 分流补丁；原文件已备份到 E:/data/backup/cordis-patch-x.yml'); }",
      "plugin:dialog|message": "Yes",
    },
  });
  await page.goto("/");
  await page.getByRole("button", { name: "storages 分流向导" }).click();
  const box = page.locator(".storages-split-box");
  await expect(box).toContainText("storages 分流落地向导");
  await expect(box).toContainText("C:/Users/u/.dsh/cordis.patch.yml");
  await expect(box.locator(".storages-split-diff")).toContainText("storage-json");
  await expect(box.locator(".storages-split-diff .diff-add").first()).toContainText("storages-split:begin");
  await box.getByRole("button", { name: "写入分流补丁" }).click();
  await expect.poll(() => page.evaluate(() => window.__applyCalls || 0)).toBeGreaterThan(0);
});

// v0.4.3：手工分流补丁纳管 + 旧 storages 备份入口
test("H1 手工补丁可纳管：显示替换 diff；旧 storages 非空可备份", async ({ page }) => {
  const preview = {
    ...SPLIT_PREVIEW,
    before: "# manual\n- id: storage-json\n  config:\n    root: !!js expr\n# tail",
    after: "# manual\n# dsh-multiver:storages-split:begin\n- id: storage-json\n  config:\n    root: !!js expr\n# dsh-multiver:storages-split:end\n# tail",
    diff: [
      { kind: "remove", text: "- id: storage-json" },
      { kind: "add", text: "# dsh-multiver:storages-split:begin" },
    ],
    manual_split: true,
    legacy_storages_nonempty: true,
    legacy_storages_path: "C:/Users/u/.dsh/storages",
    warnings: ["检测到已有的手工分流补丁（未带 dsh-multiver 标记段）：确认写入会先备份原文件，再将其纳管为带标记段", "检测到旧共享 storages 目录非空（C:/Users/u/.dsh/storages）"],
  };
  await mockTauri(page, {
    state: {
      version: "0.4.3", root_dir: "E:/data", default_version: null,
      isolated_versions: [], broken_versions: [], use_official_dsh_home: true,
      official_home_dir: "C:/Users/u/.dsh", runtime_prompt_dismissed: true,
      maintenance: { auto: false, last_cleanup_at: null, last_prune_at: null },
    },
    extra: {
      storages_split_preview: "(args) => Promise.resolve(" + JSON.stringify(preview) + ")",
      storages_backup_legacy: "(args) => { window.__backupLegacyCalls=(window.__backupLegacyCalls||0)+1; return Promise.resolve('旧 storages 已备份到 E:/data/backup/legacy-storages-x'); }",
      "plugin:dialog|message": "Yes",
    },
  });
  await page.goto("/");
  await page.getByRole("button", { name: "storages 分流向导" }).click();
  const box = page.locator(".storages-split-box");
  await expect(box).toContainText("手工分流补丁");
  await expect(box.locator(".storages-split-diff .diff-remove")).toContainText("storage-json");
  const backupBtn = box.getByRole("button", { name: "备份旧 storages" });
  await expect(backupBtn).toBeVisible();
  await backupBtn.click();
  await expect.poll(() => page.evaluate(() => window.__backupLegacyCalls || 0)).toBe(1);
});
test("H1 回滚：显示原备份路径并可回滚上次写入", async ({ page }) => {
  const preview = { ...SPLIT_PREVIEW, changed: false, has_marker: true, can_rollback: true, backup_path: "E:/data/backup/cordis-patch-20261215.yml" };
  await mockTauri(page, {
    state: {
      version: "0.4.2", root_dir: "E:/data", default_version: null,
      isolated_versions: [], broken_versions: [], use_official_dsh_home: true,
      official_home_dir: "C:/Users/u/.dsh", runtime_prompt_dismissed: true,
      maintenance: { auto: false, last_cleanup_at: null, last_prune_at: null },
    },
    extra: {
      storages_split_preview: preview,
      storages_split_rollback:
        "(args) => { window.__rollbackCalls=(window.__rollbackCalls||0)+1; return Promise.resolve('已还原 C:/Users/u/.dsh/cordis.patch.yml'); }",
      "plugin:dialog|message": "Yes",
    },
  });
  await page.goto("/");
  await page.getByRole("button", { name: "storages 分流向导" }).click();
  const box = page.locator(".storages-split-box");
  await expect(box).toContainText("已是目标状态");
  await expect(box).toContainText("E:/data/backup/cordis-patch-20261215.yml");
  await box.getByRole("button", { name: "回滚上次写入" }).click();
  await expect.poll(() => page.evaluate(() => window.__rollbackCalls || 0)).toBeGreaterThan(0);
});

test("H2 健康检查可操作清单：原因/风险/建议/动作与二次确认", async ({ page }) => {
  await mockTauri(page, {
    installed: [makeVersion("0.3.0-rc.1", { isolated: true })],
    extra: {
      ds_list_plugins: { dsh_home: "D:/dsh", home_kind: "official", profiles: [PROFILE] },
      ds_shared_home_health: HEALTH_REPORT,
      ds_health_rebuild_web_node_modules:
        "(args) => { window.__rebuildCalls=(window.__rebuildCalls||0)+1; return Promise.resolve('已重建 profiles/web/node_modules'); }",
      "plugin:dialog|message": "Yes",
    },
  });
  await page.goto("/");
  await page.getByRole("button", { name: "插件", exact: true }).click();
  await page.getByRole("button", { name: /共享 home 体检/ }).click();
  const modal = page.locator(".dp-health-modal");
  await expect(modal).toContainText("profiles/web/node_modules 链接悬空");
  await expect(modal).toContainText("原因");
  await expect(modal).toContainText("风险");
  await expect(modal).toContainText("建议");
  await expect(modal).toContainText("SenseVoice 模型启动时会完整校验");
  await expect(modal).toContainText("移入 backup（可恢复）");
  await modal.getByRole("button", { name: "重建链接" }).click();
  await expect.poll(() => page.evaluate(() => window.__rebuildCalls || 0)).toBeGreaterThan(0);
});

test("H3 未分流提示条：去开启分流打开向导，不再提示后消失", async ({ page }) => {
  await mockTauri(page, {
    state: {
      version: "0.4.2", root_dir: "E:/data", default_version: null,
      isolated_versions: [], broken_versions: [], use_official_dsh_home: true,
      official_home_dir: "C:/Users/u/.dsh", runtime_prompt_dismissed: true,
      maintenance: { auto: false, last_cleanup_at: null, last_prune_at: null },
    },
    extra: {
      official_home_guard: {
        show: true,
        patch_path: "C:/Users/u/.dsh/cordis.patch.yml",
        started_versions: ["0.2.1-rc.2", "0.2.2-rc.5"],
        reason: "多个版本共用官方 home",
      },
      dismiss_official_home_guard:
        "(args) => { window.__guardDismissCalls=(window.__guardDismissCalls||0)+1; return Promise.resolve('已关闭未分流提示'); }",
      storages_split_preview:
        "(args) => { window.__guardPreviewCalls=(window.__guardPreviewCalls||0)+1; return Promise.resolve(" + JSON.stringify(SPLIT_PREVIEW) + "); }",
    },
  });
  await page.goto("/");
  const banner = page.locator(".official-guard-banner");
  await expect(banner).toBeVisible();
  await expect(banner).toContainText("已有 2 个版本启动过");
  await banner.getByRole("button", { name: "去开启分流" }).click();
  await expect.poll(() => page.evaluate(() => window.__guardPreviewCalls || 0)).toBeGreaterThan(0);
  await expect(page.locator(".storages-split-box")).toContainText("storages 分流落地向导");
  await banner.getByRole("button", { name: "不再提示" }).click();
  await expect.poll(() => page.evaluate(() => window.__guardDismissCalls || 0)).toBeGreaterThan(0);
  await expect(banner).toHaveCount(0);
});

test("I4 安装阶段已用时 / 慢源提示 / 写入提醒 / 完成页可选预热", async ({ page }) => {
  await mockTauri(page, {
    extra: {
      install_version:
        "(args) => new Promise((resolve) => { window.__resolveInstall = resolve; })",
      run_version:
        "(args) => { window.__recordRunCalls=(window.__recordRunCalls||0)+1; window.__lastRun=args; return Promise.resolve('已在窗口打开 DSH 9.9.9'); }",
      latest_install_log: "D:/dsh-data/logs/install-9.9.9-demo.log",
      open_dir: () => null,
    },
  });
  await page.goto("/");
  await page.clock.install();
  await page.locator(".install-row input").fill("9.9.9");
  await page.locator(".install-row button").click();
  await page.evaluate(() => window.__mockEmit("install-progress", { step: 4, total: 8, stage: "解析依赖", detail: "已解析 1 个包", fraction: 0.1 }));
  await expect(page.locator(".install-elapsed")).toContainText("已用时");
  await page.clock.runFor(61000);
  const progress = page.locator(".install-progress");
  await expect(progress).toContainText("当前 npm 源较慢");
  await expect(progress).toContainText("本次安装不会被中断");
  await page.evaluate(() => window.__mockEmit("install-progress", { step: 6, total: 8, stage: "写入文件", detail: "已写入 1 个包", fraction: 0.2 }));
  await expect(progress).toContainText("正在写入数万文件");
  await expect(progress).toContainText("杀毒软件排除项");
  await page.clock.runFor(31000);
  await expect(progress).toContainText("可关闭同步盘");
  await page.evaluate(() => window.__resolveInstall("已安装 9.9.9"));
  const done = page.locator(".install-done");
  await expect(done).toContainText("安装完成：9.9.9");
  await expect(done).toContainText("首次启动需加载大量模块");
  await expect(done.locator(".install-log-row")).toContainText("install-9.9.9-demo.log");
  expect(await page.evaluate(() => window.__recordRunCalls || 0)).toBe(0);
  // v0.4.3：预热按钮先进入 10s 写入平稳冷却，到期后才可点击
  await expect(done.getByRole("button", { name: /等待写入平稳/ })).toBeDisabled();
  await page.clock.runFor(11000);
  await expect(done.getByRole("button", { name: "预热启动一次" })).toBeEnabled();
  await done.getByRole("button", { name: "预热启动一次" }).click();
  await expect.poll(() => page.evaluate(() => window.__recordRunCalls || 0)).toBe(1);
  await expect(done).toContainText("已触发预热启动");
});

test("H6 实例面板按需扫描：显示各 home 会话数、最近时间与占用归因", async ({ page }) => {
  const instances = [
    makeInstance("i1", "默认隔离", { mounted_versions: ["0.2.2-rc.5"] }),
    makeInstance("i2", "工作", { mounted_versions: ["0.2.1-rc.2"] }),
  ];
  const OBS = {
    homes: [
      { kind: "shared", id: "shared", name: "共享 home", path: "E:/data/home", present: true, sessions: 0, latest_session_at: null, size_bytes: 0 },
      { kind: "instance", id: "i1", name: "默认隔离", path: "E:/data/homes/i1", present: true, sessions: 12, latest_session_at: 1765238400, size_bytes: 230686720 },
      { kind: "instance", id: "i2", name: "工作", path: "E:/data/homes/i2", present: true, sessions: 3, latest_session_at: 1765152000, size_bytes: 10485760 },
    ],
    usage: {
      versions_bytes: 104857600, homes_bytes: 241172480, store_bytes: 52428800,
      webview_bytes: 20971520, shared_home_bytes: 0, trash_bytes: 0,
      official_home_bytes: 2097152, backup_bytes: 1048576, modpacks_bytes: 524288, total_bytes: 419430400,
    },
    scanned_at: 1765238500,
    cached: false,
  };
  await mockTauri(page, { instances, extra: { scan_home_observability: OBS } });
  await page.goto("/");
  await page.locator(".instance-panel-btn").click();
  const modal = page.locator(".ip-modal");
  await expect(modal).toBeVisible();
  await modal.getByRole("button", { name: "扫描会话与占用" }).click();
  const obs = modal.locator(".ip-obs");
  await expect(obs).toContainText("会话 12");
  await expect(obs).toContainText("最近 2025-12-09");
  await expect(obs).toContainText("220.0 MB");
  await expect(obs).toContainText("versions 100.0 MB");
  await expect(obs).toContainText("homes 230.0 MB");
  await expect(obs).toContainText("官方 home 2.0 MB");
  await expect(obs).toContainText("backup 1.0 MB");
  await expect(obs).toContainText("逻辑大小");
});
