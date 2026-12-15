use std::path::Path;
use std::process::Command;

#[cfg(windows)]
pub(crate) fn pnpm_command() -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let mut c = Command::new("cmd");
    c.arg("/C").arg("pnpm");
    // 静默运行，不弹终端黑框（刷新版本列表等场景避免误导用户）
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

#[cfg(not(windows))]
pub(crate) fn pnpm_command() -> Command {
    Command::new("pnpm")
}

/// 从 npm 查询所有可安装的版本号，倒序返回。
/// 显式指定 store/cache/state，避免污染 pnpm 全局目录。
pub fn list_remote(
    store_dir: &Path,
    cache_dir: &Path,
    state_dir: &Path,
) -> (bool, Vec<String>, String) {
    list_remote_with_runner(
        &crate::ports::ProcessPnpmRunner,
        store_dir,
        cache_dir,
        state_dir,
    )
}

/// PnpmRunner 端口的可测试入口。生产路径使用 ProcessPnpmRunner，测试注入 fake。
pub(crate) fn list_remote_with_runner<R: crate::ports::PnpmRunner>(
    runner: &R,
    store_dir: &Path,
    cache_dir: &Path,
    state_dir: &Path,
) -> (bool, Vec<String>, String) {
    // 注意：pnpm view 不接受顶层 --store-dir/--cache-dir/--state-dir（会报 Unknown option），
    // 要用 --config.xxx=value 形式传，既不报错也保持"不污染全局目录"的意图。
    let args = vec![
        "view".to_string(),
        "@deepseek-ai/dsh".to_string(),
        "versions".to_string(),
        "--json".to_string(),
        format!("--config.store-dir={}", store_dir.to_string_lossy()),
        format!("--config.cache-dir={}", cache_dir.to_string_lossy()),
        format!("--config.state-dir={}", state_dir.to_string_lossy()),
    ];
    let out = match runner.run(&args) {
        Ok(out) => out,
        Err(e) => return (false, Vec::new(), e),
    };
    if !out.success {
        let msg = if out.stderr.trim().is_empty() {
            out.stdout
        } else {
            out.stderr
        };
        return (false, Vec::new(), msg);
    }
    (true, parse_remote_versions(&out.stdout), String::new())
}

/// 解析 `pnpm view @deepseek-ai/dsh versions --json` 的 stdout。
///
/// 真实 pnpm 在不同版本/配置下可能输出：
/// - 字符串数组：`["0.1.0","0.2.0"]`
/// - 仅一个元素的嵌套数组：`[["0.1.0","0.2.0"]]`
/// - 非 JSON 的逐行输出（极老版本或参数被改写时）
///
/// 返回值保持原有语义：**倒序**，最新版本在前。
pub fn parse_remote_versions(stdout: &str) -> Vec<String> {
    let trimmed = stdout.trim();
    let mut versions: Vec<String> = Vec::new();
    if let Ok(v) = serde_json::from_str::<Vec<String>>(trimmed) {
        versions = v;
    } else if let Ok(v) = serde_json::from_str::<Vec<Vec<String>>>(trimmed) {
        if let Some(first) = v.into_iter().next() {
            versions = first;
        }
    } else {
        versions = trimmed
            .lines()
            .map(|s| {
                s.trim()
                    .trim_matches('"')
                    .trim_matches(',')
                    .trim_matches('[')
                    .trim_matches(']')
                    .to_string()
            })
            .filter(|s| !s.is_empty())
            .collect();
    }
    versions.reverse();
    versions
}

/// 管理器生成的转发脚本的标记（用于识别"这是管理器写的，不是官方 dsh"）。
/// 卸载/覆盖时据此判断，避免误删官方 `npm i -g` 装的 dsh。
pub const FORWARD_SCRIPT_MARKER: &str = "dsh-multiver-generated";

/// 判断某脚本内容是否是管理器生成的（含标记）。
pub fn is_forward_script(content: &str) -> bool {
    content.contains(FORWARD_SCRIPT_MARKER)
}

