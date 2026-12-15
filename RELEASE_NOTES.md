# DSH 版本管理器 v0.4.3

> Linux AppImage 恢复发布 + 可靠性收尾（2026-12-16）

## 亮点

- **Linux AppImage 回归**：下载 `dsh-multiver_0.4.3_amd64.AppImage`，`chmod +x` 即可运行；内置 Node 22 + pnpm，首次安装/启动 dsh 时按需解压到 XDG 数据根，不依赖系统 pnpm。
- **离线/只读挂载可启动**：配置、日志、状态、versions 与 tools 统一落在 `$XDG_DATA_HOME/dsh-multiver`（默认 `~/.local/share/dsh-multiver`），不再尝试写 AppImage 只读挂载点；离线时启动更新检查失败不显示错误横幅。
- **Windows 便携 exe 保持轻量**：`dsh-multiver.exe` 仍为单文件 ≤ 12 MB（不内置 Node/pnpm，按需下载）；Linux AppImage 才内置运行时。
- **H1 分流补丁纳管**：已有手工 `storage-json` 分流补丁可在向导中预览→备份→纳管为带标记段；旧 `~/.dsh/storages` 非空时提示并支持一键备份。
- **H3 终端启动统计**：终端转发脚本记录启动过的版本，纯终端用户也能触发未分流提示。
- **可靠性收尾**：pnpm `--ignore-workspace`、H6 逻辑大小与 backup/official home 归因、semver 通配/连字符范围、安装日志复制/打开与全局 32 份上限、预热按钮 10s 冷却。

## 验证记录

- `cargo test --lib`：**343 passed / 1 ignored**；`contracts` 4 passed / 1 ignored；`staged_failures` 4 passed；Windows clippy / fmt 干净，WSL Debian clippy `--all-targets -D warnings` 干净。
- E2E：**92 passed**（基线 91，新增 v0.4.3 H1 手工补丁纳管/旧 storages 备份用例）；`check-i18n` 五语 **552 keys** 一致；`check-commands` **93** 个命令一致；`pnpm build` 通过。
- Windows 便携 exe：**11,757,056 B（11.21 MiB，≤ 12 MB）**，SHA256 `B47A046EBB225EAD0DB7E836187B90518F21F92F10CF66B7E2F7C07A9CD37B93`；已复制到实机测试根 `E:\.LLM-AGENTS\deepseek-harness\dsh-multiver.exe`；CLI `version` 输出 `dsh-multiver 0.4.3`；原生 UIA 冒烟通过（主窗口、版本、进程清理、配置还原）。
- Linux AppImage：`dsh-multiver_0.4.3_amd64.AppImage` **192,977,400 B（184.04 MiB；内置 Node 22 + pnpm 与 WebKit/GTK 运行库）**，SHA256 `0C5A825BF5EFBE75149B36060782AC795C0C375B0B8BFA33A01F8F1066412F0E`；已复制到 `E:\.LLM-AGENTS\deepseek-harness\dsh-multiver_0.4.3_amd64.AppImage`。
- 本地 WSL 离线验收（`scripts/acceptance-appimage.sh`）：**PASS** —— `version` 输出 `dsh-multiver 0.4.3`；`setup-runtime` 解压内置运行时并验证 `node v22.19.0` / `pnpm 12.11.2`；临时 `XDG_DATA_HOME` 下 `tools/node`、`tools/pnpm`、`state/` 均正确创建；Xvfb + C locale 下主窗口正常出现，截图确认英文界面、浅色主题、Environment Check Pass 且无错误提示文字（WSL 走 `APPIMAGE_EXTRACT_AND_RUN=1` 从 /mnt/e 解包较慢，约 30s 才出窗口；真实 Ubuntu FUSE 挂载与 ext4 下会快得多，目录 CI 门禁仍待实测）。
- 待用户实机验收：Windows 新 exe 的 H1 手工补丁纳管/旧 storages 备份、H3 终端 `dsh` 启动、I4 安装日志/预热冷却、H6 新归因；Linux 真桌面 AppImage 运行；发布后 AppImage 目录 PR #10545 的 `/retest`（需 stable Release 与维护者合并，未自动执行）。

## 验收与发布说明

- 本地打包 + 用户实机验收通过后再合并 main、推 tag 与创建 GitHub Release；v0.4.3 尚未合并/打 tag/发布。
- AppImage 官方目录 PR #10545：新 stable Release 发布后评论 `/retest`，目标 `screenshot-ok` 且无 `error-*` 标签；维护者合并后才会出现在目录中。
