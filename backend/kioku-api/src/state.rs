//! Semua dependency runtime yang dipakai handler HTTP Kioku.

use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use tokio_util::task::TaskTracker;

use crate::config::ApiConfig;
use crate::infra::{calendar::CalendarSync, db, mail::Mailer, storage::Storage};
use crate::pdf::{font, PdfAssets};
use crate::security::{google::GoogleVerifier, ratelimit::FixedWindow};

pub struct ApiState {
    pub cfg: ApiConfig,
    pub db: PgPool,
    pub limiter: FixedWindow,
    pub checkin_limiter: FixedWindow,
    pub google: GoogleVerifier,
    pub mailer: Mailer,
    pub storage: Storage,
    pub calendar: Option<Arc<CalendarSync>>,
    pub rec_storage: kioku_recording::storage::RecStorage,
    pub pdf: Arc<PdfAssets>,
    pub calendar_http: reqwest::Client,
    pub bg_tasks: TaskTracker,
}

impl ApiState {
    pub fn new(cfg: ApiConfig) -> anyhow::Result<ApiState> {
        let pool = db::pool(&cfg.database_url, cfg.db_max_connections)?;
        Self::with_pool(cfg, pool)
    }

    pub fn with_pool(cfg: ApiConfig, pool: PgPool) -> anyhow::Result<ApiState> {
        Ok(ApiState {
            calendar: cfg.calendar.clone().map(|c| CalendarSync::new(c, pool.clone())).transpose()?.map(Arc::new),
            db: pool,
            limiter: FixedWindow::new(cfg.auth_rate_limit_per_minute),
            checkin_limiter: FixedWindow::new(cfg.checkin_rate_limit_per_minute),
            google: GoogleVerifier::new(cfg.google_certs_url.clone(), cfg.google_client_id.clone(), cfg.google_certs_timeout),
            mailer: Mailer::new(
                cfg.smtp.clone(),
                cfg.app_base_url.clone(),
                cfg.password_reset_expire_minutes,
                cfg.email_verification_expire_minutes,
            )?,
            storage: Storage::new(&cfg.s3),
            rec_storage: kioku_recording::storage::RecStorage::new(
                &cfg.s3.endpoint,
                cfg.s3.secure,
                &cfg.s3.access_key,
                &cfg.s3.secret_key,
                &cfg.s3.bucket,
            ),
            pdf: Arc::new(PdfAssets::load(font::DEJAVU_DIR, &cfg.org_logo_path)?),
            calendar_http: reqwest::Client::builder()
                .timeout(Duration::from_secs(cfg.calendar_oauth.timeout_seconds))
                .build()?,
            bg_tasks: TaskTracker::new(),
            cfg,
        })
    }

    pub fn spawn_bg<F>(&self, fut: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        self.bg_tasks.spawn(fut);
    }

    pub async fn shutdown_bg(&self, timeout: Duration) -> bool {
        shutdown_tracker(&self.bg_tasks, timeout).await
    }
}

/// Menutup antrean task latar belakang dan menunggu hingga selesai atau timeout tercapai.
pub async fn shutdown_tracker(tracker: &TaskTracker, timeout: Duration) -> bool {
    tracker.close();
    tokio::time::timeout(timeout, tracker.wait()).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[tokio::test]
    async fn shutdown_tracker_waits_for_inflight_background_task() {
        let tracker = TaskTracker::new();
        let done = Arc::new(AtomicBool::new(false));
        let flag = done.clone();
        tracker.spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            flag.store(true, Ordering::SeqCst);
        });
        assert!(shutdown_tracker(&tracker, Duration::from_secs(1)).await);
        assert!(done.load(Ordering::SeqCst), "shutdown harus menunggu task selesai");
    }

    #[tokio::test]
    async fn shutdown_tracker_returns_false_when_timeout_elapses() {
        let tracker = TaskTracker::new();
        tracker.spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
        });
        assert!(!shutdown_tracker(&tracker, Duration::from_millis(15)).await);
    }
}