/// 检查给定路径是否已存在**非管理器生成**的 dsh 命令（可能是官方装的）。
/// 返回 Some(路径) 表示存在且非本管理器所有 → 调用方应提示用户。
pub fn existing_foreign_dsh(dir: &Path) -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let p = dir.join("dsh.cmd");
    #[cfg(not(windows))]
    let p = dir.join("dsh");
    if !p.exists() {
        return None;
    }
    match std::fs::read_to_string(&p) {
        Ok(content) => {
            if is_forward_script(&content) {
                None // 是本管理器生成的，可安全覆盖
            } else {
                Some(p) // 别人家的
            }
        }
        Err(_) => Some(p), // 读不了，保守视为"别人家的"
    }
}

/// 生成 dsh.cmd 转发脚本内容。
///
/// - version: 默认版本号
/// - root_dir: 数据根目录（绝对路径）
/// - dsh_home: 该版本的 DSH_HOME（由 `commands::resolve_home` 算好传入，
///   已含隔离 / 复用官方 ~/.dsh / 管理器共享 三种情况的最终路径）
///
/// 版本号、根目录、DSH_HOME 都**直接写死在脚本里**（由 Rust 在生成时算好），
/// 避免批处理解析 config.json 的脆弱性。
/// 脚本内带保险：若 DSH_HOME 目录不存在，则不设该变量，回退到 dsh 默认（~/.dsh）。
///
/// 平台分派：Windows 生成 .cmd 批处理，Unix 生成 POSIX sh 脚本。
#[cfg(windows)]
pub fn build_forward_script(version: &str, root_dir: &str, dsh_home: &str) -> String {
    // 确保 root 以反斜杠结尾，方便拼接
    let mut root = root_dir.replace('/', "\\");
    if !root.ends_with('\\') {
        root.push('\\');
    }
    // DSH_HOME 由调用方（regenerate_forward_script）通过 resolve_home 算好传入，
    // 这里统一转成反斜杠形式（Windows 批处理友好）。
    let home = dsh_home.replace('/', "\\");
    let mut s = String::new();
    s.push_str("@echo off\r\n");
    // 标记：管理器生成的转发脚本（供识别，避免误删官方 dsh）
    s.push_str(&format!("rem {}\r\n", FORWARD_SCRIPT_MARKER));
    s.push_str("setlocal\r\n");
    // 版本号直接写死在脚本里（由 Rust 在设默认时生成），避免解析 JSON 的脆弱性
    s.push_str(&format!("set \"VER={}\"\r\n", version));
    s.push_str(&format!("set \"ROOT={}\"\r\n", root_dir));
    // 便携/内置运行时优先：系统无 Node/pnpm 时，终端转发也能工作（尤其 AppImage/内置运行时）。
    s.push_str("if exist \"%ROOT%\\tools\\node\" set \"PATH=%ROOT%\\tools\\node;%PATH%\"\r\n");
    s.push_str("if exist \"%ROOT%\\tools\\pnpm\" set \"PATH=%ROOT%\\tools\\pnpm;%PATH%\"\r\n");
    // Node 能力守卫：dsh 依赖 import.meta.main（Node 22.19+ / 24+）；缺失时 dsh 会静默
    // 退出（零输出、exit 0），用户会以为"命令没反应"。这里提前拦下并说明。
    s.push_str("node -e \"if(typeof import.meta.main!=='boolean')process.exit(1)\" 2>nul\r\n");
    s.push_str("if errorlevel 1 (\r\n");
    s.push_str("  echo [dsh] 当前 Node 不支持 dsh 所需的 import.meta.main 特性。 1>&2\r\n");
    s.push_str("  echo [dsh] 需要 Node 22.19+ 或 24+。请升级 Node，或在管理器界面查看「环境检查」。 1>&2\r\n");
    s.push_str("  exit /b 1\r\n");
    s.push_str(")\r\n");
    // M3b：终端启动也带标记，供 dsh 插件识别版本与来源。
    // 不注入 MODE/PID：这里没有 launcher 进程，PID 会误导判定。
    s.push_str("set \"DSH_MULTIVER_VERSION=%VER%\"\r\n");
    s.push_str("set \"DSH_MULTIVER_ROOT=%ROOT%\"\r\n");
    s.push_str("set \"DSH_MULTIVER_EXE=%ROOT%\\dsh-multiver.exe\"\r\n");
    s.push_str(&format!("set \"DSH_HOME_CANDIDATE={}\"\r\n", home));
    s.push_str("set \"BIN=%ROOT%\\versions\\%VER%\\node_modules\\.bin\\dsh.cmd\"\r\n");
    s.push_str("if not exist \"%BIN%\" (\r\n");
    s.push_str("  echo [dsh] version %VER% not found at %BIN%\r\n");
    s.push_str("  exit /b 1\r\n");
    s.push_str(")\r\n");
    // 保险：DSH_HOME 目录不存在则不设该变量，回退到 dsh 默认位置
    s.push_str("if exist \"%DSH_HOME_CANDIDATE%\" (\r\n");
    s.push_str("  set \"DSH_HOME=%DSH_HOME_CANDIDATE%\"\r\n");
    s.push_str(") else (\r\n");
    s.push_str("  echo [dsh] 数据目录不存在，回退到 dsh 默认位置: %DSH_HOME_CANDIDATE%\r\n");
    s.push_str(")\r\n");
    // v0.4.3 H3：记录「经由终端转发脚本启动过该版本」，供未分流提示统计。
    s.push_str(
        "if not exist \"%ROOT%\\state\\launched\" mkdir \"%ROOT%\\state\\launched\" >nul 2>nul\r\n",
    );
    s.push_str("type nul > \"%ROOT%\\state\\launched\\%VER%\" 2>nul\r\n");
    s.push_str("call \"%BIN%\" %*\r\n");
    s
}

