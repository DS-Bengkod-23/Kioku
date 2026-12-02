//! Worker Rust pemroses rekaman Kioku (rewrite Tahap 1).
//!
//! Mengambil rekaman dari tabel `recordings` (bukan Celery/Redis) saat
//! `PIPELINE_ENGINE=rust`. Maks `PIPELINE_MAX_CONCURRENT` rekaman bersamaan; tiap
//! rekaman dikunci (lease) dan kuncinya diperpanjang selama diproses, jadi kalau
//! worker mati rekaman diambil ulang setelah kunci habis.

mod config;
mod db;
mod duration;
mod errors;
mod gemini;
mod pipeline;
mod pycompat;
mod storage;

use anyhow::Result;
use config::Config;
use errors::{is_permanent, PipelineError};
use pipeline::{Ctx, Prompts};
use sqlx::postgres::PgPoolOptions;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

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
    let stop = CancellationToken::new();
    {
        let stop = stop.clone();
        tokio::spawn(async move {
            shutdown_signal().await;
            stop.cancel();
        });
    }
    if cfg.engine != "rust" {
        tracing::info!("PIPELINE_ENGINE={}: worker Rust menganggur, rekaman diproses Celery", cfg.engine);
        stop.cancelled().await;
        return Ok(());
    }
    let pool = PgPoolOptions::new()
        .max_connections(cfg.max_concurrent as u32 + 2)
        .connect(&cfg.database_url)
        .await?;
    let ctx = Arc::new(Ctx {
        storage: storage::Storage::new(&cfg),
        gemini: gemini::Gemini::new(&cfg.gemini_base_url, &cfg.gemini_api_key, &cfg.gemini_model),
        prompts: Prompts::load(&cfg.prompts_dir)?,
        pool,
        cfg,
    });
    tracing::info!(max_concurrent = ctx.cfg.max_concurrent, "worker Rust siap memproses rekaman");

    let slots = Arc::new(Semaphore::new(ctx.cfg.max_concurrent));
    loop {
        let permit = tokio::select! {
            p = slots.clone().acquire_owned() => p?,
            _ = stop.cancelled() => break,
        };
        match db::claim(&ctx.pool, ctx.cfg.lease_seconds).await {
            Ok(Some(job)) => {
                let ctx = ctx.clone();
                tokio::spawn(async move {
                    handle(&ctx, job).await;
                    drop(permit);
                });
            }
            Ok(None) => {
                drop(permit);
                tokio::select! {
                    _ = tokio::time::sleep(ctx.cfg.poll_interval) => {}
                    _ = stop.cancelled() => break,
                }
            }
            Err(e) => {
                drop(permit);
                tracing::error!(error = %e, "gagal mengambil antrean");
                tokio::time::sleep(ctx.cfg.poll_interval).await;
            }
        }
    }
    tracing::info!("berhenti; rekaman yang sedang diproses akan diambil ulang setelah kuncinya habis");
    Ok(())
}

async fn handle(ctx: &Ctx, job: db::Job) {
    let id = job.recording_id;
    tracing::info!(recording = %id, attempt = job.attempt, "mulai memproses rekaman");

    let heartbeat = {
        let pool = ctx.pool.clone();
        let lease = ctx.cfg.lease_seconds;
        let every = Duration::from_secs((lease / 3).max(1) as u64);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                if let Err(e) = db::extend_lease(&pool, id, lease).await {
                    tracing::warn!(recording = %id, error = %e, "gagal memperpanjang kunci");
                }
            }
        })
    };

    let outcome = if ctx.cfg.llm_provider != "gemini" {
        Err(PipelineError::new(
            errors::ErrorKind::InputInvalid,
            format!(
                "LLM_PROVIDER={} belum didukung worker Rust; set PIPELINE_ENGINE=python",
                ctx.cfg.llm_provider
            ),
        ))
    } else {
        match tokio::time::timeout(ctx.cfg.time_limit, pipeline::run_attempt(ctx, &job)).await {
            Ok(r) => r,
            Err(_) => Err(PipelineError::new(
                errors::ErrorKind::TimeLimit,
                "Batas waktu pemrosesan terlampaui (PIPELINE_SOFT_TIME_LIMIT_SECONDS)",
            )),
        }
    };
    heartbeat.abort();

    let result = match outcome {
        Ok(()) => {
            tracing::info!(recording = %id, "rekaman selesai diproses");
            db::release(&ctx.pool, id).await
        }
        Err(err) => {
            // Python: is_final_attempt = permanen ATAU retries >= max_retries (retries = attempt − 1)
            let attempt = job.attempt.max(1) as u32;
            let final_attempt = ctx.cfg.llm_provider != "gemini" || is_permanent(&err.kind) || attempt > ctx.cfg.max_retries;
            tracing::error!(recording = %id, attempt, final_attempt, error = %err.message, "pemrosesan rekaman gagal");
            if final_attempt {
                db::mark_failed(&ctx.pool, id, &err.message).await
            } else {
                db::schedule_retry(&ctx.pool, id, ctx.cfg.retry_delay(attempt).as_secs()).await
            }
        }
    };
    if let Err(e) = result {
        tracing::error!(recording = %id, error = %e, "gagal mencatat hasil percobaan; kunci akan habis dan rekaman diambil ulang");
    }
}
