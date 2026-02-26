#[cfg(not(target_os = "windows"))]
mod hotkey_host;
#[cfg(target_os = "windows")]
mod windows_hotkey_host;

#[cfg(not(target_os = "windows"))]
pub use hotkey_host::InMemoryHotkeyHost as DefaultHotkeyHost;
#[cfg(target_os = "windows")]
pub use windows_hotkey_host::WindowsHotkeyHost as DefaultHotkeyHost;
