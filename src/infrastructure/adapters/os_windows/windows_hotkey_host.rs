#![cfg(target_os = "windows")]

use std::{
    collections::HashMap,
    sync::mpsc as std_mpsc,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use async_trait::async_trait;
use serde_json::json;
use tokio::sync::oneshot;
use tracing::{info, warn};
use windows::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{
            HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, RegisterHotKey,
            UnregisterHotKey,
        },
        WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WM_HOTKEY},
    },
};

use crate::{
    domain::AppError,
    ports::{EventPublisherPort, HotkeyHostPort},
};

pub struct WindowsHotkeyHost {
    tx: Mutex<Option<std_mpsc::Sender<Command>>>,
    event_publisher: Option<Arc<dyn EventPublisherPort>>,
}

impl WindowsHotkeyHost {
    pub fn with_event_publisher(event_publisher: Arc<dyn EventPublisherPort>) -> Self {
        Self {
            tx: Mutex::new(None),
            event_publisher: Some(event_publisher),
        }
    }

    fn ensure_started(&self) -> Result<std_mpsc::Sender<Command>, AppError> {
        let mut guard = self
            .tx
            .lock()
            .map_err(|e| AppError::Internal(format!("hotkey host lock failed: {e}")))?;
        if let Some(tx) = &*guard {
            return Ok(tx.clone());
        }

        let (tx, rx) = std_mpsc::channel::<Command>();
        let event_publisher = self.event_publisher.clone();
        thread::spawn(move || hotkey_loop(rx, event_publisher));
        *guard = Some(tx.clone());
        Ok(tx)
    }
}

impl Default for WindowsHotkeyHost {
    fn default() -> Self {
        Self {
            tx: Mutex::new(None),
            event_publisher: None,
        }
    }
}

#[derive(Debug)]
enum Command {
    Register {
        plugin_id: String,
        hotkey: String,
        resp: oneshot::Sender<Result<(), AppError>>,
    },
    Unregister {
        plugin_id: String,
        hotkey: String,
        resp: oneshot::Sender<Result<(), AppError>>,
    },
}

#[derive(Debug, Clone)]
struct Binding {
    plugin_id: String,
    id: i32,
}

fn hotkey_loop(
    rx: std_mpsc::Receiver<Command>,
    event_publisher: Option<Arc<dyn EventPublisherPort>>,
) {
    let mut next_id: i32 = 1;
    let mut by_hotkey: HashMap<String, Binding> = HashMap::new();
    let mut by_id: HashMap<i32, String> = HashMap::new();

    loop {
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Command::Register {
                    plugin_id,
                    hotkey,
                    resp,
                } => {
                    let result = register_hotkey(
                        &plugin_id,
                        &hotkey,
                        &mut next_id,
                        &mut by_hotkey,
                        &mut by_id,
                    );
                    let _ = resp.send(result);
                }
                Command::Unregister {
                    plugin_id,
                    hotkey,
                    resp,
                } => {
                    let result = unregister_hotkey(&plugin_id, &hotkey, &mut by_hotkey, &mut by_id);
                    let _ = resp.send(result);
                }
            }
        }

        // 拉取线程消息队列，接收 WM_HOTKEY 事件。
        let mut msg = MSG::default();
        loop {
            let has_message =
                unsafe { PeekMessageW(&mut msg, HWND(std::ptr::null_mut()), 0, 0, PM_REMOVE) }
                    .as_bool();
            if !has_message {
                break;
            }

            if msg.message == WM_HOTKEY {
                let hotkey_id = msg.wParam.0 as i32;
                if let Some(hotkey) = by_id.get(&hotkey_id) {
                    info!(hotkey_id, hotkey = %hotkey, "hotkey triggered");
                    if let Some(binding) = by_hotkey.get(hotkey) {
                        if let Some(publisher) = &event_publisher {
                            publisher.publish(
                                "hotkey.triggered",
                                &binding.plugin_id,
                                json!({
                                    "hotkey": hotkey
                                }),
                            );
                        }
                    }
                }
            }
        }

        thread::sleep(Duration::from_millis(10));
    }
}

