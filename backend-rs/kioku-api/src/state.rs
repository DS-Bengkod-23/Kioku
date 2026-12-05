//! Semua yang dipakai handler: setting, pool Postgres, rate limiter, verifier Google, mailer, storage.

use std::sync::Arc;

use sqlx::PgPool;

use crate::config::ApiConfig;
use crate::pdf::{font, PdfAssets};
use crate::routes::Group;
use crate::infra::{calendar::CalendarSync, db, mail::Mailer, storage::Storage};
use crate::security::{google::GoogleVerifier, ratelimit::FixedWindow};

pub struct ApiState {
    pub cfg: ApiConfig,
    pub db: PgPool,
    pub limiter: FixedWindow,
    /// Limiter portal check-in (`CHECKIN_RATE_LIMIT_PER_MINUTE`), terpisah dari limiter auth.
    pub checkin_limiter: FixedWindow,
    pub google: GoogleVerifier,
    /// Ada kalau kelompok `auth`, `profile`, `admin`, `meetings` atau `notulen` aktif.
    pub mailer: Option<Mailer>,
    /// Ada kalau kelompok `profile` aktif.
    pub storage: Option<Storage>,
    /// Ada kalau kelompok `meetings` aktif dan `GOOGLE_CALENDAR_SYNC_ENABLED`.
    pub calendar: Option<Arc<CalendarSync>>,
    /// Ada kalau kelompok `recordings` aktif (objek rekaman + potongan rekam langsung).
    pub rec_storage: Option<kioku_recording::storage::RecStorage>,
    /// Font + logo PDF notulen; ada kalau kelompok `notulen` aktif (font hilang = gateway tidak start).
    pub pdf: Option<Arc<PdfAssets>>,
    /// Klien HTTP untuk tukar kode OAuth Calendar; ada kalau kelompok `calendar` aktif.
    pub calendar_http: Option<reqwest::Client>,
}

impl ApiState {
    pub fn new(cfg: ApiConfig) -> anyhow::Result<ApiState> {
        let pool = db::pool(&cfg.database_url, cfg.db_max_connections)?;
        Ok(ApiState {
            calendar: cfg.calendar.clone().map(|c| CalendarSync::new(c, pool.clone())).transpose()?.map(Arc::new),
            db: pool,
            limiter: FixedWindow::new(cfg.auth_rate_limit_per_minute),
            checkin_limiter: FixedWindow::new(cfg.checkin_rate_limit_per_minute),
            google: GoogleVerifier::new(cfg.google_certs_url.clone(), cfg.google_client_id.clone(), cfg.google_certs_timeout),
            mailer: cfg.smtp.clone().map(|s| Mailer::new(s, cfg.app_base_url.clone(), cfg.password_reset_expire_minutes, cfg.email_verification_expire_minutes)).transpose()?,
            storage: cfg.s3.as_ref().map(Storage::new),
            rec_storage: cfg.recordings.as_ref().zip(cfg.s3.as_ref()).map(|(_, s3)| {
                kioku_recording::storage::RecStorage::new(&s3.endpoint, s3.secure, &s3.access_key, &s3.secret_key, &s3.bucket)
            }),
            pdf: if cfg.groups.contains(&Group::Notulen) {
                Some(Arc::new(PdfAssets::load(font::DEJAVU_DIR, &cfg.org_logo_path)?))
            } else {
                None
            },
            calendar_http: cfg
                .calendar_oauth
                .as_ref()
                .map(|c| reqwest::Client::builder().timeout(std::time::Duration::from_secs(c.timeout_seconds)).build())
                .transpose()?,
            cfg,
        })
    }
}
