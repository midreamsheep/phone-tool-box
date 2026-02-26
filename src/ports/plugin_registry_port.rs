use async_trait::async_trait;

use crate::domain::{AppError, PluginManifest};

#[async_trait]
pub trait PluginRegistryPort: Send + Sync {
    async fn list_plugins(&self) -> Vec<PluginManifest>;
    async fn get_plugin(&self, plugin_id: &str) -> Option<PluginManifest>;
    async fn install_from_dir(&self, plugin_dir: &str) -> Result<PluginManifest, AppError>;
    async fn uninstall(&self, plugin_id: &str) -> Result<(), AppError>;
}
