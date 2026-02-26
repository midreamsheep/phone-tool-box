use std::{
    collections::{HashMap, VecDeque, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    io::{self, BufRead, Write},
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
struct Request {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    action: String,
    #[serde(default)]
    payload: Value,
}

#[derive(Debug, Serialize)]
struct Response {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    ok: bool,
    payload: Option<Value>,
    error: Option<String>,
}

const CLIPBOARD_SOURCE_HOST: &str = "windows-host";
const CLIPBOARD_SOURCE_REMOTE_DEFAULT: &str = "remote-client";
const CLIPBOARD_HASH_DEDUP_TTL_SEC: u64 = 3;

#[derive(Debug, Default)]
struct ClipboardSyncState {
    // 最近一次应用到系统剪贴板的内容 hash，用于回环抑制。
    last_applied_hash: Option<String>,
    // 宿主侧递增版本号，客户端可用于增量拉取。
    local_revision: u64,
    // 每个来源端已处理到的最大 revision（source_id + revision 去重）。
    source_revisions: HashMap<String, u64>,
    // 短窗口 hash 去重，防止高频重复回写。
    recent_hashes: VecDeque<(String, u64)>,
}

impl ClipboardSyncState {
    fn cleanup_recent_hashes(&mut self, now: u64) {
        while let Some((_, ts)) = self.recent_hashes.front() {
            if now.saturating_sub(*ts) > CLIPBOARD_HASH_DEDUP_TTL_SEC {
                let _ = self.recent_hashes.pop_front();
            } else {
                break;
            }
        }
    }

    fn seen_recent_hash(&self, hash: &str) -> bool {
        self.recent_hashes.iter().any(|(it, _)| it == hash)
    }
}

static CLIPBOARD_SYNC_STATE: OnceLock<Mutex<ClipboardSyncState>> = OnceLock::new();

/// 示例 self 插件进程。
///
/// 用途：
/// - 作为 `ProcessSelfExecutor` 的对接样例；
/// - 演示 JSON Lines 协议的最小实现。
fn main() {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(s) => s,
            Err(_) => continue,
        };

        let req: Request = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let _ = writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string(&Response {
                        id: "unknown".to_string(),
                        kind: "result".to_string(),
                        ok: false,
                        payload: None,
                        error: Some(format!("bad request json: {e}")),
                    })
                    .unwrap_or_else(|_| "{\"type\":\"result\",\"ok\":false}".to_string())
                );
                let _ = stdout.flush();
                continue;
            }
        };

        if req.kind != "call" {
            let _ = write_response(
                &mut stdout,
                Response {
                    id: req.id,
                    kind: "result".to_string(),
                    ok: false,
                    payload: None,
                    error: Some("unsupported request type".to_string()),
                },
            );
            continue;
        }

        let resp = match handle_action(&req.action, &req.payload) {
            Ok(payload) => Response {
                id: req.id,
                kind: "result".to_string(),
                ok: true,
                payload: Some(payload),
                error: None,
            },
            Err(err) => Response {
                id: req.id,
                kind: "result".to_string(),
                ok: false,
                payload: None,
                error: Some(err),
            },
        };

        let _ = write_response(&mut stdout, resp);
    }
}

fn handle_action(action: &str, payload: &Value) -> Result<Value, String> {
    match action {
        "clipboard.get" => clipboard_get(),
        "clipboard.set" => clipboard_set(payload),
        "clipboard.subscribe" => clipboard_subscribe(payload),
        "audio.get_volume" => audio_get_volume(),
        "audio.set_volume" => {
            let value = payload
                .get("value")
                .and_then(Value::as_f64)
                .ok_or_else(|| "payload.value is required".to_string())?;
            audio_set_volume(value as f32)
        }
        "audio.toggle_mute" => audio_toggle_mute(),
        "media.play_pause" | "media.previous" | "media.next" => media_control(action),
        _ => Err("unsupported action".to_string()),
    }
}

