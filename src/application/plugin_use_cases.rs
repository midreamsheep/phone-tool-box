use std::sync::Arc;

use serde_json::json;

use crate::{
    domain::{AppError, PluginManifest},
    ports::{EventPublisherPort, PluginRegistryPort},
};

use super::{models::PluginStateView, runtime::SharedRuntime};

/// 插件生命周期用例服务：负责安装、启停、卸载与状态查询。
pub(crate) struct PluginUseCases {
    registry: Arc<dyn PluginRegistryPort>,
    event_publisher: Arc<dyn EventPublisherPort>,
    shared: Arc<SharedRuntime>,
}

impl PluginUseCases {
    pub(crate) fn new(
        registry: Arc<dyn PluginRegistryPort>,
        event_publisher: Arc<dyn EventPublisherPort>,
        shared: Arc<SharedRuntime>,
    ) -> Self {
        Self {
            registry,
            event_publisher,
            shared,
        }
    }

    pub(crate) async fn list_plugins(&self) -> Vec<PluginManifest> {
        self.registry.list_plugins().await
    }

    /// 返回插件清单 + 运行态启用状态（用于前端插件管理页）。
    pub(crate) async fn list_plugins_with_state(&self) -> Vec<PluginStateView> {
        let plugins = self.registry.list_plugins().await;
        let disabled_plugins = self.shared.disabled_plugins_snapshot().await;
        plugins
            .into_iter()
            .map(|manifest| PluginStateView {
                enabled: !disabled_plugins.contains(&manifest.id),
                manifest,
            })
            .collect()
    }

    /// 启用插件：仅变更运行态，不修改磁盘清单。
    pub(crate) async fn enable_plugin(&self, plugin_id: &str) -> Result<(), AppError> {
        if self.registry.get_plugin(plugin_id).await.is_none() {
            return Err(AppError::PluginNotFound(plugin_id.to_string()));
        }
        self.shared.set_plugin_enabled(plugin_id).await;
        self.event_publisher.publish(
            "plugin.enabled",
            "system",
            json!({ "plugin_id": plugin_id }),
        );
        Ok(())
    }

    /// 禁用插件：后续 action 调用会直接返回 `PLUGIN_DISABLED`。
    pub(crate) async fn disable_plugin(&self, plugin_id: &str) -> Result<(), AppError> {
        if self.registry.get_plugin(plugin_id).await.is_none() {
            return Err(AppError::PluginNotFound(plugin_id.to_string()));
        }
        self.shared.set_plugin_disabled(plugin_id).await;
        self.event_publisher.publish(
            "plugin.disabled",
            "system",
            json!({ "plugin_id": plugin_id }),
        );
        Ok(())
    }

    /// 安装插件（从本地目录读取 `plugin.json` 并注册到内存注册表）。
    pub(crate) async fn install_plugin_from_dir(
        &self,
        plugin_dir: &str,
    ) -> Result<PluginManifest, AppError> {
        let plugin = self.registry.install_from_dir(plugin_dir).await?;
        // 新安装插件默认置为启用。
        self.shared.set_plugin_enabled(&plugin.id).await;
        self.event_publisher.publish(
            "plugin.installed",
            "system",
            json!({
                "plugin_id": plugin.id,
                "plugin_dir": plugin_dir
            }),
        );
        Ok(plugin)
    }

    /// 卸载插件（从内存注册表移除）。
    pub(crate) async fn uninstall_plugin(&self, plugin_id: &str) -> Result<(), AppError> {
        self.registry.uninstall(plugin_id).await?;
        self.shared.set_plugin_enabled(plugin_id).await;
        self.event_publisher.publish(
            "plugin.uninstalled",
            "system",
            json!({
                "plugin_id": plugin_id
            }),
        );
        Ok(())
    }
}
