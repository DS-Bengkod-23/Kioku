//! Worker Rust pemroses rekaman Kioku (rewrite Tahap 1).
//!
//! Mengambil rekaman dari tabel `recordings` (bukan Celery/Redis) saat
//! `PIPELINE_ENGINE=rust`. Maks `PIPELINE_MAX_CONCURRENT` rekaman bersamaan; tiap
//! rekaman dikunci (lease) dan kuncinya diperpanjang selama diproses, jadi kalau
//! worker mati rekaman diambil ulang setelah kunci habis.
//!
//! Juga menjalankan pengingat action item harian saat `REMINDER_ENGINE=rust` (Tahap 4),
//! terlepas dari `PIPELINE_ENGINE`.
//!
//! Dan pekerjaan latar rekaman (finalize rekam langsung, sweep, hapus audio otomatis) saat
//! `recordings` ada di `GATEWAY_RUST_ROUTES` (Tahap 5).

mod config;
mod db;
mod duration;
mod errors;
mod gemini;
mod guards;
mod pipeline;
mod recordings;
mod reminders;
mod storage;

use anyhow::Result;
use config::Config;
use errors::{is_permanent, PipelineError};
use pipeline::{Ctx, Prompts};
use sqlx::postgres::PgPoolOptions;
use std::sync::Arc;
use guards::Heartbeat;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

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
    let reminders = match reminders::config_from_env()? {
        Some(rcfg) => {
            let stop = stop.clone();
            Some(tokio::spawn(async move {
                if let Err(e) = reminders::run_loop(rcfg, stop).await {
                    tracing::error!("pengingat action item berhenti: {e:#}");
                }
            }))
        }
        None => None,
    };
    let rec_jobs = match recordings::config_from_env()? {
        Some(rcfg) => {
            let stop = stop.clone();
            Some(tokio::spawn(async move {
                if let Err(e) = recordings::run(rcfg, stop).await {
                    tracing::error!("pekerjaan rekaman berhenti: {e:#}");
                }
            }))
        }
        None => None,
    };
    if cfg.engine != "rust" {
        tracing::info!("PIPELINE_ENGINE={}: worker Rust menganggur, rekaman diproses Celery", cfg.engine);
        stop.cancelled().await;
        if let Some(h) = reminders {
            let _ = h.await;
        }
        if let Some(h) = rec_jobs {
            let _ = h.await;
        }
        return Ok(());
    }
    let pool = PgPoolOptions::new()
        .max_connections(cfg.db_max_connections)
        .connect(&cfg.database_url)
        .await?;
    let ctx = Arc::new(Ctx {
        storage: storage::Storage::new(&cfg),
        gemini: gemini::Gemini::new(&cfg.gemini_base_url, &cfg.gemini_api_key, &cfg.gemini_model, cfg.upload_status_retries),
        prompts: Prompts::load(&cfg.prompts_dir)?,
        pool,
        cfg,
        cleanup: TaskTracker::new(),
    });
    tracing::info!(max_concurrent = ctx.cfg.max_concurrent, "worker Rust siap memproses rekaman");

    let slots = Arc::new(Semaphore::new(ctx.cfg.max_concurrent));
    let mut jobs = JoinSet::new();
    loop {
        while let Some(done) = jobs.try_join_next() {
            if let Err(e) = done {
                tracing::error!(error = %e, "tugas pemrosesan rekaman berhenti tidak normal (panik?)");
            }
        }
        let permit = tokio::select! {
            p = slots.clone().acquire_owned() => p?,
            _ = stop.cancelled() => break,
        };
        match db::claim(&ctx.pool, ctx.cfg.lease_seconds, ctx.cfg.max_retries).await {
            Ok(Some(job)) => {
                let (ctx, stop) = (ctx.clone(), stop.clone());
                jobs.spawn(async move {
                    handle(&ctx, job, &stop).await;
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
                tokio::select! {
                    _ = tokio::time::sleep(ctx.cfg.poll_interval) => {}
                    _ = stop.cancelled() => break,
                }
            }
        }
    }
    tracing::info!("berhenti; rekaman yang sedang diproses dikembalikan ke antrean");
    // Percobaan yang sedang jalan melihat `stop` sendiri dan mengembalikan rekamannya
    // (lihat handle). Tunggu sampai semuanya selesai, lalu pembersihan yang mereka
    // tinggalkan (mis. menghapus file audio di Gemini) sebelum proses keluar. Kalau ada
    // yang macet (mis. database tak bisa dihubungi), Docker mematikan paksa setelah 10 dtk.
    while jobs.join_next().await.is_some() {}
    ctx.cleanup.close();
    ctx.cleanup.wait().await;
    if let Some(h) = reminders {
        let _ = h.await;
    }
    if let Some(h) = rec_jobs {
        let _ = h.await;
    }
    Ok(())
}

async fn handle(ctx: &Ctx, job: db::Job, stop: &CancellationToken) {
    let id = job.recording_id;
    tracing::info!(recording = %id, attempt = job.attempt, "mulai memproses rekaman");

    // Dibatalkan heartbeat kalau kunci ternyata sudah diambil percobaan lain.
    let lost = CancellationToken::new();
    let heartbeat = {
        let pool = ctx.pool.clone();
        let lease = ctx.cfg.lease_seconds;
        let (job, lost) = (job.clone(), lost.clone());
        // Jeda dari PIPELINE_HEARTBEAT_SECONDS (dicek < lease saat start).
        Heartbeat::spawn(ctx.cfg.heartbeat, move || {
            let (pool, job, lost) = (pool.clone(), job.clone(), lost.clone());
            async move {
                match db::extend_lease(&pool, &job, lease).await {
                    Ok(true) => {}
                    Ok(false) => lost.cancel(),
                    Err(e) => tracing::warn!(recording = %job.recording_id, error = %e, "gagal memperpanjang kunci"),
                }
            }
        })
    };

    let attempt = async {
        match tokio::time::timeout(ctx.cfg.time_limit, pipeline::run_attempt(ctx, &job)).await {
            Ok(r) => r,
            Err(_) => Err(PipelineError::new(
                errors::ErrorKind::TimeLimit,
                "Batas waktu pemrosesan terlampaui (PIPELINE_SOFT_TIME_LIMIT_SECONDS)",
            )),
        }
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
        tokio::select! {
            r = attempt => r,
            _ = lost.cancelled() => Err(PipelineError::new(errors::ErrorKind::LeaseLost, "kunci diambil percobaan lain")),
            _ = stop.cancelled() => {
                drop(heartbeat);
                tracing::info!(recording = %id, "worker berhenti; rekaman dikembalikan ke antrean tanpa memakai jatah retry");
                if let Err(e) = db::give_back(&ctx.pool, &job).await {
                    tracing::error!(recording = %id, error = %e, "gagal mengembalikan rekaman; diambil ulang setelah kuncinya habis");
                }
                return;
            }
        }
    };
    drop(heartbeat);

    let result = match outcome {
        // Percobaan lain sudah memegang rekaman ini: jangan menulis apa pun.
        Err(err) if err.kind == errors::ErrorKind::LeaseLost => {
            tracing::warn!(recording = %id, attempt = job.attempt, "kunci rekaman hilang; percobaan dihentikan tanpa menulis hasil");
            return;
        }
        Ok(()) => {
            tracing::info!(recording = %id, "rekaman selesai diproses");
            db::release(&ctx.pool, &job).await
        }
        Err(err) => {
            // Python: is_final_attempt = permanen ATAU retries >= max_retries (retries = attempt − 1)
            let attempt = job.attempt.max(1) as u32;
            let final_attempt = ctx.cfg.llm_provider != "gemini" || is_permanent(&err.kind) || attempt > ctx.cfg.max_retries;
            tracing::error!(recording = %id, attempt, final_attempt, error = %err.message, "pemrosesan rekaman gagal");
            if final_attempt {
                db::mark_failed(&ctx.pool, &job, &err.message).await
            } else {
                db::schedule_retry(&ctx.pool, &job, ctx.cfg.retry_delay(attempt).as_secs()).await
            }
        }
    };
    if let Err(e) = result {
        tracing::error!(recording = %id, error = %e, "gagal mencatat hasil percobaan; kunci akan habis dan rekaman diambil ulang");
    }
}