fn clipboard_get() -> Result<Value, String> {
    let text = clipboard_get_windows()?;
    let hash = text_hash(&text);
    let now = unix_now();

    // 轮询读取时，若检测到宿主端剪贴板变化则自动推进本地 revision，
    // 使客户端可基于 revision/hash 做增量同步。
    let (revision, host_changed) = {
        let mut state = clipboard_state()
            .lock()
            .map_err(|e| format!("clipboard sync state lock failed: {e}"))?;
        state.cleanup_recent_hashes(now);
        let host_changed = state.last_applied_hash.as_deref() != Some(hash.as_str());
        if host_changed {
            state.local_revision = state.local_revision.saturating_add(1);
            state.last_applied_hash = Some(hash.clone());
            state.recent_hashes.push_back((hash.clone(), now));
        }
        (state.local_revision, host_changed)
    };

    Ok(json!({
        "text": text,
        "content_hash": hash,
        "source_id": CLIPBOARD_SOURCE_HOST,
        "revision": revision,
        "host_changed": host_changed
    }))
}

fn clipboard_set(payload: &Value) -> Result<Value, String> {
    let text = payload
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| "payload.text is required".to_string())?;
    let source_id = payload
        .get("source_id")
        .and_then(Value::as_str)
        .unwrap_or(CLIPBOARD_SOURCE_REMOTE_DEFAULT)
        .to_string();
    let source_revision = payload.get("revision").and_then(Value::as_u64);
    let content_hash = payload
        .get("content_hash")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| text_hash(text));
    let now = unix_now();

    // 先做去重判断，命中则直接返回“已忽略”，避免循环回写。
    {
        let mut state = clipboard_state()
            .lock()
            .map_err(|e| format!("clipboard sync state lock failed: {e}"))?;
        state.cleanup_recent_hashes(now);

        if let Some(rev) = source_revision
            && state
                .source_revisions
                .get(&source_id)
                .is_some_and(|seen| *seen >= rev)
        {
            return Ok(json!({
                "applied": false,
                "deduped": true,
                "reason": "duplicate_revision",
                "source_id": source_id,
                "source_revision": rev,
                "content_hash": content_hash
            }));
        }

        if state.last_applied_hash.as_deref() == Some(content_hash.as_str())
            || state.seen_recent_hash(&content_hash)
        {
            return Ok(json!({
                "applied": false,
                "deduped": true,
                "reason": "duplicate_hash",
                "source_id": source_id,
                "source_revision": source_revision,
                "content_hash": content_hash
            }));
        }
    }

    // 命中“可应用”后再写系统剪贴板，避免无效系统调用。
    clipboard_set_windows(text)?;

    let local_revision = {
        let mut state = clipboard_state()
            .lock()
            .map_err(|e| format!("clipboard sync state lock failed: {e}"))?;
        state.cleanup_recent_hashes(now);
        if let Some(rev) = source_revision {
            state.source_revisions.insert(source_id.clone(), rev);
        }
        state.local_revision = state.local_revision.saturating_add(1);
        state.last_applied_hash = Some(content_hash.clone());
        state.recent_hashes.push_back((content_hash.clone(), now));
        state.local_revision
    };

    Ok(json!({
        "applied": true,
        "source_id": source_id,
        "source_revision": source_revision,
        "revision": local_revision,
        "content_hash": content_hash,
        "written": true,
        "length": text.len()
    }))
}

fn clipboard_subscribe(payload: &Value) -> Result<Value, String> {
    let last_hash = payload.get("last_hash").and_then(Value::as_str);
    let snapshot = clipboard_get()?;
    let current_hash = snapshot
        .get("content_hash")
        .and_then(Value::as_str)
        .ok_or_else(|| "snapshot missing content_hash".to_string())?;
    let changed = match last_hash {
        Some(last) => last != current_hash,
        None => true,
    };

    Ok(json!({
        "subscribed": true,
        "changed": changed,
        "snapshot": snapshot
    }))
}

