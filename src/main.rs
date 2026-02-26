mod application;
mod domain;
mod infrastructure;
mod ports;

use std::sync::Arc;

use anyhow::{Context, bail};
use application::AppService;
use axum_server::tls_rustls::RustlsConfig;
use infrastructure::adapters::http::{EventHub, build_router};
use infrastructure::adapters::os_windows::DefaultHotkeyHost;
use infrastructure::adapters::pair_approval::DefaultPairApproval;
use infrastructure::adapters::plugin_host::{InMemoryPluginRegistry, ProcessSelfExecutor};
use infrastructure::config::{AppConfig, PluginExecMode};
use infrastructure::observability::init_tracing;
use tracing::info;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 1) 初始化日志，再加载配置，保证启动阶段错误可追踪。
    init_tracing();
    let cfg = AppConfig::from_env();

    // 2) 启动时加载插件清单；若目录为空，回退到默认插件集合。
    let registry = InMemoryPluginRegistry::load_or_default(&cfg.plugin_root)
        .with_context(|| format!("加载插件目录失败: {}", cfg.plugin_root))?;
    let event_hub = Arc::new(EventHub::new(1024));

    // 3) 组装应用层依赖：插件注册表 + 快捷键宿主能力 + self 执行器。
    let self_executor = Arc::new(ProcessSelfExecutor::new(
        cfg.plugin_exec_timeout_ms,
        matches!(cfg.plugin_exec_mode, PluginExecMode::Persistent),
    ));
    let service = Arc::new(AppService::new_with_pair_approval(
        Arc::new(registry),
        Arc::new(DefaultHotkeyHost::with_event_publisher(event_hub.clone())),
        self_executor,
        event_hub.clone(),
        Arc::new(DefaultPairApproval),
    ));

    // 4) 启动 HTTP 适配器，暴露 API 路由。
    let app = build_router(service, event_hub, cfg.enable_debug_routes);
    let bind = format!("{}:{}", cfg.bind_addr, cfg.port);
    let addr: std::net::SocketAddr = bind
        .parse()
        .with_context(|| format!("非法监听地址: {bind}"))?;

    info!(%bind, "phone-tool-box server started");
    // 局域网默认走 HTTP；当证书与私钥同时配置时，自动升级为 HTTPS。
    match (cfg.tls_cert.as_deref(), cfg.tls_key.as_deref()) {
        (Some(cert), Some(key)) => {
            let rustls = RustlsConfig::from_pem_file(cert, key)
                .await
                .with_context(|| format!("加载 TLS 证书失败 cert={cert}, key={key}"))?;
            info!("tls enabled");
            axum_server::bind_rustls(addr, rustls)
                .serve(app.into_make_service())
                .await?;
        }
        (None, None) => {
            info!("tls disabled, serving over http");
            axum_server::bind(addr)
                .serve(app.into_make_service())
                .await?;
        }
        _ => bail!("TLS 配置不完整：请同时设置 PTB_TLS_CERT 与 PTB_TLS_KEY，或都不设置"),
    }
    Ok(())
}
