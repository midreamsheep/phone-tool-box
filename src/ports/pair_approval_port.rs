use async_trait::async_trait;

use crate::domain::AppError;

/// 配对确认端口：由基础设施层决定“是否允许本次客户端接入”。
#[async_trait]
pub trait PairApprovalPort: Send + Sync {
    /// 宿主确认配对请求。
    ///
    /// 约定：
    /// - 返回 `Ok(())` 表示允许继续签发会话；
    /// - 返回 `Err(AppError::PairRejected)` 表示用户明确拒绝；
    /// - 返回其他错误表示确认流程本身失败。
    async fn request_pair_approval(&self, client_id: &str) -> Result<(), AppError>;
}
