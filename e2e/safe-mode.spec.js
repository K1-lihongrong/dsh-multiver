import { test, expect } from "@playwright/test";
import { mockTauri } from "./helpers.js";

// v0.4.1 S-2：安全模式静态页（不加载 Vue，独立 data_directory，不启动 DSH）。
// 这里验证首屏数据、二次确认、导出与双语渲染。

test.use({ locale: "zh-CN" });

const DIAG = {
  generated_at: 1765000000,
  mode: "手动进入（--safe-mode）",
  exe: "D:/tools/dsh-multiver/dsh-multiver.exe",
  manager_dir: "D:/tools/dsh-multiver",
  root: "D:/dsh-data",
  logs_dir: "D:/dsh-data/logs",
  config_present: true,
  broken_configs: [],
  startup_failures: 0,
  clean_exit: false,
  versions: ["0.4.0", "0.2.1-rc.5"],
  instance_count: 2,
  env: {
    os: "windows",
    arch: "x86_64",
    windows: "Windows 11 24H2 (build 26100)",
    webview2: true,
    disk_free_mb: 51200,
  },
  recent_errors: "GET http://127.0.0.1:1/?token=***&x=1",
};

async function openPage(page, info) {
  await mockTauri(page, {
    extra: {
      safe_mode_info: info,
      safe_mode_export: "D:/dsh-data/backup/diagnostics-20261209-120000.zip",
      safe_mode_repair: "已记录",
      safe_mode_continue: "已继续正常启动",
      exit_app: null,
    },
  });
  await page.goto("/safe-mode.html");
}

test("展示原因、环境、最近错误与脱敏日志", async ({ page }) => {
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await openPage(page, { manual: true, config_broken: false, reason: "手动进入（--safe-mode）", diag: DIAG });

  await expect(page.locator("h1")).toContainText("安全模式");
  await expect(page.locator("#reason")).toHaveText("手动进入（--safe-mode）");
  const grid = page.locator("#env-grid");
  await expect(grid).toContainText("dsh-multiver.exe");
  await expect(grid).toContainText("D:/dsh-data");
  await expect(grid).toContainText("0.4.0, 0.2.1-rc.5");
  await expect(grid).toContainText("Windows 11 24H2");
  await expect(grid).toContainText("50.0 GB");
  await expect(page.locator("#recent")).toContainText("token=***");
  await expect(page.locator("#config-broken")).toBeHidden();
  expect(errors).toEqual([]);
});

test("配置损坏时显示回退说明", async ({ page }) => {
  await openPage(page, { manual: false, config_broken: true, reason: "配置文件损坏，已备份并回退默认配置", diag: DIAG });
  await expect(page.locator("#reason")).toContainText("配置文件损坏");
  await expect(page.locator("#config-broken")).toBeVisible();
  await expect(page.locator("#config-broken")).toContainText("已把原文件重命名保留");
});

test("导出诊断包并展示路径", async ({ page }) => {
  await openPage(page, { manual: true, config_broken: false, reason: "手动进入（--safe-mode）", diag: DIAG });
  await page.getByRole("button", { name: "导出诊断包" }).click();
  await expect(page.locator("#result")).toContainText("diagnostics-20261209-120000.zip");
});

test("重置配置必须先二次确认，取消不执行", async ({ page }) => {
  await openPage(page, { manual: true, config_broken: false, reason: "手动进入（--safe-mode）", diag: DIAG });
  await page.getByRole("button", { name: "重置配置" }).click();
  await expect(page.locator("#overlay")).toBeVisible();
  await expect(page.locator("#confirm-text")).toContainText("backup/");
  await page.getByRole("button", { name: "取消" }).click();
  await expect(page.locator("#overlay")).toBeHidden();
  await expect(page.locator("#result")).toBeHidden();
});

test("初始化工作环境确认后写入修复意图", async ({ page }) => {
  const calls = [];
  await page.exposeFunction("__recordRepair", (action) => calls.push(action));
  await mockTauri(page, {
    extra: {
      safe_mode_info: { manual: true, config_broken: false, reason: "手动进入（--safe-mode）", diag: DIAG },
      safe_mode_repair: "(action) => { window.__recordRepair(action); return Promise.resolve('已记录'); }",
      exit_app: null,
    },
  });
  await page.goto("/safe-mode.html");
  await page.getByRole("button", { name: "初始化工作环境" }).click();
  await expect(page.locator("#confirm-text")).toContainText("trash/safe-reset");
  await page.getByRole("button", { name: "确认执行" }).click();
  await expect.poll(() => calls.length).toBe(1);
  expect(calls[0]).toEqual({ action: "init_workspace" });
});

test.describe("英文界面", () => {
  test.use({ locale: "en-US" });
  test("按系统语言渲染英文", async ({ page }) => {
    await openPage(page, { manual: false, config_broken: false, reason: "consecutive failures", diag: { ...DIAG, recent_errors: "" } });
    await expect(page.locator("h1")).toContainText("Safe Mode");
    await expect(page.getByRole("button", { name: "Continue normal startup" })).toBeVisible();
    await expect(page.locator("#recent")).toHaveText("(no error records)");
  });
});
