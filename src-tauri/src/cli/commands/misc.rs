//! 其余命令：isolate / shortcut / copy-shared / clear-isolated / export / import / run / setup-runtime / update。

use crate::cli::load_ctx;
use crate::cli::output::{info_fail, json_str, out_result};
use crate::cli::IsolateAction;
use crate::domain::{HomeRef, InstanceId, VersionId};
use crate::instances;
use crate::runtime::RuntimeProgress;
use crate::versions;

/// 便携运行时下载的进度回调：TTY 下单行刷新「阶段 + 已下载 / 总量 (百分比)」。
///
/// `json` 模式下不输出（stdout 只能有 JSON）。Node 与 pnpm 两段下载共用此回调
/// （原先两处逐字重复）。
fn runtime_progress_cb(json: bool) -> impl Fn(RuntimeProgress) {
    move |p| {
        if json {
            return;
        }
        match p.total {
            Some(t) if t > 0 => eprint!(
                "\r{}  {:.1} / {:.1} MB ({:.0}%)",
                p.stage,
                p.done as f64 / 1e6,
                t as f64 / 1e6,
                p.done as f64 * 100.0 / t as f64
            ),
            _ => eprint!("\r{}", p.stage),
        }
    }
}

/// `export [<文件>]`：导出配置 + 版本清单（JSON）。默认写到数据根目录。
pub fn cmd_export(file: Option<&str>, json: bool) -> i32 {
    let ctx = load_ctx();
    let out = match file {
        Some(f) => std::path::PathBuf::from(f),
        None => ctx.dirs.root.join(format!(
            "dsh-multiver-backup-{}.json",
            crate::logging::now_secs()
        )),
    };
    match crate::backup::export_to_file(&ctx.cfg, &ctx.dirs.versions, &out) {
        Ok(path) => {
            if json {
                println!(
                    "{}",
                    json_str(&serde_json::json!({ "ok": true, "path": path }))
                );
            } else {
                println!("已导出：{}", path);
            }
            0
        }
        Err(e) => {
            out_result(json, false, &e);
            1
        }
    }
}

/// `shortcut <版本>`：为某版本创建桌面快捷方式。
pub fn cmd_shortcut(version: &str, dry_run: bool, json: bool) -> i32 {
    let ctx = load_ctx();
    if !versions::exists(&ctx.dirs.versions, version) {
        return info_fail(json, &format!("版本 {} 未安装", version));
    }
    let exe = crate::manager_dir_plain().join(if cfg!(windows) {
        "dsh-multiver.exe"
    } else {
        "dsh-multiver"
    });
    if dry_run {
        if json {
            println!(
                "{}",
                json_str(&serde_json::json!({
                    "dry_run": true, "action": "shortcut", "version": version,
                }))
            );
        } else {
            println!("[dry-run] 将为版本 {} 创建桌面快捷方式", version);
            println!("[dry-run] 未执行任何操作");
        }
        return 0;
    }
    match crate::launcher::create_desktop_shortcut(&exe, version) {
        Ok(path) => {
            out_result(json, true, &format!("已创建桌面快捷方式：{}", path));
            0
        }
        Err(e) => {
            out_result(json, false, &e);
            1
        }
    }
}

/// 解析版本默认目标或显式实例的 home；未隔离且未指定实例时报错。
fn resolve_cli_home(
    cfg: &crate::config::Config,
    dirs: &crate::config::Dirs,
    version: &str,
    instance: Option<&str>,
) -> Result<(std::path::PathBuf, Option<String>), String> {
    let vid = VersionId::new(version)?;
    match instance {
        Some(raw) => {
            let id = InstanceId::new(raw)?;
            if !cfg.instance_exists(&id) {
                return Err(format!("实例 {} 不存在", id));
            }
            let mounted = cfg
                .version_instances
                .get(&vid)
                .map(|ids| ids.contains(&id))
                .unwrap_or(false);
            if !mounted {
                return Err(format!("实例 {} 未挂载到 {}", id, version));
            }
            Ok((
                crate::paths::resolve_home_ref(dirs, &HomeRef::Instance(id.clone())),
                Some(id.to_string()),
            ))
        }
        None => {
            let target = cfg.home_ref_for(&vid, None);
            if matches!(target, HomeRef::Shared | HomeRef::Official) {
                return Err("该版本未开启隔离，请用 --instance 指定实例".into());
            }
            Ok((
                crate::paths::resolve_home_ref(dirs, &target),
                match target {
                    HomeRef::Instance(id) => Some(id.to_string()),
                    _ => None,
                },
            ))
        }
    }
}

