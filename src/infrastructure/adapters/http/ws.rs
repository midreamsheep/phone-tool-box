use std::sync::Arc;

use axum::{
    Json, Router,
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    extract::{Query, State},
    http::HeaderMap,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use super::{auth::require_valid_access_token, error::HttpError, state::AppState};
use crate::domain::EventEnvelope;

/// 注册业务 WebSocket 路由。
pub(crate) fn register_ws_routes(router: Router<Arc<AppState>>) -> Router<Arc<AppState>> {
    router.route("/api/ws", get(ws))
}

/// 注册仅用于开发调试的路由（生产可关闭）。
pub(crate) fn register_debug_routes(router: Router<Arc<AppState>>) -> Router<Arc<AppState>> {
    router
        .route("/debug/ws", get(debug_ws))
        .route("/api/debug/events/publish", post(debug_publish_event))
}

#[derive(Debug, Deserialize, Default)]
struct WsAuthQuery {
    access_token: Option<String>,
}

/// 建立事件订阅 WS 连接：
/// - 必须先通过 access_token 验证；
/// - 连接建立后，持续推送 EventEnvelope 文本帧。
async fn ws(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<WsAuthQuery>,
) -> Result<Response, HttpError> {
    require_valid_access_token(
        state.service.as_ref(),
        &headers,
        None,
        query.access_token.as_deref(),
    )
    .await?;

    let rx = state.event_hub.subscribe();
    Ok(ws
        .on_upgrade(move |socket| ws_loop(socket, rx))
        .into_response())
}

async fn ws_loop(mut socket: WebSocket, mut rx: broadcast::Receiver<EventEnvelope>) {
    while let Ok(event) = rx.recv().await {
        let text = match serde_json::to_string(&event) {
            Ok(s) => s,
            Err(_) => continue,
        };
        if socket.send(Message::Text(text.into())).await.is_err() {
            break;
        }
    }
}

#[derive(Debug, Deserialize)]
struct DebugPublishPayload {
    event: String,
    plugin_id: String,
    #[serde(default)]
    payload: Value,
}

async fn debug_publish_event(
    State(state): State<Arc<AppState>>,
    Json(body): Json<DebugPublishPayload>,
) -> Json<Value> {
    state
        .event_hub
        .publish_event(&body.event, &body.plugin_id, body.payload);
    Json(json!({"ok": true}))
}

async fn debug_ws() -> Html<&'static str> {
    Html(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Phone Tool Box - WS 调试</title>
  <style>
    body { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; margin: 24px; }
    pre { padding: 12px; background: #111; color: #f5f5f5; border-radius: 8px; white-space: pre-wrap; }
  </style>
</head>
<body>
  <h2>WS 事件调试</h2>
  <p id="status">connecting...</p>
  <pre id="log"></pre>
  <script>
    const status = document.getElementById('status');
    const log = document.getElementById('log');
    async function connect() {
      // 调试页自动申请临时会话，避免手工拷贝 token。
      const pairReq = await fetch('/api/pair/request', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' });
      const pair = await pairReq.json();
      const confirmReq = await fetch('/api/pair/confirm', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ pair_id: pair.pair_id, pair_code: pair.pair_code, client_id: 'debug-ws-page' })
      });
      const session = await confirmReq.json();
      const wsUrl = `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/ws?access_token=${encodeURIComponent(session.access_token)}`;
      const ws = new WebSocket(wsUrl);
      ws.onopen = () => status.textContent = `connected: ${wsUrl}`;
      ws.onclose = () => status.textContent = 'closed';
      ws.onerror = () => status.textContent = 'error';
      ws.onmessage = (e) => {
        log.textContent = e.data + "\n" + log.textContent;
      };
    }
    connect().catch((e) => {
      status.textContent = `connect failed: ${String(e)}`;
    });
  </script>
</body>
</html>"#,
    )
}
