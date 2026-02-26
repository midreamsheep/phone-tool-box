use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use tokio::sync::Mutex;

/// 配对码有效期（秒）。
pub(crate) const PAIR_TTL_SEC: u64 = 120;
/// Access Token 有效期（秒）。
pub(crate) const ACCESS_TTL_SEC: u64 = 3600;

/// 应用运行态：集中保存会话、配对和插件启停状态。
#[derive(Debug, Default)]
pub(crate) struct RuntimeState {
    pub(crate) pending_pairs: HashMap<String, PendingPair>,
    pub(crate) sessions_by_access: HashMap<String, SessionRecord>,
    pub(crate) access_by_refresh: HashMap<String, String>,
    pub(crate) disabled_plugins: HashSet<String>,
    pub(crate) bound_client_id: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct PendingPair {
    pub(crate) code: String,
    pub(crate) expires_at: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct SessionRecord {
    pub(crate) client_id: String,
    pub(crate) refresh_token: String,
    pub(crate) expires_at: u64,
}

/// 跨用例共享状态：
/// - `runtime` 保存可变运行态；
/// - `seq` 用于生成可读 token/pair id。
pub(crate) struct SharedRuntime {
    pub(crate) runtime: Mutex<RuntimeState>,
    pub(crate) seq: AtomicU64,
}

impl SharedRuntime {
    pub(crate) fn new() -> Self {
        Self {
            runtime: Mutex::new(RuntimeState::default()),
            seq: AtomicU64::new(1),
        }
    }

    pub(crate) fn next_id(&self, prefix: &str) -> String {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{}-{seq}", unix_now())
    }

    /// 标记插件为启用状态（运行态）。
    pub(crate) async fn set_plugin_enabled(&self, plugin_id: &str) {
        let mut runtime = self.runtime.lock().await;
        runtime.disabled_plugins.remove(plugin_id);
    }

    /// 标记插件为禁用状态（运行态）。
    pub(crate) async fn set_plugin_disabled(&self, plugin_id: &str) {
        let mut runtime = self.runtime.lock().await;
        runtime.disabled_plugins.insert(plugin_id.to_string());
    }

    /// 查询插件是否启用。
    pub(crate) async fn is_plugin_enabled(&self, plugin_id: &str) -> bool {
        let runtime = self.runtime.lock().await;
        !runtime.disabled_plugins.contains(plugin_id)
    }

    /// 获取禁用插件集合快照，用于批量读取场景（避免多次加锁）。
    pub(crate) async fn disabled_plugins_snapshot(&self) -> HashSet<String> {
        let runtime = self.runtime.lock().await;
        runtime.disabled_plugins.clone()
    }
}

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn cleanup_expired(now: u64, runtime: &mut RuntimeState) {
    let expired_pairs = runtime
        .pending_pairs
        .iter()
        .filter(|(_, pair)| pair.expires_at < now)
        .map(|(pair_id, _)| pair_id.clone())
        .collect::<Vec<_>>();
    for pair_id in expired_pairs {
        runtime.pending_pairs.remove(&pair_id);
    }

    let expired_accesses = runtime
        .sessions_by_access
        .iter()
        .filter(|(_, session)| session.expires_at < now)
        .map(|(token, _)| token.clone())
        .collect::<Vec<_>>();
    for access in expired_accesses {
        if let Some(session) = runtime.sessions_by_access.remove(&access) {
            runtime.access_by_refresh.remove(&session.refresh_token);
        }
    }
    if runtime.sessions_by_access.is_empty() {
        runtime.bound_client_id = None;
    }
}
