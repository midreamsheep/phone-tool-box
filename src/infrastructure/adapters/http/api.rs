use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    auth::{require_valid_access_token, resolve_access_token},
    error::HttpError,
    state::AppState,
};
use crate::{
    application::{
        ActionExecutionResult, HomeResponse, PairConfirmResponse, PairRequestResponse,
        PluginStateView, SessionRefreshResponse,
    },
    domain::{AppError, CapabilityDescriptor},
};

/// 注册 REST API 路由（不含 WebSocket）。
pub(crate) fn register_api_routes(router: Router<Arc<AppState>>) -> Router<Arc<AppState>> {
    router
        .route("/api/pair/request", post(pair_request))
        .route("/api/pair/confirm", post(pair_confirm))
        .route("/api/session/refresh", post(session_refresh))
        .route("/api/session/disconnect", post(session_disconnect))
        .route("/api/home", get(home))
        .route("/api/capabilities", get(capabilities))
        .route("/api/plugins", get(plugins))
        .route("/api/plugins/install", post(install_plugin))
        .route("/api/plugins/:plugin_id/enable", post(enable_plugin))
        .route("/api/plugins/:plugin_id/disable", post(disable_plugin))
        .route("/api/plugins/:plugin_id/uninstall", post(uninstall_plugin))
        .route(
            "/api/plugins/:plugin_id/action/:action",
            post(plugin_action),
        )
}

#[derive(Debug, Deserialize, Default)]
struct HomeQuery {
    page: Option<u32>,
    page_size: Option<u32>,
}

async fn home(
    State(state): State<Arc<AppState>>,
    Query(query): Query<HomeQuery>,
) -> Json<HomeResponse> {
    Json(
        state
            .service
            .home(query.page.unwrap_or(1), query.page_size.unwrap_or(6))
            .await,
    )
}

#[derive(Debug, Serialize)]
struct CapabilitiesResponse {
    capabilities: Vec<CapabilityDescriptor>,
}

async fn capabilities(State(state): State<Arc<AppState>>) -> Json<CapabilitiesResponse> {
    Json(CapabilitiesResponse {
        capabilities: state.service.list_capabilities(),
    })
}

#[derive(Debug, Serialize)]
struct PluginsResponse {
    plugins: Vec<PluginStateView>,
}

async fn plugins(State(state): State<Arc<AppState>>) -> Json<PluginsResponse> {
    Json(PluginsResponse {
        plugins: state.service.list_plugins_with_state().await,
    })
}

/// 配对请求：服务端生成短期有效配对码。
async fn pair_request(State(state): State<Arc<AppState>>) -> Json<PairRequestResponse> {
    Json(state.service.pair_request().await)
}

#[derive(Debug, Deserialize)]
struct PairConfirmRequest {
    pair_id: String,
    pair_code: String,
    client_id: String,
}

/// 配对确认：客户端提交 pair_id + pair_code，换取 access/refresh token。
async fn pair_confirm(
    State(state): State<Arc<AppState>>,
    Json(body): Json<PairConfirmRequest>,
) -> Result<Json<PairConfirmResponse>, HttpError> {
    if body.pair_id.trim().is_empty() {
        return Err(AppError::MissingField("pair_id").into());
    }
    if body.pair_code.trim().is_empty() {
        return Err(AppError::MissingField("pair_code").into());
    }
    if body.client_id.trim().is_empty() {
        return Err(AppError::MissingField("client_id").into());
    }

    let result = state
        .service
        .pair_confirm(&body.pair_id, &body.pair_code, &body.client_id)
        .await?;
    Ok(Json(result))
}

#[derive(Debug, Deserialize)]
struct SessionRefreshRequest {
    refresh_token: String,
}

/// 会话续期：通过 refresh_token 换发新 token 对。
async fn session_refresh(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SessionRefreshRequest>,
) -> Result<Json<SessionRefreshResponse>, HttpError> {
    if body.refresh_token.trim().is_empty() {
        return Err(AppError::MissingField("refresh_token").into());
    }
    let result = state.service.session_refresh(&body.refresh_token).await?;
    Ok(Json(result))
}

#[derive(Debug, Deserialize, Default)]
struct SessionDisconnectRequest {
    access_token: Option<String>,
}

/// 主动断开会话：
/// - 优先读取 body.access_token；
/// - body 缺失时回退读取 `Authorization: Bearer <token>`。
async fn session_disconnect(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Option<Json<SessionDisconnectRequest>>,
) -> Result<StatusCode, HttpError> {
    let token = resolve_access_token(
        &headers,
        body.and_then(|Json(v)| v.access_token).as_deref(),
        None,
    )
    .ok_or(AppError::MissingField(
        "access_token or Authorization Bearer token",
    ))?;
    state.service.session_disconnect(&token).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// 启用插件（运行态）。
async fn enable_plugin(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(plugin_id): Path<String>,
) -> Result<Json<Value>, HttpError> {
    require_valid_access_token(state.service.as_ref(), &headers, None, None).await?;
    state.service.enable_plugin(&plugin_id).await?;
    Ok(Json(json!({
        "ok": true,
        "plugin_id": plugin_id,
        "enabled": true
    })))
}

/// 禁用插件（运行态）。
async fn disable_plugin(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(plugin_id): Path<String>,
) -> Result<Json<Value>, HttpError> {
    require_valid_access_token(state.service.as_ref(), &headers, None, None).await?;
    state.service.disable_plugin(&plugin_id).await?;
    Ok(Json(json!({
        "ok": true,
        "plugin_id": plugin_id,
        "enabled": false
    })))
}

#[derive(Debug, Deserialize)]
struct InstallPluginRequest {
    plugin_dir: String,
}

/// 安装插件（从本地目录读取 plugin.json）。
async fn install_plugin(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<InstallPluginRequest>,
) -> Result<Json<Value>, HttpError> {
    require_valid_access_token(state.service.as_ref(), &headers, None, None).await?;
    if body.plugin_dir.trim().is_empty() {
        return Err(AppError::MissingField("plugin_dir").into());
    }
    let plugin = state
        .service
        .install_plugin_from_dir(&body.plugin_dir)
        .await?;
    Ok(Json(json!({
        "ok": true,
        "plugin": plugin
    })))
}

/// 卸载插件（从内存注册表移除）。
async fn uninstall_plugin(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(plugin_id): Path<String>,
) -> Result<Json<Value>, HttpError> {
    require_valid_access_token(state.service.as_ref(), &headers, None, None).await?;
    state.service.uninstall_plugin(&plugin_id).await?;
    Ok(Json(json!({
        "ok": true,
        "plugin_id": plugin_id
    })))
}

#[derive(Debug, Deserialize)]
struct ActionPayload {
    #[serde(default)]
    payload: Value,
}

async fn plugin_action(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((plugin_id, action)): Path<(String, String)>,
    Json(body): Json<ActionPayload>,
) -> Result<Json<ActionExecutionResult>, HttpError> {
    require_valid_access_token(state.service.as_ref(), &headers, None, None).await?;
    let result = state
        .service
        .execute_plugin_action(&plugin_id, &action, body.payload)
        .await?;
    Ok(Json(result))
}
