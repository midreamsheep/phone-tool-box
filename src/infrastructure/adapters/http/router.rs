use std::sync::Arc;

use axum::Router;

use super::{EventHub, api, pages, state::AppState, ws};
use crate::application::AppService;

/// HTTP 入口：仅负责路由装配，不承载业务规则。
/// `enable_debug_routes` 为 false 时，不暴露调试页面和调试发布接口。
pub fn build_router(
    service: Arc<AppService>,
    event_hub: Arc<EventHub>,
    enable_debug_routes: bool,
) -> Router {
    let state = Arc::new(AppState { service, event_hub });

    // 以 AppState 作为统一状态类型，分模块完成路由注册。
    let mut router = Router::<Arc<AppState>>::new();
    router = pages::register_page_routes(router);
    router = api::register_api_routes(router);
    router = ws::register_ws_routes(router);
    if enable_debug_routes {
        router = ws::register_debug_routes(router);
    }

    router.with_state(state)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use axum::{body::Body, http::Request};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use crate::{
        application::AppService,
        domain::{AppError, CapabilityMode, PluginBackend, PluginManifest},
        ports::{EventPublisherPort, HotkeyHostPort, PluginRegistryPort, PluginSelfExecutorPort},
    };

    use super::{EventHub, build_router};

    struct MockRegistry {
        plugins: Mutex<Vec<PluginManifest>>,
    }

    #[async_trait]
    impl PluginRegistryPort for MockRegistry {
        async fn list_plugins(&self) -> Vec<PluginManifest> {
            self.plugins.lock().expect("registry plugins lock").clone()
        }

        async fn get_plugin(&self, plugin_id: &str) -> Option<PluginManifest> {
            self.plugins
                .lock()
                .expect("registry plugins lock")
                .iter()
                .find(|p| p.id == plugin_id)
                .cloned()
        }

        async fn install_from_dir(&self, plugin_dir: &str) -> Result<PluginManifest, AppError> {
            Err(AppError::PluginInstallFailed {
                plugin_dir: plugin_dir.to_string(),
                reason: "mock registry does not support filesystem install".to_string(),
            })
        }

        async fn uninstall(&self, plugin_id: &str) -> Result<(), AppError> {
            let mut plugins = self.plugins.lock().expect("registry plugins lock");
            let before = plugins.len();
            plugins.retain(|p| p.id != plugin_id);
            if plugins.len() == before {
                return Err(AppError::PluginNotFound(plugin_id.to_string()));
            }
            Ok(())
        }
    }

    #[derive(Default)]
    struct MockHost;

    #[async_trait]
    impl HotkeyHostPort for MockHost {
        async fn register(&self, _plugin_id: &str, _hotkey: &str) -> Result<(), AppError> {
            Ok(())
        }
        async fn unregister(&self, _plugin_id: &str, _hotkey: &str) -> Result<(), AppError> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct MockSelfExec;

    #[async_trait]
    impl PluginSelfExecutorPort for MockSelfExec {
        async fn execute(
            &self,
            _plugin: &PluginManifest,
            _action: &str,
            _payload: Value,
        ) -> Result<Value, AppError> {
            Ok(json!({"ok":true}))
        }
    }

    #[derive(Default)]
    struct MockEvents;

    impl EventPublisherPort for MockEvents {
        fn publish(&self, _event: &str, _plugin_id: &str, _payload: Value) {}
    }

    fn test_service(plugins: Vec<PluginManifest>) -> Arc<AppService> {
        Arc::new(AppService::new(
            Arc::new(MockRegistry {
                plugins: Mutex::new(plugins),
            }),
            Arc::new(MockHost),
            Arc::new(MockSelfExec),
            Arc::new(MockEvents),
        ))
    }

    async fn issue_access_token(service: &Arc<AppService>) -> String {
        let pair = service.pair_request().await;
        let confirmed = service
            .pair_confirm(&pair.pair_id, &pair.pair_code, "router-test-client")
            .await
            .expect("pair confirm");
        confirmed.access_token
    }

    #[tokio::test]
    async fn should_return_plugin_not_found_code() {
        let service = test_service(vec![]);
        let access_token = issue_access_token(&service).await;
        let app = build_router(service, Arc::new(EventHub::new(16)), true);
        let req = Request::builder()
            .method("POST")
            .uri("/api/plugins/missing/action/audio.set_volume")
            .header("content-type", "application/json")
            .header("Authorization", format!("Bearer {access_token}"))
            .body(Body::from(r#"{"payload":{"value":1}}"#))
            .expect("request");

        let resp = app.oneshot(req).await.expect("response");
        assert_eq!(resp.status(), axum::http::StatusCode::NOT_FOUND);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("body");
        let v: Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(v["code"], "PLUGIN_NOT_FOUND");
    }

    #[tokio::test]
    async fn should_require_access_token_for_plugin_action() {
        let app = build_router(test_service(vec![]), Arc::new(EventHub::new(16)), true);
        let req = Request::builder()
            .method("POST")
            .uri("/api/plugins/missing/action/audio.set_volume")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"payload":{"value":1}}"#))
            .expect("request");

        let resp = app.oneshot(req).await.expect("response");
        assert_eq!(resp.status(), axum::http::StatusCode::UNAUTHORIZED);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("body");
        let v: Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(v["code"], "SESSION_INVALID");
    }

    #[tokio::test]
    async fn should_hide_debug_routes_when_disabled() {
        let app = build_router(test_service(vec![]), Arc::new(EventHub::new(16)), false);
        let req = Request::builder()
            .method("GET")
            .uri("/debug/ws")
            .body(Body::empty())
            .expect("request");

        let resp = app.oneshot(req).await.expect("response");
        assert_eq!(resp.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn should_paginate_home_pages() {
        let plugins = vec![
            PluginManifest {
                id: "plugin-a".to_string(),
                name: "A".to_string(),
                version: "0.1.0".to_string(),
                capability_mode: CapabilityMode::SelfManaged,
                permissions: vec![],
                actions: vec![],
                frontend: Default::default(),
                backend: PluginBackend::default(),
            },
            PluginManifest {
                id: "plugin-b".to_string(),
                name: "B".to_string(),
                version: "0.1.0".to_string(),
                capability_mode: CapabilityMode::SelfManaged,
                permissions: vec![],
                actions: vec![],
                frontend: Default::default(),
                backend: PluginBackend::default(),
            },
            PluginManifest {
                id: "plugin-c".to_string(),
                name: "C".to_string(),
                version: "0.1.0".to_string(),
                capability_mode: CapabilityMode::SelfManaged,
                permissions: vec![],
                actions: vec![],
                frontend: Default::default(),
                backend: PluginBackend::default(),
            },
        ];
        let app = build_router(test_service(plugins), Arc::new(EventHub::new(16)), false);
        let req = Request::builder()
            .method("GET")
            .uri("/api/home?page=2&page_size=2")
            .body(Body::empty())
            .expect("request");

        let resp = app.oneshot(req).await.expect("response");
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("body");
        let v: Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(v["meta"]["page"], 2);
        assert_eq!(v["meta"]["page_size"], 2);
        assert_eq!(v["meta"]["total"], 3);
    }
}