/// `copy-shared <版本> [--instance <id>]`：把共享 home 数据复制到目标实例 home。
pub fn cmd_copy_shared(version: &str, instance: Option<&str>, dry_run: bool, json: bool) -> i32 {
    let ctx = load_ctx();
    if !versions::exists(&ctx.dirs.versions, version) {
        return info_fail(json, &format!("版本 {} 未安装", version));
    }
    let shared = ctx.dirs.home.clone();
    let (isolated, instance_id) = match resolve_cli_home(&ctx.cfg, &ctx.dirs, version, instance) {
        Ok(v) => v,
        Err(e) => return info_fail(json, &e),
    };
    if dry_run {
        if json {
            println!(
                "{}",
                json_str(&serde_json::json!({
                    "dry_run": true, "action": "copy-shared", "version": version,
                    "instance": instance_id,
                    "from": shared.to_string_lossy(), "to": isolated.to_string_lossy(),
                }))
            );
        } else {
            println!(
                "[dry-run] 将把 {} 复制到 {}",
                shared.to_string_lossy(),
                isolated.to_string_lossy()
            );
            println!("[dry-run] 未执行任何操作");
        }
        return 0;
    }
    let (ok, msg, _) = versions::copy_shared_to_isolated(&shared, &isolated);
    out_result(json, ok, &msg);
    if ok {
        0
    } else {
        1
    }
}

/// `clear-isolated <版本> [--instance <id>]`：清空目标实例 home（保留版本本身）。
pub fn cmd_clear_isolated(version: &str, instance: Option<&str>, dry_run: bool, json: bool) -> i32 {
    let ctx = load_ctx();
    if !versions::exists(&ctx.dirs.versions, version) {
        return info_fail(json, &format!("版本 {} 未安装", version));
    }
    let (home, instance_id) = match resolve_cli_home(&ctx.cfg, &ctx.dirs, version, instance) {
        Ok(v) => v,
        Err(e) => return info_fail(json, &e),
    };
    if dry_run {
        if json {
            println!(
                "{}",
                json_str(&serde_json::json!({
                    "dry_run": true, "action": "clear-isolated", "version": version,
                    "instance": instance_id,
                    "home": home.to_string_lossy(),
                }))
            );
        } else {
            println!("[dry-run] 将清空隔离数据：{}", home.to_string_lossy());
            println!("[dry-run] 未执行任何操作");
        }
        return 0;
    }
    let (ok, msg) = versions::clear_home_dir(&home, version);
    out_result(json, ok, &msg);
    if ok {
        0
    } else {
        1
    }
}

