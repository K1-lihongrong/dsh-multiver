# v0.4.1

2026-12-09 发布。本次为「启动防呆 + 安全模式」补丁版：放错目录会给出可读提示，主界面起不来时仍有独立救援入口；同时修复 GAP-025 的启动与磁盘开销问题。

## 新增

- **启动位置防呆（GAP-021）**：在初始化 Tauri / WebView2 之前探测 exe 目录可写性（创建 → 写入 → 重命名 → 删除临时文件），并识别 DSH workspace 的低完整性标签（Mandatory Label Low + NW，实测这是该目录下 WebView2 `0x800700AA` 的真正成因）。不可写（DSH workspace 的沙箱 ACL、`C:\Program Files`、只读目录）时用系统原生对话框说明程序路径、失败原因、正确放置位置与日志位置，然后干净退出；不再黑屏或只看到 `0x800700AA` / `0x8000FFFF`。正常目录零行为变化：不弹窗、不留文件、不增加启动延迟。
- **安全模式（GAP-024，救援模式）**：主界面（Vue + WebView2）起不来时的最后入口，独立于主界面。
  - 进入：`--safe-mode` 手动进入；连续 3 次非正常退出后第 4 次自动进入；主界面 30 秒未完成 `app_ready` 握手时自动打开（不关闭主窗口）；`config.json` 损坏回退默认时进入。
  - 窗口：独立窗口、原生标题栏、760×620、可缩放；加载随 exe 打包的静态页（不加载 Vue、不启动 dsh、不发网络请求）；独立 WebView2 数据目录 `<数据根>/state/safe-mode-webview`（创建失败退回 `%TEMP%`）；界面 5 语，跟随系统语言。
  - 内容：进入原因、环境信息（程序路径 / 数据根 / 日志目录 / 已安装版本 / 实例数 / 系统 / 磁盘剩余 / WebView2 状态 / 连续失败次数）、最近错误（`logs/app.log` 尾部，token / sk- / Cookie 已脱敏）、修复动作、重装指引。
  - 修复动作（全部二次确认，写入 `<数据根>/state/safe-repair.json`，在下次启动最前面执行；破坏性动作不直接删除，清理目录移入 `<数据根>/trash/safe-reset-<时间戳>/`，重置配置备份到 `backup/`）：导出脱敏诊断包（`<程序目录>/backup/diagnostics-<时间戳>.zip`）、重置配置（备份到 `backup/` 后写回默认；`versions/`、`homes/` 保留）、重置 WebView2 数据（主窗口与内嵌窗口，含主题 / 语言偏好）、初始化工作环境（`versions/` `home/` `homes/` `store/` `cache/` `state/` `webview/` `logs/` 与 `config.json` 移入 trash 并重建；`assets/`、未知文件、exe 保留）、卸载重装指引（含下载页链接与部署步骤：放到普通可写目录、替换 exe、修复/重装 WebView2 的入口）。
  - 退出：「继续正常启动」清空失败计数、重建 / 聚焦主窗口并关闭安全模式窗口；直接关闭安全模式窗口也可，没有主窗口时进程干净退出。
  - 安全约束：不自动删数据、不修改 ACL、不删除 exe；不碰官方 `~/.dsh`、`assets/` 与数据根下的未知文件。
- **插件导入（GAP-025 配套）**：路径设置新增说明——复用官方 DSH_HOME 时内嵌窗口读取 `~/.dsh/profiles/web`，桌面版插件在 `profiles/desktop`，不会自动出现；提供「导入插件到 web profile」：合并官方 desktop/web 的插件清单到当前 home 的 web profile（仅 dependencies 与 bundles；node_modules 用 junction 链接到 desktop，免重装；桌面专属 `@deepseek-ai/dsh-experimental-*` 默认跳过；写前备份、可撤销）。
- **窄窗标题栏（GAP-023）**：顶栏保持单行，三键用 `margin-left:auto` + `flex:0 0 auto` 固定在右上角，不再被根目录行挤到第二行；根目录行可收缩，窗口窄于 720px 时自动隐藏，品牌标题省略。三键顺序、图标与行为不变。
- **GAP-025 启动 / 磁盘开销修复**：
  - 旧布局 WebView2 回收：版本仍存在但只有 `EBWebView` 旧布局时，该目录也判为孤儿并回收（实测可回收约 794 MB）。
  - `store prune` 节流修正：「开始即写尝试时间戳」，失败也记录，避免每次启动重跑全量 prune；延迟从 30 秒改为启动后 180 秒执行，避开 dsh 启动与插件安装的 IO 高峰。
  - 插件面板默认选中 `web` profile（CLI 可管理），`desktop` 在列表与下拉中标注「桌面端专用，CLI 不可管理」。

