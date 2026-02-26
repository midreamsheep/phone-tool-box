use std::{path::PathBuf, sync::Arc};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::header,
    response::{Html, IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};

use super::{error::HttpError, state::AppState};
use crate::domain::{AppError, PluginManifest};

const HOST_WEB_ROOT: &str = "web/host";
const PLUGIN_ROOT: &str = "plugins";

/// 注册宿主页面与静态资源路由。
pub(crate) fn register_page_routes(router: Router<Arc<AppState>>) -> Router<Arc<AppState>> {
    router
        .route("/", get(root))
        .route("/app", get(app))
        .route("/assets/*path", get(host_asset))
        .route("/plugins/:plugin_id", get(plugin_page))
        .route("/plugins/:plugin_id/:page_id", get(plugin_sub_page))
        .route("/plugins/:plugin_id/ui/*path", get(plugin_asset))
}

async fn root() -> Json<Value> {
    Json(json!({
        "name": "phone-tool-box",
        "status": "ok",
        "entry": "/app"
    }))
}

/// 前后端分离：主页由静态前端文件提供，后端只负责分发和 API。
async fn app() -> Result<Html<String>, HttpError> {
    let path = PathBuf::from(HOST_WEB_ROOT).join("index.html");
    let html = tokio::fs::read_to_string(&path)
        .await
        .map_err(|e| AppError::Internal(format!("读取主页文件失败 {}: {e}", path.display())))?;
    Ok(Html(html))
}

/// 宿主前端静态资源：`/assets/*` -> `web/host/assets/*`。
async fn host_asset(Path(path): Path<String>) -> Result<Response, HttpError> {
    let base = PathBuf::from(HOST_WEB_ROOT).join("assets");
    let full = safe_join(&base, &path).ok_or_else(|| AppError::InvalidAction {
        plugin_id: "host".to_string(),
        action: "invalid_asset_path".to_string(),
    })?;
    serve_static_file(full).await
}

/// 插件前端入口：`/plugins/:plugin_id` -> `plugins/<id>/frontend/index.html`。
async fn plugin_page(
    State(state): State<Arc<AppState>>,
    Path(plugin_id): Path<String>,
) -> Result<Html<String>, HttpError> {
    let plugin = find_plugin(&state, &plugin_id).await?;
    let entry = resolve_plugin_entry_path(&plugin);
    let html = tokio::fs::read_to_string(&entry)
        .await
        .map_err(|e| AppError::PluginNotFound(format!("{} ({e})", entry.display())))?;
    Ok(Html(html))
}

/// 插件子页面：
/// - 已声明 `frontend.pages` 时，必须命中 page_id；
/// - 未声明时，仅允许访问默认 `main`。
async fn plugin_sub_page(
    State(state): State<Arc<AppState>>,
    Path((plugin_id, page_id)): Path<(String, String)>,
) -> Result<Html<String>, HttpError> {
    let plugin = find_plugin(&state, &plugin_id).await?;
    if plugin.frontend.pages.is_empty() {
        if page_id != "main" {
            return Err(AppError::PluginNotFound(format!("{plugin_id}/{page_id}")).into());
        }
    } else if !plugin.frontend.pages.iter().any(|p| p.id == page_id) {
        return Err(AppError::PluginNotFound(format!("{plugin_id}/{page_id}")).into());
    }
    let entry = resolve_plugin_entry_path(&plugin);
    let html = tokio::fs::read_to_string(&entry)
        .await
        .map_err(|e| AppError::PluginNotFound(format!("{} ({e})", entry.display())))?;
    Ok(Html(html))
}

/// 插件前端静态资源：`/plugins/:plugin_id/ui/*` -> `plugins/<id>/frontend/*`。
async fn plugin_asset(
    State(state): State<Arc<AppState>>,
    Path((plugin_id, path)): Path<(String, String)>,
) -> Result<Response, HttpError> {
    let _ = find_plugin(&state, &plugin_id).await?;
    let base = PathBuf::from(PLUGIN_ROOT).join(&plugin_id).join("frontend");
    let full = safe_join(&base, &path).ok_or_else(|| AppError::InvalidAction {
        plugin_id: plugin_id.clone(),
        action: "invalid_ui_asset_path".to_string(),
    })?;
    serve_static_file(full).await
}

async fn find_plugin(state: &AppState, plugin_id: &str) -> Result<PluginManifest, HttpError> {
    state
        .service
        .list_plugins()
        .await
        .into_iter()
        .find(|it| it.id == plugin_id)
        .ok_or_else(|| AppError::PluginNotFound(plugin_id.to_string()).into())
}

fn resolve_plugin_entry_path(plugin: &PluginManifest) -> PathBuf {
    let entry = plugin
        .frontend
        .entry
        .as_deref()
        .unwrap_or("frontend/index.html");
    if entry.starts_with("plugins/") {
        return PathBuf::from(entry);
    }
    PathBuf::from(PLUGIN_ROOT).join(&plugin.id).join(entry)
}

fn safe_join(base: &std::path::Path, path: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for comp in std::path::Path::new(path).components() {
        match comp {
            std::path::Component::Normal(seg) => out.push(seg),
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        return None;
    }
    Some(base.join(out))
}

async fn serve_static_file(path: PathBuf) -> Result<Response, HttpError> {
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|e| AppError::PluginNotFound(format!("{} ({e})", path.display())))?;
    let content_type = guess_content_type(&path);
    Ok(([(header::CONTENT_TYPE, content_type)], bytes).into_response())
}

fn guess_content_type(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|s| s.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "application/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        _ => "application/octet-stream",
    }
}
