use async_trait::async_trait;
use serde_json::Value;

use crate::domain::{AppError, PluginManifest};

#[async_trait]
pub trait PluginSelfExecutorPort: Send + Sync {
    async fn execute(
        &self,
        plugin: &PluginManifest,
        action: &str,
        payload: Value,
    ) -> Result<Value, AppError>;
}