/// `isolate <版本> [--off|--list|--attach <id>|--detach <id>]`。
/// 无选项 = 幂等确保；旧 --off 兼容为解除该版本全部挂载（实例本体保留）。
pub fn cmd_isolate(version: &str, action: IsolateAction, dry_run: bool, json: bool) -> i32 {
    let mut ctx = load_ctx();
    let installed = versions::exists(&ctx.dirs.versions, version);
    let vid = match VersionId::new(version) {
        Ok(v) => v,
        Err(e) => return info_fail(json, &e),
    };

    if let IsolateAction::List = action {
        if !installed {
            return info_fail(json, &format!("版本 {} 未安装", version));
        }
        let view = instances::views(&ctx.cfg, &ctx.dirs, &std::collections::BTreeMap::new());
        let selected = ctx
            .cfg
            .selected_target
            .get(&vid)
            .and_then(|t| t.as_ref())
            .map(|id| id.to_string());
        let list: Vec<_> = view
            .instances
            .into_iter()
            .filter(|i| i.mounted_versions.iter().any(|v| v == version))
            .collect();
        if json {
            println!(
                "{}",
                json_str(&serde_json::json!({
                    "version": version,
                    "isolated": !list.is_empty(),
                    "selected_target": selected,
                    "instances": list,
                }))
            );
        } else {
            println!("版本 {} 的实例：", version);
            println!("  主按钮：{}", selected.as_deref().unwrap_or("共享 home"));
            if list.is_empty() {
                println!("  （无挂载实例）");
            }
            for inst in &list {
                println!("  {}  {}  home={}", inst.id, inst.name, inst.home);
            }
        }
        return 0;
    }

    let action_desc = match &action {
        IsolateAction::Ensure => "开启数据隔离（确保默认实例）".to_string(),
        IsolateAction::Off => "解除该版本与全部实例的挂载（实例保留）".to_string(),
        IsolateAction::Attach { id } => format!("把实例 {id} 挂载到 {version}"),
        IsolateAction::Detach { id } => format!("把实例 {id} 从 {version} 解除挂载"),
        IsolateAction::List => unreachable!(),
    };
    if dry_run {
        if json {
            println!(
                "{}",
                json_str(&serde_json::json!({
                    "dry_run": true, "action": "isolate", "version": version,
                    "operation": action_desc, "installed": installed,
                }))
            );
        } else {
            println!("[dry-run] 将{}", action_desc);
            if !installed {
                println!("[dry-run] 警告：该版本未安装（实际执行会失败）");
            }
            println!("[dry-run] 未执行任何操作");
        }
        return 0;
    }
    if !installed {
        return info_fail(json, &format!("版本 {} 未安装", version));
    }

    let saved_by_service = matches!(
        &action,
        IsolateAction::Attach { .. } | IsolateAction::Detach { .. }
    );
    let result = match action {
        IsolateAction::Ensure => ctx
            .cfg
            .ensure_default_instance(&vid, &ctx.dirs.root)
            .map(|_| format!("{} 已开启数据隔离", version)),
        IsolateAction::Off => {
            ctx.cfg.detach_version(&vid);
            Ok(format!("{} 已解除全部实例挂载（实例本体保留）", version))
        }
        IsolateAction::Attach { id } => {
            let iid = match InstanceId::new(&id) {
                Ok(v) => v,
                Err(e) => return info_fail(json, &e),
            };
            instances::attach(&mut ctx.cfg, &ctx.mdir, &ctx.dirs.versions, &vid, &iid)
                .map(|_| format!("实例 {} 已挂载到 {}", iid, version))
        }
        IsolateAction::Detach { id } => {
            let iid = match InstanceId::new(&id) {
                Ok(v) => v,
                Err(e) => return info_fail(json, &e),
            };
            instances::detach(&mut ctx.cfg, &ctx.mdir, &vid, &iid)
                .map(|_| format!("实例 {} 已从 {} 解除挂载", iid, version))
        }
        IsolateAction::List => unreachable!(),
    };

    match result {
        Ok(msg) => {
            if !saved_by_service {
                if let Err(e) = ctx.cfg.save(&ctx.mdir) {
                    return info_fail(json, &format!("保存配置失败：{}", e));
                }
                crate::paths::regenerate_forward_script(&ctx.mdir, &ctx.cfg);
            }
            out_result(json, true, &msg);
            0
        }
        Err(e) => info_fail(json, &format!("操作失败：{}", e)),
    }
}