/// Unix 版转发脚本（POSIX sh）。生成 `dsh`（无扩展名，需可执行）。
///
/// 注意：本分支在 Windows 上不参与编译，尚未经真机验证（见 docs/开发缺口.md GAP-005）。
#[cfg(unix)]
pub fn build_forward_script(version: &str, root_dir: &str, dsh_home: &str) -> String {
    let root = root_dir.trim_end_matches('/');
    let home = dsh_home;
    format!(
        "#!/bin/sh\n\
         # {marker}\n\
         # dsh-multiver 转发脚本（自动生成，请勿手改）\n\
         VER='{version}'\n\
         ROOT='{root}'\n\
         # 便携/内置运行时优先（AppImage 的 Node/pnpm 解压在 $ROOT/tools）\n\
         if [ -d \"$ROOT/tools/node/bin\" ]; then PATH=\"$ROOT/tools/node/bin:$PATH\"; export PATH; fi\n\
         if [ -d \"$ROOT/tools/pnpm\" ]; then PATH=\"$ROOT/tools/pnpm:$PATH\"; export PATH; fi\n\
         # Node 能力守卫：dsh 依赖 import.meta.main（Node 22.19+ / 24+）；缺失时\n\
         # dsh 会静默退出（零输出、exit 0），用户会以为\"命令没反应\"。这里提前拦下并说明。\n\
         if ! node -e 'if(typeof import.meta.main!==\"boolean\")process.exit(1)' 2>/dev/null; then\n\
         \x20 echo \"[dsh] 当前 Node 不支持 dsh 所需的 import.meta.main 特性。\" >&2\n\
         \x20 echo \"[dsh] 需要 Node 22.19+ 或 24+，当前：$(node --version 2>/dev/null || echo 未安装)\" >&2\n\
         \x20 echo \"[dsh] 请升级 Node，或在管理器界面查看「环境检查」。\" >&2\n\
         \x20 exit 1\n\
         fi\n\
         export DSH_MULTIVER_VERSION=\"$VER\"\n\
         export DSH_MULTIVER_ROOT=\"$ROOT\"\n\
         if [ -n \"${{APPIMAGE:-}}\" ]; then export DSH_MULTIVER_EXE=\"$APPIMAGE\"; else export DSH_MULTIVER_EXE=\"$ROOT/dsh-multiver\"; fi\n\
         BIN=\"$ROOT/versions/$VER/node_modules/.bin/dsh\"\n\
         if [ ! -x \"$BIN\" ]; then\n\
         \x20 echo \"[dsh] 找不到版本 $VER 的入口: $BIN\" >&2\n\
         \x20 exit 1\n\
         fi\n\
         if [ -d '{home}' ]; then\n\
         \x20 export DSH_HOME='{home}'\n\
         else\n\
         \x20 echo \"[dsh] 数据目录不存在，回退到 dsh 默认位置: {home}\" >&2\n\
         fi\n\
         mkdir -p \"$ROOT/state/launched\" 2>/dev/null || true\n\
         : > \"$ROOT/state/launched/$VER\" 2>/dev/null || true\n\
         exec \"$BIN\" \"$@\"\n",
        version = version,
        root = root,
        home = home,
        marker = FORWARD_SCRIPT_MARKER
    )
}

