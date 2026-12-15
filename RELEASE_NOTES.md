# v0.4.2

2026-12-15 发布。本次为 v0.4.1 的收尾补丁 +「复用官方 DSH_HOME 的可靠性」+「dsh 版本安装链路修复」，不修改 `config.json` 结构、不升 `schema_version`、不改 CLI 非 `--json` 输出与隔离/共享语义。

## 新增

- **storages 分流向导（GAP-026 H1）**：路径设置在复用官方 `DSH_HOME` 时读取 `~/.dsh/cordis.patch.yml`，只维护 `# dsh-multiver:storages-split:begin/end` 标记段，先展示 diff；确认后备份到 `<数据根>/backup/cordis-patch-<时间戳>.yml`，临时文件原子替换，无变化时不写盘；支持回滚（先保存当前补丁，再逐字节还原；原先不存在则删除补丁）。已有手工分流补丁（无标记段）时不重复追加、不接管，未分流提示也不误报；0.1.x 等不支持 home 层补丁的版本会提示改用数据隔离。
- **未分流一次性提示（GAP-026 H3）**：复用官方 home、启动过 ≥2 个版本且补丁未含标记时，主界面顶部显示非阻塞提示条；「去开启分流」打开向导；仅点「不再提示」才写状态文件，仅展示不写文件、不阻塞启动。
- **可操作健康检查（GAP-027 H2）**：共享 home 体检升级为「原因 / 风险 / 建议 / 动作」清单：重建 web `node_modules` 链接、跳转增量插件导入、回收旧布局 `EBWebView` / 孤立 webview / 闲置共享 home / 回收站（二次确认后移入 trash 或清空）、本地包失效指引、不兼容 bundle 指引（包名/版本/要求范围，不自动卸载）、SenseVoice 大模型检测。
- **插件导入持续同步（GAP-028 H4 / P3）**：四类分类（新增 / 变更 / 已一致 / 桌面独有跳过）；重复导入幂等，无变化时不重写 `package.json`、不重建链接、不覆盖回滚状态；导入后校验 `node_modules` 可解析性，不可解析列为「需重装」；完成后提示「重启 dsh 或重新打开内嵌窗口后生效」，保留撤销。
- **会话与占用可观测（GAP-029 H6）**：实例管理面板与体检内按需扫描各 home 的会话数、最近会话时间（只读 `sessions/` 目录元数据，不读消息内容）与占用归因（versions / homes / store / webview / 共享 home / trash）；60 秒缓存，不常驻扫描。
- **安装链路修复（I1–I4）**：
  - **I1**：pnpm 显式传 `--config.node-linker=hoisted`（pnpm 11 不再从项目 `.npmrc` 读取该配置），新装版本使用扁平 `node_modules`，不再产生 `.pnpm` 虚拟库 junction 膨胀。
  - **I2**：安装日志落盘 `<数据根>/logs/install-<版本>-<时间戳>-<pid>.log`（pnpm 原始输出 + 阶段耗时 + 退出码），失败提示附日志路径；安装改在 `versions/.staging-*` 进行，成功后原子 rename，失败/中断不再留下被误判为已安装的半成品；启动维护清理超过 24 小时的 staging。
  - **I3**：安装写入阶段提示高磁盘 IO 与杀软排除建议（`versions/`、`store/`、`home/speech-to-text/`）；体检可识别 SenseVoice >100MB 模型并说明每次启动完整 SHA-256 校验，用户确认后可移入 `<数据根>/backup/sensevoice/...` 并可从原路径一键恢复，不自动删除或关闭插件。
  - **I4**：安装进度显示当前阶段已用时；解析/下载 60 秒无明显进展给出非阻塞换源提示与内置镜像选择（记住选择，下次安装/重试生效，不中断当前 pnpm）；写入阶段固定提醒高 IO/勿关闭程序，30 秒无进展追加关闭同步盘/杀软/其它安装器建议；完成页提示首次启动可能较慢，并提供可选「预热启动一次」（仅点击才启动，默认不自动拉起）。

## 修复与收口