fn clipboard_state() -> &'static Mutex<ClipboardSyncState> {
    CLIPBOARD_SYNC_STATE.get_or_init(|| Mutex::new(ClipboardSyncState::default()))
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn text_hash(text: &str) -> String {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(target_os = "windows")]
fn clipboard_get_windows() -> Result<String, String> {
    use std::{io, ptr, slice};

    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return Err(format!(
                "OpenClipboard failed: {}",
                io::Error::last_os_error()
            ));
        }

        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            let _ = CloseClipboard();
            return Err(format!(
                "GetClipboardData failed: {}",
                io::Error::last_os_error()
            ));
        }

        let ptr_u16 = GlobalLock(handle) as *const u16;
        if ptr_u16.is_null() {
            let _ = CloseClipboard();
            return Err(format!("GlobalLock failed: {}", io::Error::last_os_error()));
        }

        let size_bytes = GlobalSize(handle);
        let len_u16 = size_bytes / 2;
        let data = slice::from_raw_parts(ptr_u16, len_u16);
        let end = data.iter().position(|c| *c == 0).unwrap_or(data.len());
        let text = String::from_utf16_lossy(&data[..end]);

        let _ = GlobalUnlock(handle);
        let _ = CloseClipboard();
        Ok(text)
    }
}

#[cfg(not(target_os = "windows"))]
fn clipboard_get_windows() -> Result<String, String> {
    Err("clipboard actions are only supported on windows".to_string())
}

#[cfg(target_os = "windows")]
fn clipboard_set_windows(text: &str) -> Result<(), String> {
    use std::{io, mem, ptr};

    let mut utf16: Vec<u16> = text.encode_utf16().collect();
    utf16.push(0);
    let bytes = utf16.len() * mem::size_of::<u16>();

    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return Err(format!(
                "OpenClipboard failed: {}",
                io::Error::last_os_error()
            ));
        }

        if EmptyClipboard() == 0 {
            let _ = CloseClipboard();
            return Err(format!(
                "EmptyClipboard failed: {}",
                io::Error::last_os_error()
            ));
        }

        let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes);
        if handle.is_null() {
            let _ = CloseClipboard();
            return Err(format!(
                "GlobalAlloc failed: {}",
                io::Error::last_os_error()
            ));
        }

        let ptr_u16 = GlobalLock(handle) as *mut u16;
        if ptr_u16.is_null() {
            let _ = GlobalFree(handle);
            let _ = CloseClipboard();
            return Err(format!("GlobalLock failed: {}", io::Error::last_os_error()));
        }

        ptr::copy_nonoverlapping(utf16.as_ptr(), ptr_u16, utf16.len());
        let _ = GlobalUnlock(handle);

        if SetClipboardData(CF_UNICODETEXT, handle).is_null() {
            let _ = GlobalFree(handle);
            let _ = CloseClipboard();
            return Err(format!(
                "SetClipboardData failed: {}",
                io::Error::last_os_error()
            ));
        }

        let _ = CloseClipboard();
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
fn clipboard_set_windows(_text: &str) -> Result<(), String> {
    Err("clipboard actions are only supported on windows".to_string())
}

#[cfg(target_os = "windows")]
const CF_UNICODETEXT: u32 = 13;
#[cfg(target_os = "windows")]
const GMEM_MOVEABLE: usize = 0x0002;
#[cfg(target_os = "windows")]
const GMEM_ZEROINIT: usize = 0x0040;

