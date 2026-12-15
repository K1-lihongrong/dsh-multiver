//! H6（v0.4.2）：各 home 的会话数 / 最近会话时间 / 占用归因（轻量可观测）。
//!
//! 只读 `sessions/` 目录元数据（条数与修改时间），**不解析任何会话消息内容**；
//! 占用复用现有 `versions::dir_size` 扫描。按需触发 + 进程内 TTL 缓存，不新增常驻扫描。
use crate::config::Config;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const CACHE_TTL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct HomeUsage {
    /// shared / official / instance
    pub kind: String,
    pub id: String,
    pub name: String,
    pub path: String,
    pub present: bool,
    /// sessions/ 下的会话数（只数目录项，不读内容）。
    pub sessions: u64,
    /// 最近会话时间（unix 秒，取会话目录/文件元数据的修改时间）。
    pub latest_session_at: Option<u64>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct UsageAttribution {
    pub versions_bytes: u64,
    pub homes_bytes: u64,
    pub store_bytes: u64,
    pub webview_bytes: u64,
    pub shared_home_bytes: u64,
    pub official_home_bytes: u64,
    pub backup_bytes: u64,
    pub modpacks_bytes: u64,
    pub trash_bytes: u64,
    /// 逻辑大小合计（硬链接可能在多个目录被重复计入，不等于物理磁盘占用）。
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct HomeObservability {
    pub homes: Vec<HomeUsage>,
    pub usage: UsageAttribution,
    pub scanned_at: u64,
    /// 命中缓存时为 true（不重新扫描磁盘）。
    pub cached: bool,
}

struct Cached {
    key: String,
    at: Instant,
    data: HomeObservability,
}

static CACHE: OnceLock<Mutex<Option<Cached>>> = OnceLock::new();

fn to_unix(t: std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn looks_like_session(name: &str) -> bool {
    if name.starts_with("session-") {
        return true;
    }
    // UUID：8-4-4-4-12
    let parts: Vec<&str> = name.split('-').collect();
    parts.len() == 5
        && parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && name.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

fn meta_time(path: &Path) -> Option<u64> {
    let m = std::fs::metadata(path).ok()?;
    m.modified().ok().or_else(|| m.created().ok()).map(to_unix)
}

/// 只读 sessions/ 目录元数据：统计会话数与最近时间，不打开任何会话文件。
///
/// DSH 实际布局：`sessions/<工作区编码>/<会话目录>`；也兼容旧布局 `sessions/<会话目录>`。
pub fn scan_sessions(home: &Path) -> (u64, Option<u64>) {
    let dir = home.join("sessions");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return (0, None);
    };
    let mut count = 0u64;
    let mut latest: Option<u64> = None;
    let mut bump = |t: Option<u64>| {
        if let Some(t) = t {
            latest = Some(latest.map(|x| x.max(t)).unwrap_or(t));
        }
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = e.path();
        let Ok(ft) = e.file_type() else {
            continue;
        };
        if ft.is_dir() && !looks_like_session(&name) {
            // 工作区编码目录：其下每个非隐藏条目视为一个会话
            if let Ok(children) = std::fs::read_dir(&path) {
                for c in children.flatten() {
                    let cn = c.file_name().to_string_lossy().to_string();
                    if cn.starts_with('.') {
                        continue;
                    }
                    count += 1;
                    bump(meta_time(&c.path()));
                }
            }
        } else {
            count += 1;
            bump(meta_time(&path));
        }
    }
    (count, latest)
}

fn fingerprint(root: &Path, cfg: &Config, official: Option<&Path>) -> String {
    let mut s = format!(
        "{}|{}|{:?}|",
        root.display(),
        cfg.use_official_dsh_home,
        official.map(|p| p.display().to_string())
    );
    for inst in &cfg.instances {
        s.push_str(&format!("{}:{};", inst.id, inst.name));
    }
    s
}

/// 实际扫描（不读写会话内容）。
pub fn scan(root: &Path, cfg: &Config) -> HomeObservability {
    let official = crate::paths::official_dsh_home();
    let mut homes: Vec<HomeUsage> = Vec::new();
    let shared = root.join("home");
    homes.push(HomeUsage {
        kind: "shared".into(),
        id: "shared".into(),
        name: "共享 home".into(),
        path: shared.display().to_string(),
        present: shared.is_dir(),
        sessions: 0,
        latest_session_at: None,
        size_bytes: 0,
    });
    if let Some(off) = official.as_ref() {
        homes.push(HomeUsage {
            kind: "official".into(),
            id: "official".into(),
            name: "官方 ~/.dsh".into(),
            path: off.display().to_string(),
            present: off.is_dir(),
            sessions: 0,
            latest_session_at: None,
            size_bytes: 0,
        });
    }
    for inst in &cfg.instances {
        let path = root.join("homes").join(inst.id.as_str());
        homes.push(HomeUsage {
            kind: "instance".into(),
            id: inst.id.to_string(),
            name: inst.name.clone(),
            present: path.is_dir(),
            path: path.display().to_string(),
            sessions: 0,
            latest_session_at: None,
            size_bytes: 0,
        });
    }
    let mut homes_bytes = 0u64;
    let mut official_home_bytes = 0u64;
    for h in &mut homes {
        let p = PathBuf::from(&h.path);
        if !h.present {
            continue;
        }
        let (count, latest) = scan_sessions(&p);
        h.sessions = count;
        h.latest_session_at = latest;
        h.size_bytes = crate::versions::dir_size(&p);
        if h.kind == "instance" {
            homes_bytes = homes_bytes.saturating_add(h.size_bytes);
        } else if h.kind == "official" {
            official_home_bytes = official_home_bytes.saturating_add(h.size_bytes);
        }
    }
    let versions_bytes = crate::versions::dir_size(&root.join("versions"));
    let store_bytes = crate::versions::dir_size(&root.join("store"));
    let webview_bytes = crate::versions::dir_size(&root.join("webview"));
    let shared_home_bytes = crate::versions::dir_size(&root.join("home"));
    let trash_bytes = crate::versions::dir_size(&root.join("trash"));
    let backup_bytes = crate::versions::dir_size(&root.join("backup"));
    let modpacks_bytes = crate::versions::dir_size(&root.join("modpacks"));
    // 逻辑大小：versions/store 存在硬链接，合计可能高于实际磁盘占用。
    let total_bytes = versions_bytes
        .saturating_add(homes_bytes)
        .saturating_add(store_bytes)
        .saturating_add(webview_bytes)
        .saturating_add(shared_home_bytes)
        .saturating_add(official_home_bytes)
        .saturating_add(backup_bytes)
        .saturating_add(modpacks_bytes)
        .saturating_add(trash_bytes);
    HomeObservability {
        homes,
        usage: UsageAttribution {
            versions_bytes,
            homes_bytes,
            store_bytes,
            webview_bytes,
            shared_home_bytes,
            official_home_bytes,
            backup_bytes,
            modpacks_bytes,
            trash_bytes,
            total_bytes,
        },
        scanned_at: crate::logging::now_secs(),
        cached: false,
    }
}

/// 按需扫描 + 进程内 60 秒缓存；配置/实例列表变化时自动失效。
pub fn scan_cached(root: &Path, cfg: &Config, force: bool) -> HomeObservability {
    let official = crate::paths::official_dsh_home();
    let key = fingerprint(root, cfg, official.as_deref());
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if !force {
        if let Ok(guard) = cache.lock() {
            if let Some(c) = guard.as_ref() {
                if c.key == key && c.at.elapsed() < CACHE_TTL {
                    let mut hit = c.data.clone();
                    hit.cached = true;
                    return hit;
                }
            }
        }
    }
    let data = scan(root, cfg);
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(Cached {
            key,
            at: Instant::now(),
            data: data.clone(),
        });
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let d = std::env::temp_dir().join(format!(
            "dsh-observability-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn counts_sessions_in_workspace_layout_without_reading_content() {
        let base = tmp("sessions");
        let home = base.join("home");
        let ws = home.join("sessions").join("--E-workspace--");
        std::fs::create_dir_all(ws.join("session-aaa")).unwrap();
        std::fs::create_dir_all(ws.join("session-bbb")).unwrap();
        std::fs::write(ws.join("session-aaa").join("messages.jsonl"), b"secret").unwrap();
        // 旧布局：sessions 下直接是会话目录
        std::fs::create_dir_all(
            home.join("sessions")
                .join("0b6f2c1a-1111-2222-3333-444444444444"),
        )
        .unwrap();
        let (count, latest) = scan_sessions(&home);
        assert_eq!(count, 3);
        assert!(latest.is_some());
        // 没有 sessions 目录 → 0 会话
        assert_eq!(scan_sessions(&base.join("nope")), (0, None));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn scan_reports_each_home_and_usage_attribution() {
        let root = tmp("scan");
        let mut cfg = Config::default();
        let i1 = cfg.create_instance("A", 0).unwrap();
        let i2 = cfg.create_instance("B", 0).unwrap();
        for id in [&i1, &i2] {
            let home = root.join("homes").join(id.as_str());
            std::fs::create_dir_all(home.join("sessions").join("--ws--").join("session-x"))
                .unwrap();
            std::fs::write(
                home.join("sessions/--ws--/session-x/data.jsonl"),
                vec![0u8; 1024],
            )
            .unwrap();
        }
        std::fs::create_dir_all(root.join("versions/v1/node_modules")).unwrap();
        std::fs::write(root.join("versions/v1/file.bin"), vec![0u8; 2048]).unwrap();
        std::fs::create_dir_all(root.join("store")).unwrap();
        std::fs::write(root.join("store/pkg.bin"), vec![0u8; 512]).unwrap();
        std::fs::create_dir_all(root.join("webview/v1/_shared")).unwrap();
        std::fs::write(root.join("webview/v1/_shared/cache.bin"), vec![0u8; 256]).unwrap();
        std::fs::create_dir_all(root.join("backup")).unwrap();
        std::fs::write(root.join("backup/b.bin"), vec![0u8; 64]).unwrap();
        std::fs::create_dir_all(root.join("modpacks")).unwrap();
        std::fs::write(root.join("modpacks/m.bin"), vec![0u8; 32]).unwrap();
        std::fs::create_dir_all(root.join("home/sessions/--ws--/session-y")).unwrap();
        std::fs::write(
            root.join("home/sessions/--ws--/session-y/data.jsonl"),
            vec![0u8; 128],
        )
        .unwrap();

        let obs = scan(&root, &cfg);
        let by_id = |id: &str| obs.homes.iter().find(|h| h.id == id).unwrap();
        assert_eq!(by_id(i1.as_str()).kind, "instance");
        assert_eq!(by_id(i1.as_str()).sessions, 1);
        assert!(by_id(i1.as_str()).latest_session_at.is_some());
        assert!(by_id(i1.as_str()).size_bytes >= 1024);
        assert_eq!(by_id("shared").sessions, 1);
        assert_eq!(obs.usage.versions_bytes, 2048);
        assert_eq!(obs.usage.store_bytes, 512);
        assert_eq!(obs.usage.webview_bytes, 256);
        assert_eq!(obs.usage.shared_home_bytes, 128);
        assert_eq!(obs.usage.backup_bytes, 64);
        assert_eq!(obs.usage.modpacks_bytes, 32);
        assert!(obs.usage.homes_bytes >= 2048);
        assert!(obs.usage.total_bytes >= 2048 + 512 + 256 + 128);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_cached_hits_cache_unless_forced() {
        let root = tmp("cache");
        let cfg = Config::default();
        let first = scan_cached(&root, &cfg, true);
        assert!(!first.cached);
        let second = scan_cached(&root, &cfg, false);
        assert!(second.cached);
        let forced = scan_cached(&root, &cfg, true);
        assert!(!forced.cached);
        let _ = std::fs::remove_dir_all(&root);
    }
}
