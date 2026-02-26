use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
pub struct EventEnvelope {
    pub event: String,
    pub plugin_id: String,
    pub seq: u64,
    pub timestamp: u64,
    pub payload: Value,
}