/// `import <文件>`：导入备份文件（export 生成的）里的配置。
/// `--dry-run` 只预览将改动的字段，不应用。
pub fn cmd_import(file: &str, dry_run: bool, json: bool) -> i32 {
    let mut ctx = load_ctx();
    let path = std::path::Path::new(file);

    // 预览
    let preview = match crate::backup::preview_import(path, &ctx.cfg, &ctx.dirs.versions) {
        Ok(p) => p,
        Err(e) => {
            out_result(json, false, &e);
            return 1;
        }
    };

    if dry_run {
        if json {
            println!("{}", json_str(&preview));
        } else {
            println!("[dry-run] 将应用以下改动：");
            if preview.changes.is_empty() {
                println!("  （无需改动）");
            } else {
                for c in &preview.changes {
                    println!("  · {}", c);
                }
            }
            if !preview.missing_versions.is_empty() {
                println!("[dry-run] 注意：以下版本本机未安装（仅恢复配置，需另行安装）：");
                for v in &preview.missing_versions {
                    println!("  · {}", v);
                }
            }
            println!("[dry-run] 未执行任何操作");
        }
        return 0;
    }

    // 应用
    match crate::backup::apply_import(path, &mut ctx.cfg) {
        Ok(applied) => {
            if let Err(e) = ctx.cfg.save(&ctx.mdir) {
                out_result(json, false, &format!("保存配置失败：{}", e));
                return 1;
            }
            crate::paths::regenerate_forward_script(&ctx.mdir, &ctx.cfg);
            let msg = if applied.is_empty() {
                "配置无变化".to_string()
            } else {
                format!("已应用：{}", applied.join("、"))
            };
            out_result(json, true, &msg);
            0
        }
        Err(e) => {
            out_result(json, false, &e);
            1
        }
    }
}

/// `run <版本> [--instance <id>]`：启动 dsh web（新控制台窗口 + 自动打开系统浏览器）。
/// 与 GUI 的「浏览器打开」行为一致：关掉控制台窗口即停止服务。
pub fn cmd_run(version: &str, instance: Option<&str>, json: bool) -> i32 {
    let ctx = load_ctx();
    let vdir = ctx.dirs.versions.join(version);
    if !vdir.join("node_modules").exists() {
        return info_fail(json, &format!("版本 {} 未安装", version));
    }
    let vid = match VersionId::new(version) {
        Ok(v) => v,
        Err(e) => return info_fail(json, &e),
    };
    let home = match instance {
        Some(raw) => {
            let id = match InstanceId::new(raw) {
                Ok(v) => v,
                Err(e) => return info_fail(json, &e),
            };
            if !ctx.cfg.instance_exists(&id) {
                return info_fail(json, &format!("实例 {} 不存在", id));
            }
            let mounted = ctx
                .cfg
                .version_instances
                .get(&vid)
                .map(|ids| ids.contains(&id))
                .unwrap_or(false);
            if !mounted {
                return info_fail(json, &format!("实例 {} 未挂载到 {}", id, version));
            }
            crate::paths::resolve_home_ref(&ctx.dirs, &HomeRef::Instance(id))
        }
        None => crate::paths::resolve_home(&ctx.cfg, &ctx.dirs, version),
    };

    // 端口：固定 3080；被占用则随机（CLI 无交互，直接随机）
    let port: u16 = if crate::launcher::port_in_use(3080) {
        0
    } else {
        3080
    };
    let (ok, msg) = crate::launcher::spawn_web_console_detached(
        &vdir,
        &home,
        &ctx.dirs.store,
        &ctx.dirs.cache,
        &ctx.dirs.state,
        port,
    );
    if ok {
        crate::storages_split::record_version_launch(&ctx.dirs.root, version);
        if json {
            println!(
                "{}",
                json_str(&serde_json::json!({
                    "ok": true, "version": version, "instance": instance,
                    "port": port, "home": home.to_string_lossy(),
                }))
            );
        } else {
            println!("{}", msg);
            println!("数据目录：{}", home.to_string_lossy());
            println!("（关闭弹出的控制台窗口即可停止服务）");
        }
        0
    } else {
        out_result(json, false, &msg);
        1
    }
}