## 行为变更

- 主窗口改为程序化创建（`tauri.conf.json` 的窗口 `create: false`），安全模式因此可以跳过主窗口直接打开兜底窗口。
- 新增 `--safe-mode` 命令行参数：GUI 专用，在 CLI 分流之前识别；管理器已运行时会在现有进程打开安全模式窗口，不新开第二个管理器。
- 启动失败计数写入 `<数据根>/state/startup.json`；正常退出或前端 `app_ready` 后清零。
- `store prune` 在启动后 180 秒执行（原 30 秒）；失败时写入的是尝试时间戳，不再导致下次启动立即重跑。

## 修复

- 主窗口创建失败的原生提示按错误码分流：`0x800700AA` 说明 WebView2 用户数据目录被残留进程（`msedgewebview2`）占用，给出结束进程、等待 5~10 秒重试的步骤与数据目录路径；`0x8000FFFF` 指向用 `--safe-mode` 进入安全模式并重置 WebView2 数据；其他错误才提示检查 WebView2 安装与运行目录。此前一律提示「检查 WebView2 是否安装」，会把「目录被占用」误诊为「没安装」。
- GUI 的 `set_root` 与 CLI 对齐：先创建目录并做可写探测，成功后保存配置；失败时提示目录不可写，不再先落盘再报错。
- `config.json` 损坏回退默认时，本次启动进入安全模式并说明「原文件已重命名保留、配置已回退」，而不是只写日志。

## 验证

- Rust 单测 295 passed / 1 ignored；`cargo fmt --check` 与 `cargo clippy -D warnings` 通过。
- E2E 85 passed（新增插件导入用例）。
- `pnpm build` 通过。
- Windows 实机冒烟（debug + release 打包产物）：主窗口正常启动；`--safe-mode` 打开独立安全模式窗口；独立 WebView2 数据目录已创建；release exe 10.85 MB（预算 ≤ 12 MB）。
- 修复意图实机验证：写入 `reset_webview` 意图后重启，`webview/` 与主窗口 WebView2 数据被移入 `trash/safe-reset-<时间戳>/`，意图文件被消费。
- 启动守卫实机验证：连续 3 次非正常退出后自动进入安全模式；`config.json` 损坏时自动进入安全模式，且原文件保留为 `config.json.broken-<时间戳>`。
- 白屏看门狗实机验证：用调试开关 `DSH_MULTIVER_BLOCK_APP_READY=1` 阻断前端握手、`DSH_MULTIVER_APP_READY_TIMEOUT_SECS=4` 缩短超时，4 秒后安全模式窗口打开且主窗口未被关闭，`logs/app.log` 记录「主界面 4 秒内未就绪（白屏看门狗）」。

## 运行位置

便携版请放在**普通可写目录**运行。不要放在 DSH workspace（其沙箱 ACL 会阻止 WebView2 初始化）、`C:\Program Files` 或只读目录，否则可能出现无法启动或配置保存失败。exe 所在目录必须可写。v0.4.1 起，目录不可写时启动会先用原生对话框说明原因与正确做法；主界面起不来时可用 `--safe-mode` 进入安全模式。

## Linux

v0.4.1 仍明确不打包、不发布 Linux 产物（AppImage/deb）。Linux 仅保留 CI 编译与单测；安全模式的自动进入与修复动作未在 Linux 真桌面验收，待未来恢复 Linux 发布时再补（GAP-020）。
