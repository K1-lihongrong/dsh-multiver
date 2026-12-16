<h1 align="center">
  <img src="docs/assets/readme/hero.png" alt="dsh-multiver" width="680">
</h1>

<p align="center"><strong>轻量、便携的 DeepSeek Harness 版本管理器</strong><br>
同一份数据挂多个版本，同一版本开多个实例。</p>

<p align="center"><strong>简体中文</strong> | <a href="README.en.md">English</a> | <a href="README.ja.md">日本語</a> | <a href="README.ko.md">한국어</a> | <a href="README.zh-TW.md">繁體中文</a></p>

<p align="center">
  <a href="https://github.com/K1-lihongrong/dsh-multiver/releases"><img alt="Release" src="https://img.shields.io/github/v/release/K1-lihongrong/dsh-multiver?style=flat-square&color=4F6EF7"></a>
  <img alt="Windows 10+" src="https://img.shields.io/badge/Windows-10%2B-4F6EF7?style=flat-square&logo=windows&logoColor=white">
  <a href="https://github.com/K1-lihongrong/dsh-multiver/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/K1-lihongrong/dsh-multiver/total?style=flat-square&color=30A46C"></a>
  <a href="https://github.com/K1-lihongrong/dsh-multiver/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/K1-lihongrong/dsh-multiver?style=flat-square&color=F5C542"></a>
  <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/license-MIT-8B5CF6?style=flat-square"></a>
</p>

<p align="center">
  <a href="#下载">下载</a> ·
  <a href="#使用">快速开始</a> ·
  <a href="docs/使用手册.md">使用手册</a> ·
  <a href="docs/插件兼容矩阵.md">插件兼容</a> ·
  <a href="docs/问题日志查看指南.md">问题排查</a>
</p>

一个**轻量、便携**的 DeepSeek Harness（dsh）版本管理器，用于在同一台机器上安装、切换、运行多个 dsh 版本。它把版本、实例、插件与运行态放在同一个界面里，也提供完整的命令行入口。

## 自带 dsh 插件：dsh-multiver-bridge

它解决什么问题：在 dsh 的设置页直接查看 dsh-multiver 的版本、切换默认版本、检查更新，不用切回管理器窗口。

- npm 安装：`dsh plugin --profile web add dsh-multiver-bridge`
- 源码：[`dsh-plugin/`](dsh-plugin/)
- 插件清单：`dsh-plugin/package.json` 的 `dsh.bundle` 指向 [`cordis.patch.yml`](dsh-plugin/cordis.patch.yml)
- 详细说明：[`dsh-plugin/README.md`](dsh-plugin/README.md)

## Highlights

- 🪶 **轻量便携**：Windows 约 10 MB 单 exe，无需安装，放在普通可写目录双击即用。
- 💾 **多版本管理**：安装、切换、默认版本与批量卸载；pnpm store 硬链接共享依赖，省磁盘。
- 🧬 **同版本多实例**：一份 home 可挂多个版本，同一版本可开多个独立实例窗口，运行状态跨版本可见。
- 🖥️ **内嵌运行**：应用内 WebView2 直接打开 dsh，每个版本/实例使用独立缓存；也可一键交给系统浏览器。
- 🧩 **插件管理**：查看、安装、卸载、更新社区插件，支持实例 home、推荐页、兼容提示与更新检查。
- ⌨️ **CLI 自动化**：24 个命令，覆盖版本、实例、运行、导入导出与维护，支持 `--json` 和 `--dry-run`。

## 完整能力

