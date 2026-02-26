use serde_json::Value;

pub trait EventPublisherPort: Send + Sync {
    fn publish(&self, event: &str, plugin_id: &str, payload: Value);
}
