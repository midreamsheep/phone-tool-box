use serde::Serialize;
use serde_json::Value;

use crate::domain::PluginManifest;

#[derive(Debug, Clone, Serialize)]
pub struct ActionExecutionResult {
    pub ok: bool,
    pub execution_mode: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct HomeResponse {
    pub app_entry: String,
    pub pages: Vec<HomePageItem>,
    pub meta: HomePaginationMeta,
}

#[derive(Debug, Clone, Serialize)]
pub struct HomePageItem {
    pub page_id: String,
    pub plugin_id: String,
    pub plugin_name: String,
    pub title: String,
    pub route: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HomePaginationMeta {
    pub page: u32,
    pub page_size: u32,
    pub total: u32,
    pub total_pages: u32,
    pub has_prev: bool,
    pub has_next: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairRequestResponse {
    /// 配对请求唯一标识（后续 confirm 必填）。
    pub pair_id: String,
    /// 6 位短配对码（展示给手机端输入）。
    pub pair_code: String,
    /// 配对码剩余有效期（秒）。
    pub expires_in_sec: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairConfirmResponse {
    /// 访问令牌：用于调用业务 API。
    pub access_token: String,
    /// 刷新令牌：用于换新 access_token。
    pub refresh_token: String,
    /// access_token 有效期（秒）。
    pub expires_in_sec: u64,
    /// 当前绑定客户端标识（单客户端约束）。
    pub client_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionRefreshResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in_sec: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginStateView {
    /// 插件清单原始信息。
    pub manifest: PluginManifest,
    /// 当前运行态启用状态。
    pub enabled: bool,
}