/// `setup-runtime`：检测并下载缺失的便携运行时。
///
/// - `--dry-run`：只报告检测结果（缺什么），不下载
/// - 正常：下载缺失的便携 Node 到 `<root>/tools/node/`
pub fn cmd_setup_runtime(dry_run: bool, json: bool) -> i32 {
    let ctx = load_ctx();
    let root = &ctx.dirs.root;
    // v0.4.3：Linux 不再「仅系统包管理器」——AppImage 可把内置 Node+pnpm 包按需解压到 tools/。
    if !cfg!(windows) {
        let archive = crate::runtime::find_linux_runtime_archive().is_some();
        let extracted = crate::runtime::bundled_runtime_files_ready(root);
        if dry_run {
            if json {
                println!(
                    "{}",
                    json_str(&serde_json::json!({
                        "dry_run": true,
                        "supported": true,
                        "portable_supported": false,
                        "bundled_runtime_present": archive,
                        "bundled_runtime_extracted": extracted,
                    }))
                );
            } else if extracted {
                println!("内置运行时已解压到 {}", root.join("tools").display());
            } else if archive {
                println!("检测到内置运行时包（将在 setup-runtime / 首次安装时解压）");
            } else {
                println!("未找到内置运行时包；请用系统包管理器安装 Node.js 与 pnpm");
            }
            return if extracted || archive { 0 } else { 1 };
        }
        let msg = match crate::runtime::ensure_bundled_runtime(root) {
            Ok(_) if crate::runtime::bundled_runtime_files_ready(root) => {
                let m = format!("内置运行时已就绪：{}", root.join("tools").display());
                if json {
                    println!(
                        "{}",
                        json_str(&serde_json::json!({
                            "supported": true,
                            "portable_supported": false,
                            "bundled_runtime": true,
                            "message": m,
                        }))
                    );
                } else {
                    println!("{}", m);
                }
                return 0;
            }
            Ok(_) => {
                "未找到内置运行时包；请用系统包管理器安装 Node.js 与 pnpm（Linux：apt/dnf 等）"
                    .to_string()
            }
            Err(e) => format!("解压内置运行时失败：{}", e),
        };
        if json {
            println!(
                "{}",
                json_str(&serde_json::json!({
                    "supported": false,
                    "portable_supported": false,
                    "error": msg,
                }))
            );
        } else {
            eprintln!("{}", msg);
        }
        return 1;
    }
    let sys_node = crate::runtime::system_node_ok();
    let bun_node = crate::runtime::bundled_node_ok(root);
    let sys_pnpm = crate::runtime::system_pnpm_ok();
    let bun_pnpm = crate::runtime::bundled_pnpm_ok(root);

    if dry_run {
        if json {
            println!(
                "{}",
                json_str(&serde_json::json!({
                    "dry_run": true,
                    "system_node_ok": sys_node,
                    "bundled_node_ok": bun_node,
                    "system_pnpm_ok": sys_pnpm,
                    "bundled_pnpm_ok": bun_pnpm,
                    "need_node": !sys_node && !bun_node,
                    "need_pnpm": !sys_pnpm && !bun_pnpm,
                }))
            );
        } else {
            println!("[预览] 运行时检测：");
            println!("  系统 Node：{}", if sys_node { "可用" } else { "不可用" });
            println!("  便携 Node：{}", if bun_node { "已就绪" } else { "缺失" });
            println!("  系统 pnpm：{}", if sys_pnpm { "可用" } else { "不可用" });
            println!("  便携 pnpm：{}", if bun_pnpm { "已就绪" } else { "缺失" });
            if !sys_node && !bun_node {
                println!("  → 将下载便携 Node（约 30MB）");
            } else {
                println!("  → 无需下载 Node");
            }
            if !sys_pnpm && !bun_pnpm {
                println!("  → 将下载便携 pnpm（约 22MB）");
            } else {
                println!("  → 无需下载 pnpm");
            }
        }
        return 0;
    }

    // Node：系统有就跳过；否则下便携版
    let mut node_ok = sys_node || bun_node;
    let mut node_msg = if sys_node {
        "系统 Node 可用".to_string()
    } else if bun_node {
        "便携 Node 已就绪".to_string()
    } else {
        String::new()
    };
    if !sys_node && !bun_node {
        if !json {
            eprintln!("正在下载便携 Node（约 30MB）…");
        }
        let on_prog = runtime_progress_cb(json);
        match crate::runtime::install_bundled_node(root, &on_prog) {
            Ok(dir) => {
                node_ok = true;
                node_msg = format!("已安装便携 Node：{}", dir.to_string_lossy());
            }
            Err(e) => {
                node_msg = format!("下载便携 Node 失败：{}", e);
            }
        }
    }

    // pnpm：系统有就跳过；否则下便携独立版
    let mut pnpm_ok = sys_pnpm || bun_pnpm;
    let mut pnpm_msg = if sys_pnpm {
        "系统 pnpm 可用".to_string()
    } else if bun_pnpm {
        "便携 pnpm 已就绪".to_string()
    } else {
        String::new()
    };
    if !sys_pnpm && !bun_pnpm {
        if !json {
            eprintln!("正在下载便携 pnpm（约 22MB）…");
        }
        let on_prog = runtime_progress_cb(json);
        match crate::runtime::install_bundled_pnpm(root, &on_prog) {
            Ok(dir) => {
                pnpm_ok = true;
                pnpm_msg = format!("已安装便携 pnpm：{}", dir.to_string_lossy());
            }
            Err(e) => {
                pnpm_msg = format!("下载便携 pnpm 失败：{}", e);
            }
        }
    }

    if !json {
        eprintln!();
    }
    let ok = node_ok && pnpm_ok;
    if json {
        println!(
            "{}",
            json_str(&serde_json::json!({
                "ok": ok,
                "node": node_msg,
                "pnpm": pnpm_msg,
            }))
        );
    } else {
        println!("{}", node_msg);
        println!("{}", pnpm_msg);
    }
    if ok {
        0
    } else {
        1
    }
}

