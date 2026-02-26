#[derive(Debug, Clone)]
pub struct AppConfig {
    pub bind_addr: String,
    pub port: u16,
    pub plugin_root: String,
    pub enable_debug_routes: bool,
    pub tls_cert: Option<String>,
    pub tls_key: Option<String>,
    pub plugin_exec_timeout_ms: u64,
    pub plugin_exec_mode: PluginExecMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginExecMode {
    OneShot,
    Persistent,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let bind_addr = std::env::var("PTB_BIND_ADDR").unwrap_or_else(|_| "0.0.0.0".to_string());
        let port = std::env::var("PTB_PORT")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(8443);
        let plugin_root =
            std::env::var("PTB_PLUGIN_ROOT").unwrap_or_else(|_| "plugins".to_string());
        let enable_debug_routes = std::env::var("PTB_ENABLE_DEBUG_ROUTES")
            .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "on"))
            .unwrap_or(false);
        let tls_cert = std::env::var("PTB_TLS_CERT").ok().filter(|s| !s.is_empty());
        let tls_key = std::env::var("PTB_TLS_KEY").ok().filter(|s| !s.is_empty());
        let plugin_exec_timeout_ms = std::env::var("PTB_PLUGIN_EXEC_TIMEOUT_MS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1500);
        let plugin_exec_mode = match std::env::var("PTB_PLUGIN_EXEC_MODE")
            .unwrap_or_else(|_| "persistent".to_string())
            .to_ascii_lowercase()
            .as_str()
        {
            "oneshot" => PluginExecMode::OneShot,
            _ => PluginExecMode::Persistent,
        };
        Self {
            bind_addr,
            port,
            plugin_root,
            enable_debug_routes,
            tls_cert,
            tls_key,
            plugin_exec_timeout_ms,
            plugin_exec_mode,
        }
    }
}
