import { test, expect } from "@playwright/test";
import { mockTauri } from "./helpers.js";

// v0.4.1 F-4（GAP-023）：窄窗口下标题栏三键曾被根目录行挤到第二行。
// 464×760 / 480×760 / 360×640 对应实机投诉的尺寸。

const LONG_ROOT =
  "D:/dsh-data/very/long/path/with/many/segments/to/stress/the/topbar/layout";

async function openApp(page) {
  await mockTauri(page, {
    state: {
      version: "0.4.1",
      root_dir: LONG_ROOT,
      default_version: null,
      isolated_versions: [],
      broken_versions: [],
      use_official_dsh_home: false,
      runtime_prompt_dismissed: true,
      maintenance: { auto: true, last_cleanup: null, last_prune: null },
    },
  });
  await page.goto("/");
  await expect(page.locator(".topbar")).toBeVisible();
}

async function topbarMetrics(page) {
  return page.evaluate(() => {
    const bar = document.querySelector(".topbar");
    const controls = document.querySelector(".window-controls");
    const brand = document.querySelector(".brand");
    const rootLine = document.querySelector(".root-line");
    const box = (el) => {
      const r = el.getBoundingClientRect();
      return { x: r.x, y: r.y, w: r.width, h: r.height, right: r.right, bottom: r.bottom };
    };
    return {
      bar: box(bar),
      controls: box(controls),
      brand: box(brand),
      barScrollWidth: bar.scrollWidth,
      barClientWidth: bar.clientWidth,
      rootVisible:
        !!rootLine && getComputedStyle(rootLine).display !== "none",
    };
  });
}

function expectSingleLine(m) {
  // 三键完整落在标题栏内（没有被挤到第二行）
  expect(m.controls.y).toBeGreaterThanOrEqual(m.bar.y - 0.5);
  expect(m.controls.bottom).toBeLessThanOrEqual(m.bar.bottom + 0.5);
  // 贴右上角（右侧只留 22px 内边距）
  const gap = m.bar.right - m.controls.right;
  expect(gap).toBeGreaterThanOrEqual(0);
  expect(gap).toBeLessThan(30);
  // 未换行时标题栏高度稳定（约 50px）；换行会超过 70px
  expect(m.bar.h).toBeLessThan(70);
  // 品牌不与三键重叠
  expect(m.brand.right).toBeLessThanOrEqual(m.controls.x + 0.5);
  // 顶栏自身不横向溢出
  expect(m.barScrollWidth).toBeLessThanOrEqual(m.barClientWidth + 1);
}

test("窄窗标题栏三键固定在右上角同一行", async ({ page }) => {
  await openApp(page);
  for (const [width, height] of [
    [1440, 900],
    [1280, 800],
    [760, 800],
    [480, 760],
    [464, 760],
    [360, 640],
  ]) {
    await page.setViewportSize({ width, height });
    await page.waitForTimeout(80);
    const m = await topbarMetrics(page);
    expectSingleLine(m);
    // 窄于 720px 时根目录行让位；宽屏保持可见
    expect(m.rootVisible).toBe(width >= 720);
  }
});

test("窄窗三键可点击且不产生页面错误", async ({ page }) => {
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await openApp(page);
  await page.setViewportSize({ width: 360, height: 640 });
  await page.waitForTimeout(80);

  const buttons = page.locator(".window-controls .wc-btn");
  await expect(buttons).toHaveCount(3);
  for (let i = 0; i < 3; i++) {
    const box = await buttons.nth(i).boundingBox();
    expect(box).not.toBeNull();
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(360);
    await buttons.nth(i).click();
  }
  await page.waitForTimeout(100);
  expect(errors).toEqual([]);
});
