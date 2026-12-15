//! 修复意图（S-4）：安全模式里选的动作不立即执行，而是写 `<root>/state/safe-repair.json`，
//! 由**下一次启动的最前面**执行——此时主窗口的 WebView2 数据、日志、config.json 都已释放。
//!
//! 安全约束：
//! - 只处理白名单动作与已知目录名；路径由数据根派生，不接受用户任意路径；
//! - 一律 rename/移动到 `trash/safe-reset-<ts>/`，不直接删除；失败保留原目录并报告；
//! - 不碰官方 `~/.dsh`、不碰 `assets/`、不碰未知文件、不碰 exe；
//! - 意图执行前先读入内存并删除意图文件，保证同一动作不会重复执行。

use crate::config::{Config, Dirs};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 当前支持的修复动作。
pub const ACTIONS: [&str; 3] = ["reset_config", "reset_webview", "init_workspace"];

/// 与 tauri.conf.json 的 identifier 保持一致（主窗口 WebView2 数据目录名）。
#[cfg(windows)]
const APP_IDENTIFIER: &str = "io.github.K1-lihongrong.dsh-multiver";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepairIntent {
    pub action: String,
    pub requested_at: u64,
    pub root: String,
}

pub fn intent_path(root: &Path) -> PathBuf {
    root.join("state").join("safe-repair.json")
}

/// 写入修复意图；返回给用户的提示文案。
pub fn write_intent(root: &Path, action: &str) -> Result<(), String> {
    if !ACTIONS.contains(&action) {
        return Err(format!("未知的修复动作：{action}"));
    }
    let path = intent_path(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建 state 目录失败：{e}"))?;
    }
    let intent = RepairIntent {
        action: action.to_string(),
        requested_at: crate::logging::now_secs(),
        root: root.to_string_lossy().to_string(),
    };
    let text = serde_json::to_string_pretty(&intent).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("写入修复意图失败：{e}"))
}

/// 启动最前面调用；返回执行说明（供日志/日志面板）。无意图时返回 None。
pub fn apply_pending(manager_dir: &Path) -> Option<String> {
    let root = Config::load(manager_dir).resolve_root(manager_dir);
    let path = intent_path(&root);
    let text = std::fs::read_to_string(&path).ok()?;
    // 先读入内存 + 删除意图文件：执行失败也不在下次启动重复执行（幂等由调用方保证）
    let _ = std::fs::remove_file(&path);

    let intent: RepairIntent = match serde_json::from_str(&text) {
        Ok(i) => i,
        Err(e) => return Some(format!("修复意图解析失败，已忽略：{e}")),
    };
    if !same_path(Path::new(&intent.root), &root) {
        return Some(format!(
            "修复意图的数据根与当前不一致，已忽略：{}",
            intent.root
        ));
    }

    let result = match intent.action.as_str() {
        "reset_config" => reset_config(manager_dir),
        "reset_webview" => reset_webview(&root, manager_webview_dir().as_deref()),
        "init_workspace" => init_workspace(&root, manager_dir),
        other => Err(format!("未知修复动作：{other}")),
    };
    Some(match result {
        Ok(msg) => msg,
        Err(e) => format!("修复动作「{}」失败：{}", intent.action, e),
    })
}

/// 重置配置：config.json 与 .broken-* 移到 backup/，写回默认配置。
pub fn reset_config(manager_dir: &Path) -> Result<String, String> {
    let backup = manager_dir.join("backup");
    std::fs::create_dir_all(&backup).map_err(|e| format!("创建 backup 失败：{e}"))?;
    let ts = crate::logging::stamp_compact(crate::logging::now_secs());
    let broken_prefix = format!("{}.broken-", Config::FILE_NAME);
    let mut moved = 0u32;
    if let Ok(rd) = std::fs::read_dir(manager_dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == Config::FILE_NAME || name.starts_with(&broken_prefix) {
                let dest = backup.join(format!("{name}.{ts}"));
                std::fs::rename(entry.path(), &dest)
                    .map_err(|e| format!("备份 {name} 失败：{e}"))?;
                moved += 1;
            }
        }
    }
    Config::default()
        .save(manager_dir)
        .map_err(|e| format!("写回默认配置失败：{e}"))?;
    Ok(format!(
        "已重置配置（备份 {moved} 个文件到 {}）",
        backup.display()
    ))
}

/// 重置 WebView2 数据：管理器主窗口数据目录 + `<root>/webview` 移到 trash。
pub fn reset_webview(root: &Path, manager_webview: Option<&Path>) -> Result<String, String> {
    let trash = fresh_trash(root)?;
    let mut moved: Vec<&str> = Vec::new();
    if move_entry(&root.join("webview"), &trash, "webview")? {
        moved.push("webview");
    }
    if let Some(dir) = manager_webview {
        if dir.exists() && move_entry(dir, &trash, "manager-webview")? {
            moved.push("manager-webview");
        }
    }
    if moved.is_empty() {
        Ok("没有需要清理的 WebView2 数据".to_string())
    } else {
        Ok(format!(
            "WebView2 数据已移入 {}：{}",
            trash.display(),
            moved.join("、")
        ))
    }
}

