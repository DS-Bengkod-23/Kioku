//! Gateway Kioku di port 8000 (rewrite Rust Tahap 2). Lihat `lib.rs`.

use anyhow::{Context, Result};
use kioku_gateway::config::Config;
use kioku_gateway::proxy::{app, build_upstream, AppState};
use std::net::SocketAddr;
use std::sync::Arc;

/// Port di dalam container (tata letak image, bukan setting `.env`; port host diatur compose).
const LISTEN: &str = "0.0.0.0:8000";

/// Berhenti saat SIGTERM (`docker stop`) atau SIGINT (Ctrl+C). Tanpa SIGTERM, Docker
/// menunggu 10 dtk lalu mematikan paksa (exit 137) setiap restart.
async fn shutdown_signal() {
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("tidak bisa memasang handler SIGTERM");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();
    let cfg = Config::from_env()?;
    tracing::info!(
        "gateway di {LISTEN}: GATEWAY_RUST_ROUTES={:?}, sisanya diteruskan ke {}",
        cfg.rust_routes,
        cfg.upstream_url
    );
    let api_groups: Vec<_> = cfg.rust_routes.iter().filter_map(|g| g.api_group()).collect();
    let api = match kioku_api::ApiConfig::from_env(&api_groups)? {
        Some(api_cfg) => Some(Arc::new(kioku_api::ApiState::new(api_cfg)?)),
        None => None,
    };
    let upstream = build_upstream(&cfg);
    let listener = tokio::net::TcpListener::bind(LISTEN).await.with_context(|| format!("bind {LISTEN}"))?;
    axum::serve(listener, app(AppState { cfg: Arc::new(cfg), upstream, api }).into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    tracing::info!("gateway berhenti");
    Ok(())
}
