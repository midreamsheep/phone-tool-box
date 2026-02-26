use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::json;

use crate::{
    domain::AppError,
    ports::{EventPublisherPort, PairApprovalPort},
};

use super::{
    models::{PairConfirmResponse, PairRequestResponse, SessionRefreshResponse},
    runtime::{
        ACCESS_TTL_SEC, PAIR_TTL_SEC, PendingPair, SessionRecord, SharedRuntime, cleanup_expired,
        unix_now,
    },
};

/// 会话与配对用例服务：管理配对码、token、会话生命周期。
pub(crate) struct SessionUseCases {
    shared: Arc<SharedRuntime>,
    event_publisher: Arc<dyn EventPublisherPort>,
    pair_approval: Arc<dyn PairApprovalPort>,
}

impl SessionUseCases {
    pub(crate) fn new(
        shared: Arc<SharedRuntime>,
        event_publisher: Arc<dyn EventPublisherPort>,
        pair_approval: Arc<dyn PairApprovalPort>,
    ) -> Self {
        Self {
            shared,
            event_publisher,
            pair_approval,
        }
    }

    /// 发起一次配对请求，返回短期有效配对码。
    pub(crate) async fn pair_request(&self) -> PairRequestResponse {
        let now = unix_now();
        let pair_id = self.shared.next_id("pair");
        let seq = self.shared.seq.fetch_add(1, Ordering::Relaxed);
        let pair_code = format!("{:06}", (now.wrapping_add(seq)) % 1_000_000);

        let mut runtime = self.shared.runtime.lock().await;
        runtime.pending_pairs.insert(
            pair_id.clone(),
            PendingPair {
                code: pair_code.clone(),
                expires_at: now + PAIR_TTL_SEC,
            },
        );

        PairRequestResponse {
            pair_id,
            pair_code,
            expires_in_sec: PAIR_TTL_SEC,
        }
    }

    /// 使用配对码确认连接并建立会话。
    ///
    /// 约束：
    /// - 配对码必须存在且未过期；
    /// - 仅允许单客户端绑定，已有活跃会话时新 client_id 会被拒绝；
    /// - 进入会话前必须通过宿主确认（PairApprovalPort）。
    pub(crate) async fn pair_confirm(
        &self,
        pair_id: &str,
        pair_code: &str,
        client_id: &str,
    ) -> Result<PairConfirmResponse, AppError> {
        self.pair_approval.request_pair_approval(client_id).await?;

        let now = unix_now();
        let mut runtime = self.shared.runtime.lock().await;
        cleanup_expired(now, &mut runtime);

        let pending = runtime
            .pending_pairs
            .remove(pair_id)
            .ok_or_else(|| AppError::PairNotFound(pair_id.to_string()))?;
        if pending.expires_at < now {
            return Err(AppError::PairExpired);
        }
        if pending.code != pair_code {
            return Err(AppError::PairCodeInvalid);
        }

        if let Some(bound) = &runtime.bound_client_id
            && bound != client_id
            && !runtime.sessions_by_access.is_empty()
        {
            return Err(AppError::SessionBoundConflict {
                bound_client: bound.clone(),
                request_client: client_id.to_string(),
            });
        }

        let access_token = self.shared.next_id("at");
        let refresh_token = self.shared.next_id("rt");
        runtime.sessions_by_access.insert(
            access_token.clone(),
            SessionRecord {
                client_id: client_id.to_string(),
                refresh_token: refresh_token.clone(),
                expires_at: now + ACCESS_TTL_SEC,
            },
        );
        runtime
            .access_by_refresh
            .insert(refresh_token.clone(), access_token.clone());
        runtime.bound_client_id = Some(client_id.to_string());

        let response = PairConfirmResponse {
            access_token,
            refresh_token,
            expires_in_sec: ACCESS_TTL_SEC,
            client_id: client_id.to_string(),
        };
        drop(runtime);

        self.event_publisher.publish(
            "session.connected",
            "system",
            json!({
                "client_id": response.client_id,
                "expires_in_sec": response.expires_in_sec
            }),
        );
        Ok(response)
    }

    /// 刷新会话 token。旧 access/refresh 会被立即作废。
    pub(crate) async fn session_refresh(
        &self,
        refresh_token: &str,
    ) -> Result<SessionRefreshResponse, AppError> {
        let now = unix_now();
        let mut runtime = self.shared.runtime.lock().await;
        cleanup_expired(now, &mut runtime);

        let old_access = runtime
            .access_by_refresh
            .get(refresh_token)
            .cloned()
            .ok_or(AppError::SessionInvalid)?;
        let session = runtime
            .sessions_by_access
            .remove(&old_access)
            .ok_or(AppError::SessionInvalid)?;
        runtime.access_by_refresh.remove(refresh_token);

        let new_access = self.shared.next_id("at");
        let new_refresh = self.shared.next_id("rt");
        runtime.sessions_by_access.insert(
            new_access.clone(),
            SessionRecord {
                client_id: session.client_id,
                refresh_token: new_refresh.clone(),
                expires_at: now + ACCESS_TTL_SEC,
            },
        );
        runtime
            .access_by_refresh
            .insert(new_refresh.clone(), new_access.clone());

        Ok(SessionRefreshResponse {
            access_token: new_access,
            refresh_token: new_refresh,
            expires_in_sec: ACCESS_TTL_SEC,
        })
    }

    /// 主动断开会话。
    ///
    /// 当最后一个会话被移除时，会解除单客户端绑定。
    pub(crate) async fn session_disconnect(&self, access_token: &str) -> Result<(), AppError> {
        let client_id = {
            let mut runtime = self.shared.runtime.lock().await;
            let session = runtime
                .sessions_by_access
                .remove(access_token)
                .ok_or(AppError::SessionInvalid)?;
            runtime.access_by_refresh.remove(&session.refresh_token);
            if runtime.sessions_by_access.is_empty() {
                runtime.bound_client_id = None;
            }
            session.client_id
        };

        self.event_publisher.publish(
            "session.disconnected",
            "system",
            json!({
                "client_id": client_id
            }),
        );
        Ok(())
    }

    /// 校验 access_token 是否存在且未过期。
    pub(crate) async fn ensure_valid_access_token(
        &self,
        access_token: &str,
    ) -> Result<(), AppError> {
        let now = unix_now();
        let mut runtime = self.shared.runtime.lock().await;
        cleanup_expired(now, &mut runtime);
        let Some(session) = runtime.sessions_by_access.get(access_token) else {
            return Err(AppError::SessionInvalid);
        };
        if session.expires_at < now {
            return Err(AppError::SessionExpired);
        }
        Ok(())
    }
}