/// 初始化工作环境：已知目录与 config.json 移入 trash，重建默认目录与默认配置。
pub fn init_workspace(root: &Path, manager_dir: &Path) -> Result<String, String> {
    let trash = fresh_trash(root)?;
    const KNOWN: [&str; 8] = [
        "versions", "home", "homes", "store", "cache", "state", "webview", "logs",
    ];
    let mut moved: Vec<String> = Vec::new();
    for name in KNOWN {
        if move_entry(&root.join(name), &trash, name)? {
            moved.push(name.to_string());
        }
    }
    if move_entry(
        &manager_dir.join(Config::FILE_NAME),
        &trash,
        Config::FILE_NAME,
    )? {
        moved.push(Config::FILE_NAME.to_string());
    }
    let dirs = Dirs::new(root.to_path_buf());
    dirs.ensure()
        .map_err(|e| format!("重建默认目录失败：{e}"))?;
    Config::default()
        .save(manager_dir)
        .map_err(|e| format!("写回默认配置失败：{e}"))?;
    Ok(format!(
        "已初始化工作环境（移到 {}）：{}",
        trash.display(),
        if moved.is_empty() {
            "无旧数据".to_string()
        } else {
            moved.join("、")
        }
    ))
}

/// 管理器主窗口的 WebView2 数据目录（Tauri/Wry 默认：%LOCALAPPDATA%\<identifier>\EBWebView）。
pub fn manager_webview_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let base = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(base).join(APP_IDENTIFIER).join("EBWebView"))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn fresh_trash(root: &Path) -> Result<PathBuf, String> {
    let ts = crate::logging::stamp_compact(crate::logging::now_secs());
    let base = root.join("trash").join(format!("safe-reset-{ts}"));
    let mut dest = base.clone();
    let mut i = 1u32;
    while dest.exists() {
        dest = PathBuf::from(format!("{}-{i}", base.display()));
        i += 1;
    }
    std::fs::create_dir_all(&dest).map_err(|e| format!("创建回收目录失败：{e}"))?;
    Ok(dest)
}

/// 把 src 移到 dest_dir/name；跨卷时退化为「递归复制 + 删除源」。
fn move_entry(src: &Path, dest_dir: &Path, name: &str) -> Result<bool, String> {
    if !src.exists() {
        return Ok(false);
    }
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("创建回收目录失败：{e}"))?;
    let dest = dest_dir.join(name);
    if std::fs::rename(src, &dest).is_ok() {
        return Ok(true);
    }
    copy_tree(src, &dest)?;
    if src.is_dir() {
        std::fs::remove_dir_all(src)
            .map_err(|e| format!("删除旧目录 {} 失败：{e}", src.display()))?;
    } else {
        std::fs::remove_file(src).map_err(|e| format!("删除旧文件 {} 失败：{e}", src.display()))?;
    }
    Ok(true)
}

