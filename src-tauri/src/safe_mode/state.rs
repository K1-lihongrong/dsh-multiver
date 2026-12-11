//! 启动失败计数（S-1）：连续 3 次非正常退出后，第 4 次自动进入安全模式。
//!
//! 状态文件：`<root>/state/startup.json`。
//! 语义：
//! - 每次 GUI 启动前 `begin()`：上次若未正常退出（clean_exit=false）则失败计数 +1，
//!   否则从 0 开始；本次启动先按「未正常退出」落盘，正常退出或前端 app_ready 后清零。
//! - 连续 3 次非正常退出 → 第 4 次启动 `begin()` 返回 auto=true。
//!
//! 为什么把强杀也算一次：连续三次黑屏/崩溃后，用户需要的是修复入口，不是第四次黑屏。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 连续失败达到该次数后自动进入安全模式。
pub const MAX_CONSECUTIVE_FAILURES: u32 = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartupState {
    #[serde(default)]
    pub consecutive_failures: u32,
    #[serde(default = "default_clean_exit")]
    pub clean_exit: bool,
}

fn default_clean_exit() -> bool {
    true
}

impl Default for StartupState {
    fn default() -> Self {
        Self {
            consecutive_failures: 0,
            clean_exit: true,
        }
    }
}

pub fn path(root: &Path) -> PathBuf {
    root.join("state").join("startup.json")
}

/// 读取状态；文件缺失或损坏都按「干净启动」处理（首次启动的正常路径）。
pub fn load(root: &Path) -> StartupState {
    std::fs::read_to_string(path(root))
        .ok()
        .and_then(|text| serde_json::from_str::<StartupState>(&text).ok())
        .unwrap_or_default()
}

fn save(root: &Path, state: &StartupState) -> Result<(), String> {
    let p = path(root);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    std::fs::write(&p, text).map_err(|e| e.to_string())
}

/// GUI 启动时调用：返回（本次失败计数，是否应自动进入安全模式）。
pub fn begin(root: &Path) -> (u32, bool) {
    let prev = load(root);
    let failures = if prev.clean_exit {
        0
    } else {
        prev.consecutive_failures.saturating_add(1)
    };
    let _ = save(
        root,
        &StartupState {
            consecutive_failures: failures,
            clean_exit: false,
        },
    );
    (failures, failures >= MAX_CONSECUTIVE_FAILURES)
}

/// 前端首屏完成（app_ready）后清零：界面能起来，之前的失败不再累计。
pub fn mark_ready(root: &Path) {
    let prev = load(root);
    if prev.consecutive_failures != 0 {
        let _ = save(
            root,
            &StartupState {
                consecutive_failures: 0,
                clean_exit: false,
            },
        );
    }
}

/// 正常退出时调用：标记干净退出并清零。
pub fn mark_clean_exit(root: &Path) {
    let _ = save(root, &StartupState::default());
}

/// 用户点「继续正常启动」：清空计数与安全模式状态。
pub fn clear(root: &Path) {
    mark_clean_exit(root);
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
            "dsh-safe-state-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn three_abnormal_exits_then_auto_safe_mode() {
        let root = tmp("auto");
        // 第 1 次启动：干净历史 → 0 次失败，不自动进入
        assert_eq!(begin(&root), (0, false));
        // 连续 3 次非正常退出后的第 4 次启动才进入
        assert_eq!(begin(&root), (1, false));
        assert_eq!(begin(&root), (2, false));
        assert_eq!(begin(&root), (3, true));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clean_exit_resets_counter() {
        let root = tmp("clean");
        begin(&root);
        begin(&root);
        mark_clean_exit(&root);
        assert_eq!(begin(&root), (0, false));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn app_ready_clears_counter() {
        let root = tmp("ready");
        begin(&root);
        begin(&root);
        mark_ready(&root);
        // app_ready 后失败计数清零；本次仍是「运行中」，下次启动只 +1
        assert_eq!(begin(&root), (1, false));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clear_after_safe_mode_prevents_reentry() {
        let root = tmp("clear");
        for _ in 0..4 {
            begin(&root);
        }
        clear(&root);
        assert_eq!(begin(&root), (0, false));
        let _ = std::fs::remove_dir_all(&root);
    }
}
