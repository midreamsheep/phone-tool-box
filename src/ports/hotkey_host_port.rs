use async_trait::async_trait;

use crate::domain::AppError;

#[async_trait]
pub trait HotkeyHostPort: Send + Sync {
    async fn register(&self, plugin_id: &str, hotkey: &str) -> Result<(), AppError>;
    async fn unregister(&self, plugin_id: &str, hotkey: &str) -> Result<(), AppError>;
}
