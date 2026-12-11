//! 安全模式（v0.4.1 S-1 ~ S-5，GAP-024）。
//!
//! 定位：主界面起不来时的最后入口，不是日常错误提示，也不替代数据根横幅。
//! 原则：能诊断、能备份、能重置、能告诉用户最后怎么重装；不静默删数据、
//! 不自动修 ACL、不自动搬 exe。
//!
//! 子模块：
//! - `state`：启动失败计数（连续 3 次非正常退出后自动进入安全模式）
//! - `repair`：修复意图写入 + 下次启动前执行（reset_config / reset_webview / init_workspace）
//! - `diagnose`：诊断信息收集、脱敏、诊断包导出
//! - `window`：独立安全模式窗口（静态页 + 独立 WebView2 数据目录）
//!
//! 设计依据：docs/后续版本路线图.md §10.6、docs/交互设计约定.md §2.15。

pub mod diagnose;
pub mod repair;
pub mod state;
pub mod window;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// 本次进程的安全模式状态（AppCtx 内共享）。
///
/// `active` 一旦为 true，主窗口不创建；`app_ready` 供白屏看门狗查询。
#[derive(Clone, Default)]
pub struct SafeModeCtx {
    active: Arc<AtomicBool>,
    manual: Arc<AtomicBool>,
    reason: Arc<std::sync::Mutex<Option<String>>>,
    config_broken: Arc<AtomicBool>,
    app_ready: Arc<AtomicBool>,
    main_window_requested: Arc<AtomicBool>,
}

impl SafeModeCtx {
    pub fn new(active: bool, manual: bool, reason: Option<String>, config_broken: bool) -> Self {
        Self {
            active: Arc::new(AtomicBool::new(active)),
            manual: Arc::new(AtomicBool::new(manual)),
            reason: Arc::new(std::sync::Mutex::new(reason)),
            config_broken: Arc::new(AtomicBool::new(config_broken)),
            app_ready: Arc::new(AtomicBool::new(false)),
            main_window_requested: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn manual(&self) -> bool {
        self.manual.load(Ordering::Relaxed)
    }

    pub fn config_broken(&self) -> bool {
        self.config_broken.load(Ordering::Relaxed)
    }

    pub fn reason(&self) -> Option<String> {
        self.reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_reason(&self, reason: impl Into<String>) {
        *self.reason.lock().unwrap_or_else(|e| e.into_inner()) = Some(reason.into());
    }

    /// 进入安全模式（白屏看门狗 / 单实例 --safe-mode 转发时调用）。
    pub fn enter(&self, reason: impl Into<String>) {
        self.set_reason(reason);
        self.active.store(true, Ordering::Relaxed);
    }

    /// 离开安全模式（「继续正常启动」成功后调用）：后续单实例回调不再优先打开兜底窗口。
    pub fn leave(&self) {
        self.active.store(false, Ordering::Relaxed);
    }

    pub fn mark_app_ready(&self) {
        self.app_ready.store(true, Ordering::Relaxed);
    }

    pub fn is_app_ready(&self) -> bool {
        self.app_ready.load(Ordering::Relaxed)
    }

    /// 「继续正常启动」后置位：主窗口已被请求创建，看门狗不应再次触发。
    pub fn mark_main_window_requested(&self) {
        self.main_window_requested.store(true, Ordering::Relaxed);
    }

    pub fn main_window_requested(&self) -> bool {
        self.main_window_requested.load(Ordering::Relaxed)
    }
}