/// 把转发脚本写入目标目录（文件名与可执行权限按平台区分）
pub fn write_forward_script(dir: &Path, content: &str) -> std::io::Result<String> {
    std::fs::create_dir_all(dir)?;
    #[cfg(windows)]
    let path = dir.join("dsh.cmd");
    #[cfg(unix)]
    let path = dir.join("dsh");
    std::fs::write(&path, content)?;
    // Unix：设为可执行，否则无法作为命令运行
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
    }
    Ok(path.to_string_lossy().to_string())
}

/// 用系统默认浏览器打开 URL（跨平台）。
pub fn open_url(url: &str) -> (bool, String) {
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
    };
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = Command::new("xdg-open").arg(url).spawn();

    match result {
        Ok(_) => (true, String::new()),
        Err(e) => (false, e.to_string()),
    }
}

/// 打开文件夹
pub fn open_folder(path: &Path) -> (bool, String) {
    #[cfg(windows)]
    let result = Command::new("explorer").arg(path).spawn();
    #[cfg(not(windows))]
    let result = Command::new("xdg-open").arg(path).spawn();

    match result {
        Ok(_) => (true, String::new()),
        Err(e) => (false, e.to_string()),
    }
}

// Unix 版转发脚本的测试（守卫 + 基本结构）
#[cfg(all(test, unix))]
mod unix_tests {
    use super::*;

    #[test]
    fn unix_forward_script_has_node_guard() {
        // Unix 转发脚本也必须在调 dsh 前做 Node 能力守卫
        // （否则 22.16 下 dsh 静默退出，纯 CLI 用户会遇到"命令没反应"）
        let s = build_forward_script("0.2.0-rc.2", "/home/u/dsh", "/home/u/dsh/home");
        assert!(s.contains("import.meta.main"), "应含 Node 特性探测");
        assert!(s.contains("22.19"), "应提示所需版本");
        assert!(s.contains("exit 1"), "应有失败退出");
        // 守卫应在 exec dsh 之前
        let guard_pos = s.find("import.meta.main").unwrap();
        let exec_pos = s.find("exec \"$BIN\"").unwrap();
        assert!(guard_pos < exec_pos, "守卫必须在 exec dsh 之前");
    }

    #[test]
    fn unix_forward_script_sets_home_and_bin() {
        let s = build_forward_script(
            "0.2.0-rc.2",
            "/home/u/dsh",
            "/home/u/dsh/versions/0.2.0-rc.2/home",
        );
        assert!(s.contains("VER='0.2.0-rc.2'"));
        assert!(s.contains("ROOT='/home/u/dsh'"));
        // 隔离版本 → home 指向版本目录
        assert!(s.contains("/home/u/dsh/versions/0.2.0-rc.2/home"));
        assert!(s.contains("#!/bin/sh"), "应是 POSIX sh 脚本");
        // v0.4.3：内置运行时优先 + 终端启动标记（供 H3 未分流提示统计）
        assert!(s.contains("$ROOT/tools/node/bin"), "应优先使用内置 Node");
        assert!(s.contains("state/launched/$VER"), "应记录终端启动版本");
    }
}

