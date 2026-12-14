# E2E 测试（Playwright）

> v0.2.14 引入。测**纯前端**（渲染、交互、状态），**不测 Rust 后端**。

## 为什么

前端改动（尤其 UI）过去靠人手点验证，慢且易漏。E2E 自动跑，把"白屏/元素缺失/文案错/交互失效"类问题在提交前挡掉。

## 用法

```bash
# 首次（或依赖更新后）：装浏览器（约 118MB，若已有缓存会跳过）
npx playwright install chromium-headless-shell

# 跑测试（会自动 build + 起 preview）
pnpm test:e2e

# 可视化调试
pnpm test:e2e:ui
```

## 限制（重要）

- **mock Tauri**：测试环境是纯 web（vite preview），无 Rust 后端。所有 `invoke` 由 `e2e/helpers.js` 的 `mockTauri` 模拟。
- **不测**：Rust 命令真实行为、真实 dsh 启动、动画流畅度、视觉美感。这些仍需人验收。
- **函数不能传**：`page.addInitScript` 参数走结构化克隆，**函数会丢**。自定义 mock 用**字符串函数体**：
  ```js
  extra: { run_version: "(args) => new Promise(r => setTimeout(() => r('ok'), 800))" }
  ```

## 文件

| 文件 | 内容 |
| :--- | :--- |
| `helpers.js` | `mockTauri`（Tauri mock）+ `makeVersion`（构造版本项） |
| `smoke.spec.js` | 渲染不白屏、列表渲染 |
| `launch.spec.js` | 启动态（快捷方式/运行按钮）、静态骨架 |
| `acceptance.spec.js` | 验收场景兜底：浏览器打开失败、更新检查失败、换源重试 |
| `dialog.spec.js` | 共享 home 确认对话框（继续/我知道了/取消） |
| `i18n.spec.js` | 5 语言文案（E2E 切换 en-US / ja-JP / ko-KR；zh-TW 待补）、启动态文案 |
| `instances.spec.js` | 实例浮层、主按钮目标、运行中/聚焦 |
| `dsplugins.spec.js` | 插件面板：profile 默认 `web`、安装失败分类、体检报告、豁免等 |
| `d22-plugin-toggle.spec.js` | 插件按钮展开/收起视觉区分 |
| `d36-catalog-i18n.spec.js` | 推荐页分类标签多语言与回退 |
| `panel-shot.spec.js` | 插件面板截图 |
| `plugin-import.spec.js` | 插件导入预览、选项刷新、确认执行 |
| `safe-mode.spec.js` | 安全模式静态页：原因/环境/脱敏日志、修复确认、重装指引与下载链接 |
| `topbar-narrow.spec.js` | 窄窗标题栏三键固定在右上角同一行 |

> `e2e/record/` 下是手册动图录制脚本（不计入 `pnpm test:e2e`），与上表无关。