fn register_hotkey(
    plugin_id: &str,
    hotkey: &str,
    next_id: &mut i32,
    by_hotkey: &mut HashMap<String, Binding>,
    by_id: &mut HashMap<i32, String>,
) -> Result<(), AppError> {
    if by_hotkey
        .get(hotkey)
        .is_some_and(|binding| binding.plugin_id != plugin_id)
    {
        return Err(AppError::HotkeyConflict {
            hotkey: hotkey.to_string(),
        });
    }
    if by_hotkey
        .get(hotkey)
        .is_some_and(|binding| binding.plugin_id == plugin_id)
    {
        // 同插件重复注册同一快捷键视为幂等成功。
        return Ok(());
    }

    let (mods, vk) = parse_hotkey(hotkey)?;
    let id = *next_id;
    *next_id += 1;

    let result = unsafe { RegisterHotKey(HWND(std::ptr::null_mut()), id, mods, vk) };
    if let Err(err) = result {
        warn!(hotkey = %hotkey, error = %err, "RegisterHotKey failed");
        return Err(AppError::HotkeyConflict {
            hotkey: hotkey.to_string(),
        });
    }

    by_hotkey.insert(
        hotkey.to_string(),
        Binding {
            plugin_id: plugin_id.to_string(),
            id,
        },
    );
    by_id.insert(id, hotkey.to_string());
    Ok(())
}

fn unregister_hotkey(
    plugin_id: &str,
    hotkey: &str,
    by_hotkey: &mut HashMap<String, Binding>,
    by_id: &mut HashMap<i32, String>,
) -> Result<(), AppError> {
    let Some(binding) = by_hotkey.get(hotkey).cloned() else {
        return Ok(());
    };

    if binding.plugin_id != plugin_id {
        return Ok(());
    }

    unsafe {
        let _ = UnregisterHotKey(HWND(std::ptr::null_mut()), binding.id);
    }
    by_id.remove(&binding.id);
    by_hotkey.remove(hotkey);
    Ok(())
}

fn parse_hotkey(raw: &str) -> Result<(HOT_KEY_MODIFIERS, u32), AppError> {
    let mut mods = 0u32;
    let mut key: Option<u32> = None;

    for part in raw.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        let upper = part.to_ascii_uppercase();
        match upper.as_str() {
            "CTRL" | "CONTROL" => mods |= MOD_CONTROL.0 as u32,
            "ALT" => mods |= MOD_ALT.0 as u32,
            "SHIFT" => mods |= MOD_SHIFT.0 as u32,
            "WIN" | "META" => mods |= MOD_WIN.0 as u32,
            _ => {
                key = Some(parse_vk(&upper).ok_or_else(|| AppError::InvalidHotkey {
                    hotkey: raw.to_string(),
                })?);
            }
        }
    }

    let key = key.ok_or_else(|| AppError::InvalidHotkey {
        hotkey: raw.to_string(),
    })?;
    if mods == 0 {
        return Err(AppError::InvalidHotkey {
            hotkey: raw.to_string(),
        });
    }
    Ok((HOT_KEY_MODIFIERS(mods), key))
}

fn parse_vk(key: &str) -> Option<u32> {
    if key.len() == 1 {
        let ch = key.chars().next()?;
        if ch.is_ascii_alphanumeric() {
            return Some(ch as u32);
        }
    }

    if let Some(num) = key.strip_prefix('F').and_then(|s| s.parse::<u8>().ok()) {
        if (1..=24).contains(&num) {
            return Some((0x70 + (num as u16 - 1)) as u32);
        }
    }
    None
}

#[async_trait]
impl HotkeyHostPort for WindowsHotkeyHost {
    async fn register(&self, plugin_id: &str, hotkey: &str) -> Result<(), AppError> {
        let tx = self.ensure_started()?;
        let (resp_tx, resp_rx) = oneshot::channel();
        tx.send(Command::Register {
            plugin_id: plugin_id.to_string(),
            hotkey: hotkey.to_string(),
            resp: resp_tx,
        })
        .map_err(|e| AppError::Internal(format!("hotkey command send failed: {e}")))?;
        resp_rx
            .await
            .map_err(|e| AppError::Internal(format!("hotkey response failed: {e}")))?
    }

    async fn unregister(&self, plugin_id: &str, hotkey: &str) -> Result<(), AppError> {
        let tx = self.ensure_started()?;
        let (resp_tx, resp_rx) = oneshot::channel();
        tx.send(Command::Unregister {
            plugin_id: plugin_id.to_string(),
            hotkey: hotkey.to_string(),
            resp: resp_tx,
        })
        .map_err(|e| AppError::Internal(format!("hotkey command send failed: {e}")))?;
        resp_rx
            .await
            .map_err(|e| AppError::Internal(format!("hotkey response failed: {e}")))?
    }
}
