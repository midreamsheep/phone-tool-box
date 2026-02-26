use std::sync::Arc;

use async_trait::async_trait;

use crate::{
    domain::{AppError, CapabilityDescriptor, PluginManifest, host_capabilities},
    ports::{
        EventPublisherPort, HotkeyHostPort, PairApprovalPort, PluginRegistryPort,
        PluginSelfExecutorPort,
    },
};

use super::{
    action_use_cases::ActionUseCases,
    home_use_cases::HomeUseCases,
    models::{
        ActionExecutionResult, HomeResponse, PairConfirmResponse, PairRequestResponse,
        PluginStateView, SessionRefreshResponse,
    },
    plugin_use_cases::PluginUseCases,
    runtime::SharedRuntime,
    session_use_cases::SessionUseCases,
};

/// 应用层门面（Facade）：
/// - 对外提供稳定的用例调用入口；
/// - 对内将职责拆分给 Session / Plugin / Home / Action 四个用例服务。
pub struct AppService {
    plugin_use_cases: Arc<PluginUseCases>,
    session_use_cases: SessionUseCases,
    home_use_cases: HomeUseCases,
    action_use_cases: ActionUseCases,
}

/// 测试/最小部署默认策略：自动放行配对。
///
/// 生产环境可通过 `new_with_pair_approval` 注入弹窗确认实现。
struct AllowAllPairApproval;

#[async_trait]
impl PairApprovalPort for AllowAllPairApproval {
    async fn request_pair_approval(&self, _client_id: &str) -> Result<(), AppError> {
        Ok(())
    }
}

impl AppService {
    /// 兼容构造：默认使用“自动放行配对”策略。
    pub fn new(
        registry: Arc<dyn PluginRegistryPort>,
        hotkey_host: Arc<dyn HotkeyHostPort>,
        self_executor: Arc<dyn PluginSelfExecutorPort>,
        event_publisher: Arc<dyn EventPublisherPort>,
    ) -> Self {
        Self::new_with_pair_approval(
            registry,
            hotkey_host,
            self_executor,
            event_publisher,
            Arc::new(AllowAllPairApproval),
        )
    }

    /// 完整构造：允许外部注入配对审批策略（如 Windows 弹窗确认）。
    pub fn new_with_pair_approval(
        registry: Arc<dyn PluginRegistryPort>,
        hotkey_host: Arc<dyn HotkeyHostPort>,
        self_executor: Arc<dyn PluginSelfExecutorPort>,
        event_publisher: Arc<dyn EventPublisherPort>,
        pair_approval: Arc<dyn PairApprovalPort>,
    ) -> Self {
        let shared = Arc::new(SharedRuntime::new());
        let plugin_use_cases = Arc::new(PluginUseCases::new(
            registry.clone(),
            event_publisher.clone(),
            shared.clone(),
        ));
        let session_use_cases =
            SessionUseCases::new(shared.clone(), event_publisher.clone(), pair_approval);
        let home_use_cases = HomeUseCases::new(registry.clone());
        let action_use_cases = ActionUseCases::new(
            registry,
            shared,
            hotkey_host,
            self_executor,
            event_publisher,
        );

        Self {
            plugin_use_cases,
            session_use_cases,
            home_use_cases,
            action_use_cases,
        }
    }

    pub fn list_capabilities(&self) -> Vec<CapabilityDescriptor> {
        host_capabilities()
    }

    pub async fn list_plugins(&self) -> Vec<PluginManifest> {
        self.plugin_use_cases.list_plugins().await
    }

    pub async fn list_plugins_with_state(&self) -> Vec<PluginStateView> {
        self.plugin_use_cases.list_plugins_with_state().await
    }

    pub async fn enable_plugin(&self, plugin_id: &str) -> Result<(), AppError> {
        self.plugin_use_cases.enable_plugin(plugin_id).await
    }

    pub async fn disable_plugin(&self, plugin_id: &str) -> Result<(), AppError> {
        self.plugin_use_cases.disable_plugin(plugin_id).await
    }

    pub async fn install_plugin_from_dir(
        &self,
        plugin_dir: &str,
    ) -> Result<PluginManifest, AppError> {
        self.plugin_use_cases
            .install_plugin_from_dir(plugin_dir)
            .await
    }

    pub async fn uninstall_plugin(&self, plugin_id: &str) -> Result<(), AppError> {
        self.plugin_use_cases.uninstall_plugin(plugin_id).await
    }

    pub async fn pair_request(&self) -> PairRequestResponse {
        self.session_use_cases.pair_request().await
    }

