import { test, expect } from "@playwright/test";
import { mockTauri } from "./helpers.js";

// v0.4.1：插件导入（官方 desktop/web → 当前 home 的 web profile）
// 验证预览内容、桌面专属提示、选项刷新与确认后调用 apply。

const PREVIEW = {
  source_home: "C:/Users/u/.dsh",
  target_home: "E:/data/home",
  target_profile: "web",
  source_profiles: ["desktop", "web"],
  add: [
    { name: "dsh-a", spec: "^1.0.0", kind: "both", desktop_only: false, local_link: false },
    { name: "dsh-local", spec: "link:E:/local/b", kind: "both", desktop_only: false, local_link: true },
  ],
  already_present: ["dsh-c"],
  skipped_desktop_only: ["@deepseek-ai/dsh-experimental-x"],
  local_links: ["dsh-local"],
  node_modules_action: "junction",
  node_modules_from: "C:/Users/u/.dsh/profiles/desktop/node_modules",
  warnings: [],
};

test.use({ locale: "zh-CN" });

test("插件导入预览、选项刷新与确认执行", async ({ page }) => {
  const previewCalls = [];
  const applyCalls = [];
  await page.exposeFunction("__recordPreview", (args) => previewCalls.push(args));
  await page.exposeFunction("__recordApply", (args) => applyCalls.push(args));

  await mockTauri(page, {
    state: {
      version: "0.4.1",
      root_dir: "E:/data",
      default_version: null,
      isolated_versions: [],
      broken_versions: [],
      use_official_dsh_home: true,
      official_home_dir: "C:/Users/u/.dsh",
      runtime_prompt_dismissed: true,
      maintenance: { auto: false, last_cleanup: null, last_prune: null },
    },
    extra: {
      plugin_import_preview:
        "(args) => { window.__recordPreview(args); return Promise.resolve(" + JSON.stringify(PREVIEW) + "); }",
      plugin_import_apply:
        "(args) => { window.__recordApply(args); return Promise.resolve({ applied: ['dsh-a','dsh-local'], backup: 'E:/data/home/backup/plugin-import-x/web-package.json', node_modules: 'linked', warnings: [] }); }",
      plugin_import_rollback:
        "(args) => { window.__recordApply(args); return Promise.resolve('已回滚上一次插件导入'); }",
      "plugin:dialog|message": "Yes",
    },
  });
  await page.goto("/");

  await expect(page.locator("text=复用官方 DSH_HOME 后，内嵌窗口读取")).toBeVisible();
  await page.getByRole("button", { name: "导入插件到 web profile" }).click();

  const preview = page.locator(".panel").filter({ hasText: "导入预览" });
  await expect(preview).toContainText("E:/data/home");
  await expect(preview).toContainText("dsh-a");
  await expect(preview).toContainText("dsh-local");
  await expect(preview).toContainText("(link)");
  await expect(preview).toContainText("桌面专属包");
  await expect(preview).toContainText("node_modules");
  await expect(preview).toContainText("C:/Users/u/.dsh/profiles/desktop/node_modules");
  expect(previewCalls.length).toBe(1);

  await page.getByLabel("包含桌面专属 experimental 包（web 下可能不可用）").check();
  await expect.poll(() => previewCalls.length).toBe(2);

  await page.getByRole("button", { name: "确认导入" }).click();
  await expect.poll(() => applyCalls.length).toBe(1);
  expect(applyCalls[0]).toEqual({ includeDesktopOnly: true, includeBridge: true });
  await expect(page.locator(".panel").filter({ hasText: "导入预览" })).toHaveCount(0);
});
