use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;

use crate::{
    domain::AppError,
    ports::{EventPublisherPort, HotkeyHostPort},
};

/// 快捷键宿主能力的内存实现。
///
/// 说明：
/// - 该实现用于第一阶段打通架构链路，不做系统级全局监听。
/// - 通过 `hotkey -> plugin_id` 映射模拟“注册占用”，用于验证冲突仲裁逻辑。
pub struct InMemoryHotkeyHost {
    bindings: Mutex<HashMap<String, String>>,
    _event_publisher: Option<Arc<dyn EventPublisherPort>>,
}

impl Default for InMemoryHotkeyHost {
    fn default() -> Self {
        Self {
            bindings: Mutex::new(HashMap::new()),
            _event_publisher: None,
        }
    }
}

impl InMemoryHotkeyHost {
    /// 非 Windows 环境的回退实现。
    /// 保留与 Windows 实现一致的构造方式，便于启动装配层无条件注入事件发布器。
    pub fn with_event_publisher(event_publisher: Arc<dyn EventPublisherPort>) -> Self {
        Self {
            bindings: Mutex::new(HashMap::new()),
            _event_publisher: Some(event_publisher),
        }
    }
}

#[async_trait]
impl HotkeyHostPort for InMemoryHotkeyHost {
    async fn register(&self, plugin_id: &str, hotkey: &str) -> Result<(), AppError> {
        let mut bindings = self
            .bindings
            .lock()
            .map_err(|e| AppError::Internal(format!("快捷键锁失败: {e}")))?;

        match bindings.get(hotkey) {
            Some(owner) if owner != plugin_id => Err(AppError::HotkeyConflict {
                hotkey: hotkey.to_string(),
            }),
            _ => {
                bindings.insert(hotkey.to_string(), plugin_id.to_string());
                Ok(())
            }
        }
    }

    async fn unregister(&self, plugin_id: &str, hotkey: &str) -> Result<(), AppError> {
        let mut bindings = self
            .bindings
            .lock()
            .map_err(|e| AppError::Internal(format!("快捷键锁失败: {e}")))?;

        // 仅允许所有者解绑，避免插件互相撤销快捷键。
        if bindings.get(hotkey).is_some_and(|owner| owner == plugin_id) {
            bindings.remove(hotkey);
        }
        Ok(())
    }
}