/// `update`：检查并执行自动更新。
///
/// - `--dry-run`：只检查是否有新版，不下载
/// - 正常：下载 → 校验 → 进程内替换 → 安排延迟重启
pub fn cmd_update(dry_run: bool, json: bool) -> i32 {
    let info = crate::updater::check();
    if !info.has_update {
        if let Some(err) = &info.error {
            if json {
                println!(
                    "{}",
                    json_str(&serde_json::json!({
                        "has_update": false,
                        "current": info.current,
                        "error": err,
                    }))
                );
            } else {
                eprintln!("检查更新失败：{}", err);
            }
            return 1;
        }
        if json {
            println!(
                "{}",
                json_str(&serde_json::json!({
                    "has_update": false, "current": info.current, "latest": info.latest,
                }))
            );
        } else {
            println!("已是最新版本（{}）", info.current);
        }
        return 0;
    }
    let latest = info.latest.clone().unwrap_or_default();
    if dry_run {
        if json {
            println!(
                "{}",
                json_str(&serde_json::json!({
                    "has_update": true, "current": info.current, "latest": latest,
                    "download_url": info.download_url, "sha256": info.sha256, "dry_run": true,
                }))
            );
        } else {
            println!("发现新版本 {}（当前 {}）", latest, info.current);
            println!("运行不带 --dry-run 的 update 即可下载并更新");
        }
        return 0;
    }
    let Some(url) = info.download_url.clone() else {
        out_result(json, false, "未找到下载地址（Release 资产缺失）");
        return 1;
    };
    if !json {
        eprintln!("正在下载 v{} …", latest);
    }
    let new_exe = match crate::updater::download_and_verify(&url, info.sha256.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            out_result(json, false, &format!("下载或校验失败：{}", e));
            return 1;
        }
    };
    let target = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            out_result(json, false, &format!("无法定位当前程序：{}", e));
            return 1;
        }
    };
    if let Err(e) = crate::updater::install_replace(&new_exe, &target) {
        out_result(json, false, &format!("替换失败：{}", e));
        return 1;
    }
    match crate::updater::spawn_relaunch_after_exit(&target) {
        Ok(_) => {
            out_result(
                json,
                true,
                &format!("更新已安装（v{}），管理器将退出并自动重启", latest),
            );
            0
        }
        Err(e) => {
            out_result(
                json,
                false,
                &format!("新版本已替换，但安排自动重启失败：{}；请手动重新打开", e),
            );
            1
        }
    }
}