- **D23**：运行期读取 `isolated_versions` 的位置全部改从 `version_instances` 推导，字段保留为只写降级镜像；字段删除与 schema 升版仍延后 v0.5.0。
- **D24**：删除无调用方的 `list_running_versions` 命令及 bindings / API 包装。
- **启动边界（P2）**：WebView2 缺失时普通启动与 `--safe-mode` 都只提示一次并干净退出，清除失败计数；安全模式窗口自身创建失败时重置计数，不再递归进入同样起不来的安全模式；补主窗口创建失败、app_ready 后被强杀、只读目录 / ACL 拒绝、便携模式 `root == exe 目录` 等测试。
- **工程（P5）**：`packageManager` 与 CI/release workflow 固定 pnpm 11.17.0；i18n E2E 补 zh-TW 用例；插件导入/回滚测试在 Windows 与 Linux CI job 均运行。

## 文档

- 五语使用手册新增「v0.4.2 新增：官方 home 可靠性、安装预期与磁盘 IO」；README 五语补能力亮点。
- `docs/问题日志查看指南.md` 补安装日志、resmon 磁盘进程排查（`node.exe` / `MsMpEng.exe` / `msedgewebview2.exe`）、SenseVoice 校验、不兼容插件清理、旧版本与 store prune 指引。
- `docs/交互设计约定.md` 新增 §2.16；`docs/开发缺口.md` GAP-026 ~ GAP-033 标为已修复；`docs/技术债.md` D23 / D24 收口。

## 明确不做

- 不自动改写 `~/.dsh/cordis.patch.yml`；不自动卸载/禁用不兼容插件；不自动删除或移动用户模型；不自动中断安装换源；不默认预热启动 dsh。
- 内嵌窗口网页翻译（P4 spike）：DSH Web 右侧栏是跨域 iframe，Tauri 当前未暴露 WebView2 全帧注入，翻译请求还需 Rust 代理绕 CORS；0.5 人日预算内未达到真实外链页面通过标准，结论为「不做」，不进入 v0.5 默认范围。

## 验证

- `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 干净。
- `cargo test --lib`：336 passed / 1 ignored（基线 296）；`staged_failures` 4 passed；`contracts` 4 passed / 1 ignored；E2E：91 passed（基线 85）；`check-i18n` 五语 541 keys 无泄漏；`check-commands` 91 个命令契约一致；`pnpm build` 通过。
- 本地打包 `pnpm tauri build --no-bundle` 成功：`dsh-multiver.exe` **11,724,288 B（11.18 MiB，≤ 12 MB 预算）**，SHA256 `B72AFCC5CF678F3228E5C5C5444B16110997D4AB27EC390D5FE9CBF87E3EABDA`；已复制到实机测试根 `E:\.LLM-AGENTS\deepseek-harness\dsh-multiver.exe` 供验收。
- 发布包 CLI 冒烟：`dsh-multiver.exe version` → `dsh-multiver 0.4.2`；`list` 正确列出测试根版本；GUI 启动 6 秒内主窗口标题 `DSH 版本管理器`、Responding=true，关闭主窗口后进程干净退出。
- I1 实机 pnpm 验证（pnpm 11.17.0，本地包 + 同一组参数）：`node_modules/.modules.yaml` 为 `nodeLinker: hoisted`；真实 dsh 版本新装与启动回归待用户验收。
- I2 失败样本验证：用发布二进制 CLI 安装不存在的 9.9.9（指向不可达 registry）→ 退出码 1，`versions/` 为空（无半成品、staging 已清理），`logs/install-9.9.9-*.log` 记录 staging 路径、pnpm 原始错误、各阶段耗时与退出码，错误提示末尾带日志路径。
- 待用户实机验收：两版本并行分流、SenseVoice 移走后启动不再读该文件、8 实例会话数与磁盘核对、复用官方 home 全流程手工冒烟（未自动改写用户 `~/.dsh`，未打 tag、未推送）。

## Linux

- Linux 仍只跑 CI 编译 / 单测，不构建产物、不发布。