- 🪶 **极致轻量**：Windows 约 10 MB 单 exe，无需安装，双击即用
- 💾 **省磁盘**：用 pnpm store 硬链接，多个版本共享依赖文件
- 📖 **版本更新说明**：点版本号即可就地查看该版本的更新说明（数据来自 dsh 上游 Releases），装之前先了解改了什么
- 🩺 **安装前自检 + 引导**：自动检查 Node / pnpm / 磁盘 / 源连通，缺失时给出下载链接与安装步骤
- 📊 **细粒度进度**：实时显示安装阶段与依赖进度百分比
- 🔁 **失败换源重试**：安装失败按类别提示（网络 / 私有包 / 版本不完整），网络问题可一键换 npm 源重试
- 🚫 **失败版本标记**：依赖已下架的版本自动标灰，避免反复踩坑
- ☑️ **批量操作**：多选版本一键批量卸载（含防呆禁用）
- 🔒 **实例数据隔离**：每个版本可选择共享 home 或挂载独立实例，测试插件不污染主力环境
- 🧬 **同版本多实例**：一份数据可挂多个版本；同一版本可开多个独立实例窗口，运行状态跨版本可见
- 🔗 **可复用官方配置**：一键复用 dsh 官方 `~/.dsh`（会话/凭据/插件立即可用），默认关闭、随时可退
- 🔄 **自动更新**：启动后检查新版本；确认后可下载、SHA256 校验并替换自身 exe 后重启（GitHub 直连失败时自动回退镜像）
- 🧩 **推荐插件页**：内置一份社区插件清单，分类筛选 + 星标置顶；清单从远端拉取、带 30 分钟节流，断网时回退编译期内置副本
- 📦 **配置导出/导入**：一键导出配置+版本清单为 JSON，换机迁移时可预览差异后导入
- ⚙️ **完全自定义**：数据根目录、DSH_HOME、store 位置都可在界面配置
- 🖥️ **内嵌窗口运行**：点「运行」在应用内直接打开 dsh Web 界面（每个版本独立 WebView2 缓存，互不污染），也可一键在系统浏览器打开
- 🚀 **桌面快捷方式**：为任意版本在桌面生成 `DSH <版本号>.lnk`，双击直达对应版本
- 🧩 **dsh 插件管理**（v0.3.0+）：直接在界面里查看某版本已装的插件、安装 / 卸载 / 检查更新，以及从「推荐」页一键安装社区插件（含分类筛选、星标置顶、描述随界面语言切换）
- 🧹 **自动维护**：启动时清理孤立 webview 缓存，定期回收 pnpm store
- ⌨️ **无头 CLI**：子命令风格（v0.3.0+），覆盖查询（`list` / `info` / `versions` / `env` / `which`）、
  操作（`install` / `uninstall` / `set-default` / `isolate` / `clean`）、
  运维（`doctor` / `maintenance` / `export` / `import` / `run` / `set-root`）与实例（`instance`）等 24 个命令，
  支持 `--json`（机读）、`--dry-run`（预览）；不启动界面即可完成全部操作，方便脚本化
