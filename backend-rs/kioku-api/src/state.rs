//! Semua dependency runtime yang dipakai handler HTTP Kioku.

use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;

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
            cfg,
        })
    }
}
