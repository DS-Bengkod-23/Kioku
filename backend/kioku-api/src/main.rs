//! Entrypoint server HTTP `kioku-api` di port 8000.
//!
//! Urutan startup:
//! 1. Baca konfigurasi dari environment
//! 2. Buka koneksi PostgreSQL & jalankan migrasi skema `sqlx` (gagal = proses berhenti)
//! 3. Jalankan auto-seeder `SUPERADMIN_*` / `ADMIN_*` (idempoten & non-fatal)
//! 4. Inisialisasi state aplikasi & layani HTTP di `0.0.0.0:8000` sampai `SIGTERM`/`SIGINT`

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{Context, Result};
use kioku_api::config::ApiConfig;
use kioku_api::infra::{db, seed};
use kioku_api::state::ApiState;
use sqlx::postgres::PgPoolOptions;

const LISTEN: &str = "0.0.0.0:8000";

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

    let cfg = ApiConfig::from_env()?;
    let pool = PgPoolOptions::new()
        .max_connections(cfg.db_max_connections)
        .connect(&cfg.database_url)
        .await
        .context("gagal terhubung ke PostgreSQL")?;

    db::migrate(&pool).await?;
    seed::run_seed_from_env(&pool).await;

    let state = Arc::new(ApiState::with_pool(cfg, pool)?);
    let shutdown_state = state.clone();
    let listener = tokio::net::TcpListener::bind(LISTEN).await.with_context(|| format!("bind {LISTEN}"))?;
    tracing::info!("kioku-api siap melayani di {LISTEN}");

    axum::serve(
        listener,
        kioku_api::http::app(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    if !shutdown_state.shutdown_bg(std::time::Duration::from_secs(8)).await {
        tracing::warn!("kioku-api berhenti sebelum seluruh task latar selesai (timeout 8 detik)");
    }

    tracing::info!("kioku-api berhenti");
    Ok(())
}
