use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;
use tokio::sync::broadcast;

use crate::{domain::EventEnvelope, ports::EventPublisherPort};

/// 事件总线：
/// - 作为应用层的事件发布端口实现；
/// - 作为 HTTP WS 适配器的订阅源。
pub struct EventHub {
    seq: AtomicU64,
    tx: broadcast::Sender<EventEnvelope>,
}

impl EventHub {
    pub fn new(capacity: usize) -> Self {
        let (tx, _rx) = broadcast::channel(capacity);
        Self {
            seq: AtomicU64::new(0),
            tx,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EventEnvelope> {
        self.tx.subscribe()
    }

    pub fn publish_event(&self, event: &str, plugin_id: &str, payload: Value) {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let envelope = EventEnvelope {
            event: event.to_string(),
            plugin_id: plugin_id.to_string(),
            seq,
            timestamp,
            payload,
        };
        let _ = self.tx.send(envelope);
    }
}

impl EventPublisherPort for EventHub {
    fn publish(&self, event: &str, plugin_id: &str, payload: Value) {
        self.publish_event(event, plugin_id, payload);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::EventHub;

    #[test]
    fn should_publish_event_with_incremental_seq() {
        let hub = EventHub::new(16);
        let mut rx = hub.subscribe();

        hub.publish_event(
            "hotkey.registered",
            "hotkey-control",
            json!({"hotkey":"Ctrl+K"}),
        );
        hub.publish_event(
            "hotkey.unregistered",
            "hotkey-control",
            json!({"hotkey":"Ctrl+K"}),
        );

        let e1 = rx.try_recv().expect("first event");
        let e2 = rx.try_recv().expect("second event");
        assert_eq!(e1.seq + 1, e2.seq);
        assert_eq!(e1.plugin_id, "hotkey-control");
        assert_eq!(e2.event, "hotkey.unregistered");
    }
}