// 转发脚本的测试断言针对 Windows 批处理格式；Unix 版内容不同，
// 故仅在 Windows 下编译（Unix 分支待真机验证，见 GAP-005）。
#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn forward_script_shared_home() {
        let s = build_forward_script("0.1.7", "D:\\DSH", "D:\\DSH\\home");
        // 非隔离：DSH_HOME 指向 <根>\home
        assert!(s.contains("set \"VER=0.1.7\""));
        assert!(s.contains("set \"ROOT=D:\\DSH\""));
        assert!(s.contains("set \"DSH_HOME_CANDIDATE=D:\\DSH\\home\""));
        // 入口指向版本目录下的 dsh.cmd
        assert!(s.contains("%ROOT%\\versions\\%VER%\\node_modules\\.bin\\dsh.cmd"));
        assert!(s.contains("call \"%BIN%\" %*"));
        // 必须是 CRLF（Windows 批处理）
        assert!(s.contains("\r\n"));
        assert!(!s.contains("\n\n") || s.contains("\r\n"));
    }

    #[test]
    fn forward_script_isolated_home() {
        let s = build_forward_script("0.2.0", "D:\\DSH", "D:\\DSH\\versions\\0.2.0\\home");
        // 隔离：DSH_HOME 指向 <根>\versions\<版本>\home
        assert!(s.contains("set \"DSH_HOME_CANDIDATE=D:\\DSH\\versions\\0.2.0\\home\""));
    }

    #[test]
    fn forward_script_normalizes_slashes_and_trailing_backslash() {
        // root 用正斜杠、且不以反斜杠结尾 → 应归一化为反斜杠并补尾
        let s = build_forward_script("1.0.0", "D:/data/root", "D:/data/root/home");
        assert!(s.contains("set \"DSH_HOME_CANDIDATE=D:\\data\\root\\home\""));
    }

    #[test]
    fn forward_script_has_node_guard() {
        // 转发脚本必须在调 dsh 前做 Node 能力守卫（否则 22.16 下 dsh 静默退出）
        let s = build_forward_script("0.1.7", "D:\\DSH", "D:\\DSH\\home");
        assert!(s.contains("import.meta.main"), "应含 Node 特性探测");
        assert!(s.contains("22.19"), "应提示所需版本");
        assert!(s.contains("errorlevel 1"), "应有失败分支");
        assert!(s.contains("state\\launched\\%VER%"), "应记录终端启动版本");
        assert!(s.contains("%ROOT%\\tools\\node"), "应优先使用内置 Node");
    }

    #[test]
    fn forward_script_root_already_trailing_backslash() {
        // root 已以反斜杠结尾 → 不应出现双反斜杠
        let s = build_forward_script("1.0.0", "D:\\data\\", "D:\\data\\home");
        assert!(s.contains("set \"DSH_HOME_CANDIDATE=D:\\data\\home\""));
        assert!(!s.contains("D:\\data\\\\home"));
    }

    struct FakePnpmRunner {
        out: crate::ports::CommandOutput,
    }

    impl crate::ports::PnpmRunner for FakePnpmRunner {
        fn run(&self, _args: &[String]) -> Result<crate::ports::CommandOutput, String> {
            Ok(self.out.clone())
        }
    }

    #[test]
    fn list_remote_uses_pnpm_runner_port() {
        let runner = FakePnpmRunner {
            out: crate::ports::CommandOutput {
                success: true,
                stdout: r#"["0.1.0","0.2.0"]"#.to_string(),
                stderr: String::new(),
            },
        };
        let (ok, versions, err) = list_remote_with_runner(
            &runner,
            Path::new("/tmp/store"),
            Path::new("/tmp/cache"),
            Path::new("/tmp/state"),
        );
        assert!(ok, "err={err}");
        assert_eq!(versions, vec!["0.2.0", "0.1.0"]);
    }

    #[test]
    fn forward_script_injects_multiver_env() {
        // M3b：终端启动也要带版本/根/exe 标记，供 dsh 插件识别来源。
        // 不含 MODE/PID —— 终端没有 launcher 进程，PID 会误导判定。
        let s = build_forward_script("0.1.7", "D:\\DSH", "D:\\DSH\\home");
        assert!(s.contains("set \"DSH_MULTIVER_VERSION=%VER%\""));
        assert!(s.contains("set \"DSH_MULTIVER_ROOT=%ROOT%\""));
        assert!(s.contains("set \"DSH_MULTIVER_EXE=%ROOT%\\dsh-multiver.exe\""));
        assert!(!s.contains("DSH_MULTIVER_MODE"));
        assert!(!s.contains("DSH_MULTIVER_PID"));
    }
}