    pub async fn pair_confirm(
        &self,
        pair_id: &str,
        pair_code: &str,
        client_id: &str,
    ) -> Result<PairConfirmResponse, AppError> {
        self.session_use_cases
            .pair_confirm(pair_id, pair_code, client_id)
            .await
    }

    pub async fn session_refresh(
        &self,
        refresh_token: &str,
    ) -> Result<SessionRefreshResponse, AppError> {
        self.session_use_cases.session_refresh(refresh_token).await
    }

    pub async fn session_disconnect(&self, access_token: &str) -> Result<(), AppError> {
        self.session_use_cases
            .session_disconnect(access_token)
            .await
    }

    pub async fn ensure_valid_access_token(&self, access_token: &str) -> Result<(), AppError> {
        self.session_use_cases
            .ensure_valid_access_token(access_token)
            .await
    }

    pub async fn home(&self, page: u32, page_size: u32) -> HomeResponse {
        self.home_use_cases.home(page, page_size).await
    }

    pub async fn execute_plugin_action(
        &self,
        plugin_id: &str,
        action: &str,
        payload: serde_json::Value,
    ) -> Result<ActionExecutionResult, AppError> {
        self.action_use_cases
            .execute_plugin_action(plugin_id, action, payload)
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use serde_json::json;

    use super::AppService;
    use crate::{
        domain::{AppError, CapabilityMode, PluginBackend, PluginManifest},
        ports::{
            EventPublisherPort, HotkeyHostPort, PairApprovalPort, PluginRegistryPort,
            PluginSelfExecutorPort,
        },
    };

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
    struct MockHost {
        calls: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl HotkeyHostPort for MockHost {
        async fn register(&self, _plugin_id: &str, hotkey: &str) -> Result<(), AppError> {
            self.calls
                .lock()
                .expect("host calls lock")
                .push(format!("register:{hotkey}"));
            Ok(())
        }

        async fn unregister(&self, _plugin_id: &str, hotkey: &str) -> Result<(), AppError> {
            self.calls
                .lock()
                .expect("host calls lock")
                .push(format!("unregister:{hotkey}"));
            Ok(())
        }
    }

    #[derive(Default)]
    struct MockSelfExec {
        calls: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl PluginSelfExecutorPort for MockSelfExec {
        async fn execute(
            &self,
            plugin: &PluginManifest,
            action: &str,
            _payload: serde_json::Value,
        ) -> Result<serde_json::Value, AppError> {
            self.calls
                .lock()
                .expect("self exec calls lock")
                .push(format!("{}:{action}", plugin.id));
            Ok(json!({"done": true}))
        }
    }

    #[derive(Default)]
    struct MockEvents {
        events: Mutex<Vec<String>>,
    }

    impl EventPublisherPort for MockEvents {
        fn publish(&self, event: &str, plugin_id: &str, _payload: serde_json::Value) {
            self.events
                .lock()
                .expect("events lock")
                .push(format!("{event}:{plugin_id}"));
        }
    }

    #[derive(Default)]
    struct RejectPairApproval;

    #[async_trait]
    impl PairApprovalPort for RejectPairApproval {
        async fn request_pair_approval(&self, _client_id: &str) -> Result<(), AppError> {
            Err(AppError::PairRejected)
        }
    }

    fn build_service(
        plugins: Vec<PluginManifest>,
    ) -> (
        AppService,
        Arc<MockHost>,
        Arc<MockSelfExec>,
        Arc<MockEvents>,
    ) {
        let host = Arc::new(MockHost::default());
        let self_exec = Arc::new(MockSelfExec::default());
        let events = Arc::new(MockEvents::default());
        let service = AppService::new(
            Arc::new(MockRegistry {
                plugins: Mutex::new(plugins),
            }),
            host.clone(),
            self_exec.clone(),
            events.clone(),
        );
        (service, host, self_exec, events)
    }

    fn host_plugin() -> PluginManifest {
        PluginManifest {
            id: "hotkey".to_string(),
            name: "hotkey".to_string(),
            version: "0.1.0".to_string(),
            capability_mode: CapabilityMode::Host,
            permissions: vec!["hotkey.control".to_string()],
            actions: vec!["hotkey.register".to_string()],
            frontend: Default::default(),
            backend: PluginBackend::default(),
        }
    }

    fn self_plugin() -> PluginManifest {
        PluginManifest {
            id: "audio".to_string(),
            name: "audio".to_string(),
            version: "0.1.0".to_string(),
            capability_mode: CapabilityMode::SelfManaged,
            permissions: vec!["audio.control".to_string(), "hotkey.control".to_string()],
            actions: vec![
                "audio.set_volume".to_string(),
                "hotkey.register".to_string(),
            ],
            frontend: Default::default(),
            backend: PluginBackend {
                entry: Some("dummy".to_string()),
                api_namespace: None,
            },
        }
    }

    #[tokio::test]
    async fn should_route_hotkey_to_host() {
        let (service, host, self_exec, events) = build_service(vec![host_plugin()]);
        let result = service
            .execute_plugin_action(
                "hotkey",
                "hotkey.register",
                json!({"hotkey":"Ctrl+Shift+K"}),
            )
            .await
            .expect("host action result");

        assert_eq!(result.execution_mode, "host");
        assert_eq!(host.calls.lock().expect("host calls").len(), 1);
        assert_eq!(self_exec.calls.lock().expect("self calls").len(), 0);
        assert_eq!(events.events.lock().expect("events").len(), 1);
    }

    #[tokio::test]
    async fn should_route_non_hotkey_to_self_executor() {
        let (service, host, self_exec, events) = build_service(vec![self_plugin()]);
        let result = service
            .execute_plugin_action("audio", "audio.set_volume", json!({"value":50}))
            .await
            .expect("self action result");

        assert_eq!(result.execution_mode, "self");
        assert_eq!(host.calls.lock().expect("host calls").len(), 0);
        assert_eq!(self_exec.calls.lock().expect("self calls").len(), 1);
        assert_eq!(events.events.lock().expect("events").len(), 1);
    }

    #[tokio::test]
    async fn self_mode_hotkey_should_be_rejected() {
        let (service, _host, _self_exec, _events) = build_service(vec![self_plugin()]);
        let err = service
            .execute_plugin_action("audio", "hotkey.register", json!({"hotkey":"Ctrl+1"}))
            .await
            .expect_err("expect capability deny");

        match err {
            AppError::CapabilityActionNotAllowed {
                plugin_id,
                capability,
            } => {
                assert_eq!(plugin_id, "audio");
                assert_eq!(capability, "hotkey");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[tokio::test]
    async fn should_paginate_home_pages_with_bounds() {
        let p1 = host_plugin();
        let mut p2 = self_plugin();
        p2.id = "b-plugin".to_string();
        p2.name = "b-plugin".to_string();
        let mut p3 = self_plugin();
        p3.id = "c-plugin".to_string();
        p3.name = "c-plugin".to_string();

        let (service, _host, _self_exec, _events) = build_service(vec![p1, p2, p3]);
        let home = service.home(99, 2).await;
        assert_eq!(home.meta.page, 2);
        assert_eq!(home.meta.page_size, 2);
        assert_eq!(home.meta.total, 3);
        assert_eq!(home.meta.total_pages, 2);
        assert_eq!(home.pages.len(), 1);
    }

    #[tokio::test]
    async fn should_pair_refresh_and_disconnect_session() {
        let (service, _host, _self_exec, events) = build_service(vec![host_plugin()]);
        let pair = service.pair_request().await;
        let confirm = service
            .pair_confirm(&pair.pair_id, &pair.pair_code, "android-client-a")
            .await
            .expect("pair confirm");
        service
            .ensure_valid_access_token(&confirm.access_token)
            .await
            .expect("access token should be valid");

        let refreshed = service
            .session_refresh(&confirm.refresh_token)
            .await
            .expect("refresh token");
        assert_ne!(refreshed.access_token, confirm.access_token);
        assert_ne!(refreshed.refresh_token, confirm.refresh_token);

        service
            .session_disconnect(&refreshed.access_token)
            .await
            .expect("disconnect session");
        let disconnected_err = service
            .ensure_valid_access_token(&refreshed.access_token)
            .await
            .expect_err("token should be invalid after disconnect");
        assert!(matches!(disconnected_err, AppError::SessionInvalid));

        let events = events.events.lock().expect("events");
        assert!(events.iter().any(|e| e == "session.connected:system"));
        assert!(events.iter().any(|e| e == "session.disconnected:system"));
    }

    #[tokio::test]
    async fn should_reject_pair_when_approval_denied() {
        let host = Arc::new(MockHost::default());
        let self_exec = Arc::new(MockSelfExec::default());
        let events = Arc::new(MockEvents::default());
        let service = AppService::new_with_pair_approval(
            Arc::new(MockRegistry {
                plugins: Mutex::new(vec![host_plugin()]),
            }),
            host,
            self_exec,
            events,
            Arc::new(RejectPairApproval),
        );

        let pair = service.pair_request().await;
        let err = service
            .pair_confirm(&pair.pair_id, &pair.pair_code, "android-client-a")
            .await
            .expect_err("pair should be rejected by approval strategy");
        assert!(matches!(err, AppError::PairRejected));
    }
}
