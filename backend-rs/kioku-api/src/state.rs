//! Semua yang dipakai handler: setting, pool Postgres, rate limiter, verifier Google, mailer, storage.

use sqlx::PgPool;

use crate::config::ApiConfig;
use crate::infra::{db, mail::Mailer, storage::Storage};
use crate::security::{google::GoogleVerifier, ratelimit::FixedWindow};

pub struct ApiState {
    pub cfg: ApiConfig,
    pub db: PgPool,
    pub limiter: FixedWindow,
    pub google: GoogleVerifier,
    /// Ada kalau kelompok `admin` aktif.
    pub mailer: Option<Mailer>,
    /// Ada kalau kelompok `profile` aktif.
    pub storage: Option<Storage>,
}

impl ApiState {
    pub fn new(cfg: ApiConfig) -> anyhow::Result<ApiState> {
        Ok(ApiState {
            db: db::pool(&cfg.database_url, cfg.db_max_connections)?,
            limiter: FixedWindow::new(cfg.auth_rate_limit_per_minute),
            google: GoogleVerifier::new(cfg.google_certs_url.clone(), cfg.google_client_id.clone()),
            mailer: cfg.smtp.clone().map(|s| Mailer::new(s, cfg.app_base_url.clone(), cfg.password_reset_expire_minutes)).transpose()?,
            storage: cfg.s3.as_ref().map(Storage::new),
            cfg,
        })
    }
}