#[cfg(target_os = "windows")]
#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(hwnd_new_owner: *mut core::ffi::c_void) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn GetClipboardData(format: u32) -> *mut core::ffi::c_void;
    fn SetClipboardData(format: u32, mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: usize, bytes: usize) -> *mut core::ffi::c_void;
    fn GlobalLock(mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    fn GlobalUnlock(mem: *mut core::ffi::c_void) -> i32;
    fn GlobalSize(mem: *mut core::ffi::c_void) -> usize;
    fn GlobalFree(mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
}

#[cfg(target_os = "windows")]
fn audio_get_volume() -> Result<Value, String> {
    let endpoint = volume_endpoint()?;
    let value = unsafe {
        endpoint
            .GetMasterVolumeLevelScalar()
            .map_err(|e| format!("GetMasterVolumeLevelScalar failed: {e}"))?
    };
    Ok(json!({ "value": (value * 100.0).round() as i32 }))
}

#[cfg(not(target_os = "windows"))]
fn audio_get_volume() -> Result<Value, String> {
    Err("audio actions are only supported on windows".to_string())
}

#[cfg(target_os = "windows")]
fn audio_set_volume(value: f32) -> Result<Value, String> {
    let endpoint = volume_endpoint()?;
    let clamped = value.clamp(0.0, 100.0) / 100.0;
    unsafe {
        endpoint
            .SetMasterVolumeLevelScalar(clamped, std::ptr::null())
            .map_err(|e| format!("SetMasterVolumeLevelScalar failed: {e}"))?;
    }
    Ok(json!({ "value": (clamped * 100.0).round() as i32 }))
}

#[cfg(not(target_os = "windows"))]
fn audio_set_volume(_value: f32) -> Result<Value, String> {
    Err("audio actions are only supported on windows".to_string())
}

#[cfg(target_os = "windows")]
fn audio_toggle_mute() -> Result<Value, String> {
    let endpoint = volume_endpoint()?;
    let mute = unsafe {
        endpoint
            .GetMute()
            .map_err(|e| format!("GetMute failed: {e}"))?
    };
    unsafe {
        endpoint
            .SetMute(!mute.as_bool(), std::ptr::null())
            .map_err(|e| format!("SetMute failed: {e}"))?;
    }
    let current = unsafe {
        endpoint
            .GetMute()
            .map_err(|e| format!("GetMute failed: {e}"))?
    };
    Ok(json!({ "mute": current.as_bool() }))
}

#[cfg(not(target_os = "windows"))]
fn audio_toggle_mute() -> Result<Value, String> {
    Err("audio actions are only supported on windows".to_string())
}

#[cfg(target_os = "windows")]
fn media_control(action: &str) -> Result<Value, String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE,
        VK_MEDIA_PREV_TRACK, keybd_event,
    };

    let vk = match action {
        "media.play_pause" => VK_MEDIA_PLAY_PAUSE,
        "media.previous" => VK_MEDIA_PREV_TRACK,
        "media.next" => VK_MEDIA_NEXT_TRACK,
        _ => return Err("unsupported media action".to_string()),
    };

    unsafe {
        keybd_event(vk.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(vk.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
    Ok(json!({ "action": action, "triggered": true }))
}

#[cfg(not(target_os = "windows"))]
fn media_control(_action: &str) -> Result<Value, String> {
    Err("media actions are only supported on windows".to_string())
}

#[cfg(target_os = "windows")]
fn volume_endpoint() -> Result<windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume, String>
{
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    };

    unsafe {
        // 当前插件进程为同步串行模型，按线程初始化 COM 即可。
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| format!("CoInitializeEx failed: {e}"))?;
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("CoCreateInstance failed: {e}"))?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| format!("GetDefaultAudioEndpoint failed: {e}"))?;
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .map_err(|e| format!("Activate IAudioEndpointVolume failed: {e}"))
    }
}

fn write_response(stdout: &mut io::Stdout, resp: Response) -> io::Result<()> {
    let line =
        serde_json::to_string(&resp).map_err(|_| io::Error::other("serialize response failed"))?;
    writeln!(stdout, "{line}")?;
    stdout.flush()?;
    Ok(())
}