- 🧭 **storages 分流向导（v0.4.2+）**：复用官方 `~/.dsh` 时按版本分流 storages——diff 预览 → 自动备份 → 原子写入 → 一键回滚；多版本共用但未分流时给出一次性非阻塞提示
- 🩺 **可操作健康检查（v0.4.2+）**：体检从只读升级为「原因 / 风险 / 建议 / 动作」，支持重建 web 链接、增量插件导入、回收旧布局缓存与闲置 home、不兼容 bundle 指引、SenseVoice 大模型可逆移入 backup
- ⚡ **安装链路修复（v0.4.2+）**：显式 `node-linker=hoisted`、安装日志与阶段耗时落盘、staging 原子落盘（不再误判半成品）；进度区显示阶段已用时、慢源镜像提示与写入期高 IO 提醒，完成页可选预热启动
- 🐧 **Linux AppImage 恢复发布（v0.4.3+）**：Ubuntu 22.04 构建的 `dsh-multiver_<版本>_amd64.AppImage`，内置 Node 22 + pnpm；数据根/配置统一写入 XDG 用户目录，可离线、只读挂载启动；Windows 便携 exe 仍保持 ≤ 12 MB
- 🛠️ **可靠性收尾（v0.4.3+）**：pnpm 安装加 `--ignore-workspace` 避免 workspace 误判；已有手工分流补丁可备份后纳管，旧 `~/.dsh/storages` 非空时提示并可备份；终端 `dsh` 启动计入未分流提示；占用标注逻辑大小并补备份/官方 home 归因；安装日志可复制/打开，预热按钮增加 10s 冷却
- 🔄 **AppImage 更新元数据（v0.4.4+）**：Linux AppImage 内嵌 GitHub Releases zsync 更新信息，并在 Release 旁发布 `.zsync`；可用 AppImageUpdate 等工具检查/增量更新；`SHA256SUMS.txt` 同时覆盖 `.zsync`。
- 🛟 **安全模式（v0.4.1+）**：主界面起不来时用 `dsh-multiver.exe --safe-mode` 打开独立救援窗口，可诊断、导出脱敏诊断包、重置配置 / WebView2 缓存、初始化工作环境；破坏性动作先移入 `trash/`，不会自动删数据、改 ACL 或删 exe。详见[使用手册 · 安全模式](docs/使用手册.md#s101)。

## 截图

主界面 —— 环境自检、已安装版本（含批量操作）、可用版本与安装：

![主界面](docs/screenshots/main.jpg)

数据隔离（独立数据目录）与路径设置：

![数据隔离与路径设置](docs/screenshots/isolate-paths.jpg)

## 下载

从 [Releases](https://github.com/K1-lihongrong/dsh-multiver/releases) 下载：

| 平台 | 文件 | 说明 |
| :--- | :--- | :--- |
| **Windows** | `dsh-multiver.exe` | 便携版，放到**普通可写目录**双击运行（需 WebView2，Win11 及 Win10 1803+ 自带）。不要放 DSH workspace、`C:\Program Files` 或只读目录 |
| **Linux** | `dsh-multiver_<版本>_amd64.AppImage` | 单文件绿色版，**内置 Node 22 + pnpm**；配置/数据写入 `~/.local/share/dsh-multiver`（或 `$XDG_DATA_HOME/dsh-multiver`）；需要系统支持 AppImage（FUSE）运行 |

> Linux 现提供 **AppImage**（内置运行时，可在离线/只读挂载下启动）；deb/rpm 暂不提供。AppImage 官方目录收录 PR #10545 待新 Release 后重测。

📖 **完整操作说明见 [使用手册](docs/使用手册.md)** —— 含环境准备、各项功能、常见问题排查。

🔍 **遇到问题？见 [问题日志查看指南](docs/问题日志查看指南.md)** —— 日志在哪、各记录什么、按现象怎么查。

> 🛟 **主界面打不开？** 连续 3 次非正常退出、主界面 30 秒未就绪或配置损坏时会自动进入安全模式，也可以随时手动执行 `--safe-mode`；诊断与修复都在独立窗口完成，不依赖主界面。

🐧 **Linux**：提供 AppImage（内置 Node 22 + pnpm、XDG 数据根）；AppImage 官方目录 PR #10545 待重测/合并；deb 与 Linux 真桌面多实例长期验收仍待补充（GAP-020）。

## 使用

1. 启动程序（Windows 双击 `dsh-multiver.exe`）
2. 界面顶部会**自动检查环境**（Node / pnpm / 磁盘 / 源）；缺失项会给出下载链接与安装步骤
3. 点「刷新列表」从 npm 拉取可安装的版本
4. 点版本号安装，观察阶段式进度；失败时按类别提示，网络问题可换源重试
5. 点「运行」即可在应用**内嵌窗口**中打开该版本的 `dsh web`，或点「浏览器打开」在系统浏览器中打开
6. 点某版本的「**插件**」按钮，可查看 / 安装 / 卸载该版本的 dsh 插件，或从「推荐」页一键安装社区插件

数据默认存放在 **exe 所在目录**下（`versions/`、`home/`、`store/`），因此该目录必须可写；也可在界面「路径设置」里改到任意位置。

### 运行方式

安装完成后，每个版本都有三种启动途径：

- **运行（内嵌窗口）**：在应用内直接打开 dsh Web 界面（默认 1100×760）。每个**版本 + 目标**使用独立的 WebView2 数据目录（共享窗口 `<数据根>/webview/<版本>/_shared`，实例窗口 `<数据根>/webview/<版本>/<实例id>`），长期累积的 cookie/缓存互不污染，也不会因请求头膨胀触发 dsh 的 `431 / Failed to load plugins`。关闭窗口只终止该目标对应的 dsh 进程，同一版本的其他实例窗口不受影响；同一**目标**再次运行会聚焦已有窗口。
- **浏览器打开**：用一个新控制台窗口启动 dsh，并让 dsh 自动打开系统默认浏览器（端口固定在 `3080`）。若端口被占用，会弹出对话框让你选择「换随机端口」或取消；若该版本已在内嵌窗口运行，也会先弹窗确认是否再开一个。
- **桌面快捷方式**：点按钮为当前版本在桌面生成 `DSH <版本号>.lnk`，双击即可直达该版本——适合常玩的版本直接放桌面。

### 安装失败处理

安装失败时按错误类别给出针对性提示：

- **网络问题**：弹出换源对话框，可从官方 / 阿里云 npmmirror / 腾讯云 / 华为云中选择，或填自定义源，一键重试
- **私有包下架 / 版本不完整**：提示换用更新的版本，并给出进阶方案
- 失败的版本会在列表中标灰划线；用户可手动「清除标记」后重试

### 批量操作

已安装列表支持多选：

- 每个版本左侧有复选框，勾选后底部出现批量操作栏
- 「全选」一键选中本组；「清除选择」取消
- 「批量卸载」一次确认后逐个卸载，实时显示进度，失败项汇总提示
- 批量进行中，选中项的按钮会被禁用（防呆），避免重复操作

### 终端短命令

在某个版本上点「设为默认」后，会在 `%APPDATA%\npm\` 生成 `dsh.cmd` 转发脚本（该目录已在系统 PATH）。之后在**任意终端**直接敲 `dsh` 即可运行已设为默认的版本。

特别是，dsh 的 Web 界面也可以用终端短命令启动 —— 执行：

```bash
dsh web
```

这条命令会把请求转发到已「设为默认」的版本并启动它的 Web 界面，效果与界面上的「运行」按钮一致。其他 dsh 子命令（如 `dsh doctor`、`dsh --version`）同样会命中默认版本。

### 数据隔离

版本行右侧的「实例」下拉用于选择/管理隔离实例。实例是全局实体，一份 `homes/<id>` 可挂到多个版本，同一版本也可建多个实例；会话、插件、配置与共享环境互不干扰，适合测试不兼容插件或对比版本行为。

实例菜单还提供：

- 运行 / 聚焦、打开实例目录
- 改名、删除（删除走回收站）
- 新建实例、切换该版本的主按钮目标
- 全局面板「实例管理」集中查看孤儿、挂载/解除、扫描占用

实例的内部 id 只用于路径、CLI/JSON 和日志，界面只显示实例名称。

### 查看版本更新说明

点「可用版本」的版本号 chip、或「已安装版本」的版本号，即可就地展开该版本的更新说明
（数据来自 dsh 上游 GitHub Releases，Markdown 已由 GitHub 渲染为 HTML，经白名单消毒后展示）。
标题栏整行可点收起，附「在浏览器打开原文」按钮。装之前就能了解每个版本改了什么。
说明按版本缓存：同一个版本看过一次后，再点（无论从哪条路径）都会立即显示。

### 路径设置

「路径设置」面板可直接打开各数据目录（点击任意路径行即在文件管理器打开）。
默认展示 5 个核心目录（`versions` / `home` / `store` / `cache` / `state`），
点「**展开全部目录**」可查看 `logs` / `webview` / `trash` / `assets` 等其余目录。
数据根目录可在此修改（自动去除首尾空格）。

### 自动维护

程序启动时会在后台（不阻塞界面）：

- 清理孤立的 webview 数据目录（对应版本已卸载的）
- 距上次 7 天以上时，低优先级运行 `pnpm store prune` 回收未引用的包

日志写在 `<数据根>/logs/maintenance.log`。

### 命令行模式（CLI）

v0.3.0 起为**子命令风格** —— 带任一 CLI 子命令时不启动图形界面，执行完按退出码退出（成功 `0` / 失败 `1`）：

```bash
dsh-multiver.exe list                                    # 列出已安装版本
dsh-multiver.exe install <版本> [--registry <url>]       # 无头安装
dsh-multiver.exe uninstall <版本>                        # 无头卸载
dsh-multiver.exe set-default <版本>                      # 设默认版本
dsh-multiver.exe maintenance [--cleanup|--prune]         # 无头维护
dsh-multiver.exe instance create --name 对比用 --attach <版本>   # 创建实例
dsh-multiver.exe instance list --json                    # 实例列表（含孤儿；默认不算占用）
dsh-multiver.exe instance list --sizes --json            # 同时扫描各实例占用
dsh-multiver.exe run <版本> --instance <id>              # 指定实例启动
dsh-multiver.exe install <版本> --dry-run                # 只预览，不执行
dsh-multiver.exe help                                    # 帮助
```

- `list` 一行一个版本号（默认版本以 `* ` 前缀标记），输出可直接管道
- 安装进度走 stderr，stdout 保持干净
- 破坏性命令**无交互确认**，请确保参数正确
- **从 v0.2.x 升级**：旧 `--flag` 语法已移除；当前命令见上方命令表或运行 `dsh-multiver.exe help`

详见 [使用手册 · 命令行模式](docs/使用手册.md#s8)。

## 与其他 dsh 工具的区别

dsh 生态里已有几个相关工具，`dsh-multiver` 的定位与它们不同：

| 工具 | 定位 | 数据隔离 | 省磁盘 | 环境自检 | 形态 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **dsh-multiver** | 版本管理 + 插件管理 + 省磁盘 + 自检 | ✅ 可选 | ✅ pnpm store 硬链接 | ✅ 5 项（含磁盘/源）+ 引导 | 约 10 MB 单 exe |
| [dshvm](https://github.com/dsh-so/dshvm) | 版本管理 + 数据隔离 | ✅（核心特性） | 未强调 | ✅ 引导页 | Tauri + CLI |
| [dsh-launcher](https://github.com/NevermindZZT/dsh-launcher) | 一键启动 | ❌ | N/A | ✅ doctor | 2 MB 单文件 |

**简而言之**：

- 需要**最彻底的数据隔离** → 推荐 dshvm
- 只需要**一键启动** → 推荐 dsh-launcher
- 想要**省磁盘 + 安装前自检 + 便携单文件** → 用 dsh-multiver

## 核心机制

### 为什么用 `node-linker=hoisted`

dsh 运行时按 Node 常规方式解析依赖。pnpm 默认的**符号链接**结构会导致：

```
Error: Cannot find package '...\node_modules\.pnpm\node_modules\@deepseek-ai\cordis\index.js'
```

因此每个版本目录会写入 `.npmrc`：

```
node-linker=hoisted
```

生成扁平化的真实 `node_modules`（兼容 dsh），同时底层仍用 store 硬链接保持去重。

### 为什么要允许构建脚本

pnpm 10+ 默认**不执行**依赖的构建脚本，会导致 `ERR_PNPM_IGNORED_BUILDS`（node-pty、koffi 等原生模块缺失）。安装时使用：

```
--config.dangerouslyAllowAllBuilds=true
```

## 开发

> 📋 **后续版本路线图**见 [`docs/后续版本路线图.md`](docs/后续版本路线图.md) —— 当前版本（v0.4.4）的范围、人日、验收标准与工程守则。

```bash
# 安装依赖
pnpm install

# 开发模式（热重载）
pnpm tauri dev

# Windows：打包便携版单 exe
pnpm tauri build --no-bundle

# Linux：开发调试
pnpm tauri dev

# Linux AppImage（推荐 Ubuntu 22.04）：先准备内置 Node+pnpm，再打包
bash scripts/prepare-linux-runtime.sh
pnpm tauri build --bundles appimage

# 重新生成图标（修改 icon-source.svg 后）
node gen-icons.mjs
```

产物位置：
- Windows：`src-tauri/target/release/dsh-multiver.exe`
- Linux：`src-tauri/target/release/bundle/appimage/dsh-multiver_<版本>_amd64.AppImage`（内置运行时包，体积约 180 MB）

### 环境要求

**运行（使用现成产物）**：
- Windows：WebView2（Win11 / Win10 1803+ 自带）
- Linux：AppImage 已内置 Node/pnpm 与运行时库；源码开发/CI 需 WebKitGTK 4.1 等依赖

**开发 / 从源码构建**：
- Node.js `^22.19.0` 或 `>=24.2`
- pnpm 10+（建议 11.x 及以上；便携版内置 12.11.2）
- Rust 工具链
- Windows：MSVC C++ 构建工具 + Windows SDK
- Linux：`libwebkit2gtk-4.1-dev`、`libgtk-3-dev`、`libayatana-appindicator3-dev`、`librsvg2-dev`、`libdbus-1-dev`、`libxdo-dev`、`libssl-dev`、`build-essential`、`pkg-config` 等

## 技术栈

- **外壳**：Tauri 2（Rust）
- **前端**：Vite 8 + Vue 3
- **打包**：Windows 便携版单 exe；Linux AppImage

## 已知限制

- 便携版单 exe 不含 WebView2；Win11 / Win10 1803+ 自带 UCRT。当前构建**不依赖 VC++ Redistributable**（已用导入表验证，仅依赖系统 UCRT）；极老系统仍可能需要手动安装 WebView2
- 终端 `dsh` 转发脚本写入 `%APPDATA%\npm\`，该目录需在 PATH 中
- 便携运行时（Node/pnpm）自动下载仅在 Windows 按需进行；Linux AppImage 内置 Node 22 + pnpm，在首次安装/启动时按需解压到 `<数据根>/tools/`
- pnpm 需 **10+**：allowBuilds 构建脚本审批依赖其语法；低于 10 环境检查会提示升级
- 安装 GitHub / Git 来源插件需要系统 git（环境检查会提示，非致命）
- Windows 系统代理会自动用于下载/更新（仅在未设置 HTTP(S)_PROXY 环境变量时）
- Windows 图标有缓存，更新 exe 后若图标未变，需清缓存（`ie4uinit.exe -show` 或重启资源管理器）
- 部分早期 dsh 版本依赖已下架的私有包，任何源都无法安装（界面会标灰并提示换版本）
- 使用 npm 官方源时，国内下载可能较慢；淘宝镜像同步滞后，可能出现子包缺失（安装失败可换官方源重试）
- **单实例**：重复启动会聚焦已运行的管理器窗口；版本快捷方式在管理器运行时会在其中打开对应版本的内嵌窗口；CLI 不受影响
- **macOS 暂未支持**
- **Linux 提供 AppImage**（内置 Node/pnpm）；deb/rpm 暂不提供；真桌面多实例长期验收与 AppImage 目录上架（PR #10545）仍待补充

## 征求协助（非 Windows 平台）

本项目主要在 Windows 上开发；Linux 已恢复 AppImage 构建，欢迎在更多发行版实测；真实 Linux 桌面多实例与 macOS 尚未验证。
若你有对应环境，欢迎帮忙实测或适配，详见 **[征求协助](docs/征求协助.md)**。

## 致谢

- [DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) — 本项目管理的对象
- [Tauri](https://tauri.app/) — 应用外壳
- [Vue](https://vuejs.org/) — 前端框架

## License

[MIT](LICENSE)