fn copy_tree(src: &Path, dest: &Path) -> Result<(), String> {
    if src.is_dir() {
        std::fs::create_dir_all(dest).map_err(|e| format!("创建 {} 失败：{e}", dest.display()))?;
        let rd = std::fs::read_dir(src).map_err(|e| format!("读取 {} 失败：{e}", src.display()))?;
        for entry in rd.flatten() {
            copy_tree(&entry.path(), &dest.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建 {} 失败：{e}", parent.display()))?;
        }
        std::fs::copy(src, dest)
            .map(|_| ())
            .map_err(|e| format!("复制 {} 失败：{e}", src.display()))
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    let (ca, cb) = (a.canonicalize().ok(), b.canonicalize().ok());
    match (ca, cb) {
        (Some(x), Some(y)) => x == y,
        _ => {
            let na = a
                .to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_string();
            let nb = b
                .to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_string();
            #[cfg(windows)]
            {
                na.eq_ignore_ascii_case(&nb)
            }
            #[cfg(not(windows))]
            {
                na == nb
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "dsh-safe-repair-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_intent_rejects_unknown_action() {
        let root = tmp("unknown");
        assert!(write_intent(&root, "rm -rf").is_err());
        assert!(!intent_path(&root).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_pending_ignores_mismatched_root() {
        let root = tmp("mismatch");
        let intent = RepairIntent {
            action: "reset_config".into(),
            requested_at: 0,
            root: root.join("other").to_string_lossy().to_string(),
        };
        std::fs::create_dir_all(intent_path(&root).parent().unwrap()).unwrap();
        std::fs::write(intent_path(&root), serde_json::to_string(&intent).unwrap()).unwrap();
        let msg = apply_pending(&root).unwrap();
        assert!(msg.contains("不一致"), "{msg}");
        assert!(!intent_path(&root).exists(), "意图文件应被消费");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reset_config_backs_up_broken_and_writes_default() {
        let root = tmp("reset-config");
        std::fs::write(root.join(Config::FILE_NAME), b"not json").unwrap();
        std::fs::write(root.join("config.json.broken-20260101"), b"old").unwrap();
        let msg = reset_config(&root).unwrap();
        assert!(msg.contains("备份 2 个文件"), "{msg}");
        let cfg = Config::load(&root);
        assert!(cfg.root_dir.is_none());
        let backups: Vec<_> = std::fs::read_dir(root.join("backup"))
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(backups.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn init_workspace_moves_known_and_keeps_unknown() {
        let root = tmp("init");
        let manager = root.clone();
        std::fs::create_dir_all(root.join("versions").join("v1")).unwrap();
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("assets").join("keep.txt"), b"keep").unwrap();
        std::fs::write(root.join("random.txt"), b"keep me").unwrap();
        std::fs::write(root.join(Config::FILE_NAME), b"{}").unwrap();

        let msg = init_workspace(&root, &manager).unwrap();
        assert!(msg.contains("versions"), "{msg}");
        assert!(root.join("versions").exists(), "应重建 versions");
        assert!(!root.join("versions").join("v1").exists());
        assert!(
            root.join("assets").join("keep.txt").exists(),
            "assets 不得动"
        );
        assert!(root.join("random.txt").exists(), "未知文件不得动");
        assert!(Config::load(&root).root_dir.is_none(), "应写回默认配置");
        let trash: Vec<_> = std::fs::read_dir(root.join("trash"))
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(trash.len(), 1, "应有一个 safe-reset 目录");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reset_webview_moves_manager_dir_across_volumes() {
        let root = tmp("reset-webview");
        std::fs::create_dir_all(root.join("webview").join("v1").join("_shared")).unwrap();
        let manager_wv = tmp("manager-wv").join("EBWebView");
        std::fs::create_dir_all(manager_wv.join("Default")).unwrap();
        std::fs::write(manager_wv.join("Default").join("x"), b"x").unwrap();

        let msg = reset_webview(&root, Some(&manager_wv)).unwrap();
        assert!(msg.contains("manager-webview"), "{msg}");
        assert!(!root.join("webview").exists());
        assert!(!manager_wv.exists());
        let trash = std::fs::read_dir(root.join("trash"))
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .next()
            .unwrap();
        assert!(trash.join("webview").exists());
        assert!(trash
            .join("manager-webview")
            .join("Default")
            .join("x")
            .exists());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(manager_wv.parent().unwrap());
    }
    /// P2：便携场景 root == exe 所在目录：安全模式初始化/重置不得碰 exe，
    /// trash 与重建目录都在同一数据根内完成。
    #[test]
    fn portable_root_equals_exe_dir_keeps_exe_and_uses_root_trash() {
        let root = tmp("portable");
        let manager = root.clone();
        std::fs::write(root.join("dsh-multiver.exe"), b"exe-bytes").unwrap();
        std::fs::create_dir_all(root.join("versions").join("v1")).unwrap();
        std::fs::create_dir_all(root.join("webview").join("v1").join("_shared")).unwrap();
        std::fs::write(root.join(Config::FILE_NAME), b"{}").unwrap();

        write_intent(&root, "init_workspace").unwrap();
        let msg = apply_pending(&manager).unwrap();
        assert!(msg.contains("初始化工作环境"), "{msg}");
        assert!(root.join("dsh-multiver.exe").exists(), "exe 不得被移走");
        assert_eq!(
            std::fs::read(root.join("dsh-multiver.exe")).unwrap(),
            b"exe-bytes"
        );
        assert!(root.join("versions").exists(), "应重建 versions");
        assert!(!root.join("versions").join("v1").exists());
        let trash = root.join("trash");
        assert!(trash.is_dir(), "回收目录应在 root/trash 内");
        let entries: Vec<_> = std::fs::read_dir(&trash)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(entries.len(), 1, "应有一个 safe-reset 目录");
        let safe_reset = entries[0].path();
        assert!(safe_reset.join("versions").join("v1").exists());
        assert!(safe_reset
            .join("webview")
            .join("v1")
            .join("_shared")
            .exists());
        assert!(!safe_reset.join("dsh-multiver.exe").exists());

        // reset_webview 同样只动 webview，不碰 exe
        std::fs::create_dir_all(root.join("webview").join("v2").join("_shared")).unwrap();
        write_intent(&root, "reset_webview").unwrap();
        apply_pending(&manager).unwrap();
        assert!(root.join("dsh-multiver.exe").exists());
        assert!(!root.join("webview").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
