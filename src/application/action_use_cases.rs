use std::sync::Arc;

use serde_json::{Value, json};

use crate::{
    domain::{AppError, CapabilityMode, PluginManifest},
    ports::{EventPublisherPort, HotkeyHostPort, PluginRegistryPort, PluginSelfExecutorPort},
};

use super::{models::ActionExecutionResult, runtime::SharedRuntime};

/// 插件动作执行用例服务：负责鉴权后的动作路由与事件上报。
pub(crate) struct ActionUseCases {
    registry: Arc<dyn PluginRegistryPort>,
    shared: Arc<SharedRuntime>,
    hotkey_host: Arc<dyn HotkeyHostPort>,
    self_executor: Arc<dyn PluginSelfExecutorPort>,
    event_publisher: Arc<dyn EventPublisherPort>,
}

impl ActionUseCases {
    pub(crate) fn new(
        registry: Arc<dyn PluginRegistryPort>,
        shared: Arc<SharedRuntime>,
        hotkey_host: Arc<dyn HotkeyHostPort>,
        self_executor: Arc<dyn PluginSelfExecutorPort>,
        event_publisher: Arc<dyn EventPublisherPort>,
    ) -> Self {
        Self {
            registry,
            shared,
            hotkey_host,
            self_executor,
            event_publisher,
        }
    }

    pub(crate) async fn execute_plugin_action(
        &self,
        plugin_id: &str,
        action: &str,
        payload: Value,
    ) -> Result<ActionExecutionResult, AppError> {
        if !self.shared.is_plugin_enabled(plugin_id).await {
            return Err(AppError::PluginDisabled(plugin_id.to_string()));
        }
        // 先取插件元数据，后续路由策略依赖 capability_mode 与 actions 声明。
        let plugin = self
            .registry
            .get_plugin(plugin_id)
            .await
            .ok_or_else(|| AppError::PluginNotFound(plugin_id.to_string()))?;

        if !plugin.supports_action(action) {
            return Err(AppError::InvalidAction {
                plugin_id: plugin.id.clone(),
                action: action.to_string(),
            });
        }
        self.ensure_plugin_permission(&plugin, action)?;

        // 规则：hotkey.* 强制走宿主能力链路。
        if action.starts_with("hotkey.") {
            return self.execute_hotkey_action(&plugin, action, payload).await;
        }

        // 非快捷键动作：Host 模式不可执行（当前宿主只提供 hotkey），其他模式走 self。
        match plugin.capability_mode {
            CapabilityMode::Host => Err(AppError::CapabilityNotAvailable {
                capability: "hotkey".to_string(),
            }),
            CapabilityMode::SelfManaged | CapabilityMode::Mixed => {
                let result = self.self_executor.execute(&plugin, action, payload).await?;
                self.publish_self_action_event(&plugin.id, action, &result);
                Ok(ActionExecutionResult {
                    ok: true,
                    execution_mode: "self".to_string(),
                    payload: result,
                })
            }
        }
    }

    async fn execute_hotkey_action(
        &self,
        plugin: &PluginManifest,
        action: &str,
        payload: Value,
    ) -> Result<ActionExecutionResult, AppError> {
        // Self 模式插件不允许越权调用宿主快捷键能力。
        match plugin.capability_mode {
            CapabilityMode::SelfManaged => {
                return Err(AppError::CapabilityActionNotAllowed {
                    plugin_id: plugin.id.clone(),
                    capability: "hotkey".to_string(),
                });
            }
            CapabilityMode::Host | CapabilityMode::Mixed => {}
        }

        let hotkey = payload
            .get("hotkey")
            .and_then(Value::as_str)
            .ok_or(AppError::MissingField("payload.hotkey"))?;

        // 将动作映射到宿主能力端口，实现业务规则与基础设施解耦。
        match action {
            "hotkey.register" => self.hotkey_host.register(&plugin.id, hotkey).await?,
            "hotkey.unregister" => self.hotkey_host.unregister(&plugin.id, hotkey).await?,
            _ => {
                return Err(AppError::InvalidAction {
                    plugin_id: plugin.id.clone(),
                    action: action.to_string(),
                });
            }
        }

        let event_name = if action == "hotkey.register" {
            "hotkey.registered"
        } else {
            "hotkey.unregistered"
        };
        self.event_publisher.publish(
            event_name,
            &plugin.id,
            json!({
                "action": action,
                "hotkey": hotkey
            }),
        );

        Ok(ActionExecutionResult {
            ok: true,
            execution_mode: "host".to_string(),
            payload: json!({
                "plugin_id": plugin.id,
                "action": action,
                "hotkey": hotkey
            }),
        })
    }

    /// 将 self 插件动作规范化为统一事件，供 WS 客户端订阅。
    ///
    /// 约定：
    /// - `audio.*` -> `volume.changed`
    /// - `media.*` -> `media.state_changed`
    /// - `clipboard.set` -> `clipboard.updated`（仅 applied=true 时发送，避免回环）
    fn publish_self_action_event(&self, plugin_id: &str, action: &str, result: &Value) {
        match action {
            "audio.set_volume" | "audio.toggle_mute" => self.event_publisher.publish(
                "volume.changed",
                plugin_id,
                json!({
                    "action": action,
                    "payload": result
                }),
            ),
            "media.play_pause" | "media.previous" | "media.next" => self.event_publisher.publish(
                "media.state_changed",
                plugin_id,
                json!({
                    "action": action,
                    "payload": result
                }),
            ),
            "clipboard.set" => {
                let applied = result
                    .get("applied")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                if applied {
                    self.event_publisher.publish(
                        "clipboard.updated",
                        plugin_id,
                        json!({
                            "action": action,
                            "payload": result
                        }),
                    );
                }
            }
            _ => {}
        }
    }

    /// 按动作声明检查插件权限，缺失时拒绝执行。
    fn ensure_plugin_permission(
        &self,
        plugin: &PluginManifest,
        action: &str,
    ) -> Result<(), AppError> {
        let Some(required) = required_permission_for_action(action) else {
            return Ok(());
        };
        if plugin.permissions.iter().any(|it| it == required) {
            return Ok(());
        }
        Err(AppError::PluginPermissionDenied {
            plugin_id: plugin.id.clone(),
            permission: required.to_string(),
        })
    }
}

/// 动作 -> 权限映射。
fn required_permission_for_action(action: &str) -> Option<&'static str> {
    match action {
        "hotkey.register" | "hotkey.unregister" => Some("hotkey.control"),
        "audio.get_volume" | "audio.set_volume" | "audio.toggle_mute" => Some("audio.control"),
        "clipboard.get" | "clipboard.subscribe" => Some("clipboard.read"),
        "clipboard.set" => Some("clipboard.write"),
        "media.play_pause" | "media.previous" | "media.next" => Some("media.control"),
        _ => None,
    }
}
