use std::sync::Arc;

use crate::application::AppService;

use super::EventHub;

/// HTTP 适配层共享状态：
/// - `service` 承载应用用例；
/// - `event_hub` 承载站内事件广播。
#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) service: Arc<AppService>,
    pub(crate) event_hub: Arc<EventHub>,
}
