//! Setting worker dari environment (compose mengisinya dari root `.env`).
//!
//! Default di sini WAJIB sama dengan `backend/app/config.py`; test `defaults_match_python`
//! membandingkannya dengan `parity/oracle/oracle.json` (dihasilkan dari `Settings` Python).
//! Menambah setting: tambah di config.py + `.env.example` dulu, lalu di sini dan di
//! `RUST_SETTINGS` pada gen_oracle.py.

use anyhow::{anyhow, Context, Result};
use kioku_common::env::Env;
use std::time::Duration;

/// (nama, default sebagai teks) — sama dengan config.py.
pub const DEFAULTS: &[(&str, &str)] = &[
    ("MINIO_SECURE", "false"),
    ("LLM_PROVIDER", "gemini"),
    ("GEMINI_API_KEY", ""),
    ("GEMINI_MODEL", "gemini-3.1-flash-lite"),
    ("GEMINI_BASE_URL", "https://generativelanguage.googleapis.com/"),
    ("GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS", "120"),
    ("GEMINI_FILE_POLL_INTERVAL_SECONDS", "2"),
    ("GEMINI_UPLOAD_STATUS_RETRIES", "3"),
    ("LLM_TRANSCRIBE_TIMEOUT_SECONDS", "300"),
    ("LLM_EXTRACT_TIMEOUT_SECONDS", "120"),
    ("PIPELINE_MAX_RETRIES", "3"),
    ("PIPELINE_RETRY_BACKOFF_SECONDS", "60"),
    ("PIPELINE_RETRY_BACKOFF_MAX_SECONDS", "600"),
    ("PIPELINE_SOFT_TIME_LIMIT_SECONDS", "10800"),
    ("PIPELINE_ENGINE", "python"),
    ("PIPELINE_MAX_CONCURRENT", "3"),
    ("PIPELINE_LEASE_SECONDS", "300"),
    ("PIPELINE_POLL_INTERVAL_SECONDS", "5"),
    ("PIPELINE_HEARTBEAT_SECONDS", "100"),
    ("PIPELINE_DB_MAX_CONNECTIONS", "5"),
    ("REMINDER_DB_MAX_CONNECTIONS", "2"),
    // Pengingat action item (Tahap 4, lihat reminders.rs)
    ("REMINDER_ENGINE", "python"),
    ("ACTION_ITEM_REMINDER_HOUR_UTC", "8"),
    ("SMTP_USER", ""),
    ("SMTP_PASSWORD", ""),
    ("SMTP_USE_TLS", "false"),
    ("APP_BASE_URL", "http://localhost:3000"),
    // Pekerjaan rekaman (Tahap 5, lihat recordings.rs)
    ("GATEWAY_RUST_ROUTES", ""),
    ("MAX_UPLOAD_SIZE_MB", "200"),
    ("MAX_AUDIO_DURATION_HOURS", "2"),
    ("OPENAI_TRANSCRIBE_MAX_UPLOAD_MB", "25"),
    ("RECORDING_SESSION_ABANDON_MINUTES", "10"),
    ("RECORDING_FINALIZE_STALE_MINUTES", "30"),
    ("RECORDING_FAILED_RETENTION_HOURS", "24"),
    ("RECORDING_SWEEP_INTERVAL_MINUTES", "5"),
    ("RECORDING_OUTPUT_SAMPLE_RATE", "16000"),
    ("RECORDING_OUTPUT_BITRATE_KBPS", "48"),
    ("RECORDING_AUDIO_RETENTION_DAYS", "30"),
    ("RECORDING_WORKER_DB_MAX_CONNECTIONS", "3"),
];

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub minio_endpoint: String,
    pub minio_access_key: String,
    pub minio_secret_key: String,
    pub minio_bucket: String,
    pub minio_secure: bool,
    pub llm_provider: String,
    pub gemini_api_key: String,
    pub gemini_model: String,
    pub gemini_base_url: String,
    /// Batas tunggu file Gemini keluar dari state PROCESSING, dan jeda antar-cek.
    pub file_processing_timeout: Duration,
    pub file_poll_interval: Duration,
    /// `GEMINI_UPLOAD_STATUS_RETRIES` (≥ 1).
    pub upload_status_retries: u32,
    pub transcribe_timeout: Duration,
    pub extract_timeout: Duration,
    pub max_retries: u32,
    pub retry_backoff_seconds: u64,
    pub retry_backoff_max_seconds: u64,
    pub time_limit: Duration,
    pub engine: String,
    pub max_concurrent: usize,
    /// `PIPELINE_DB_MAX_CONNECTIONS`, selalu ≥ max_concurrent + 2.
    pub db_max_connections: u32,
    pub lease_seconds: i64,
    pub poll_interval: Duration,
    /// Jeda perpanjangan kunci (`PIPELINE_HEARTBEAT_SECONDS`), selalu < lease.
    pub heartbeat: Duration,
    /// Lokasi `ml/prompts` di image (tata letak image, bukan setting `.env`).
    pub prompts_dir: String,
}

const ENV: Env = Env { defaults: DEFAULTS };

/// Detik yang wajib ≥ 1 (`Field(ge=1)` di config.py).
fn positive_secs(name: &str) -> Result<Duration> {
    match ENV.parse::<u64>(name)? {
        0 => Err(anyhow!("{name} harus minimal 1")),
        secs => Ok(Duration::from_secs(secs)),
    }
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let engine = ENV.required("PIPELINE_ENGINE")?;
        if engine != "python" && engine != "rust" {
            return Err(anyhow!("PIPELINE_ENGINE={engine:?} harus 'python' atau 'rust'"));
        }
        let lease_seconds: i64 = ENV.parse("PIPELINE_LEASE_SECONDS")?;
        let heartbeat = positive_secs("PIPELINE_HEARTBEAT_SECONDS")?;
        let max_concurrent = ENV.parse::<usize>("PIPELINE_MAX_CONCURRENT")?.max(1);
        let db_max_connections: u32 = ENV.parse("PIPELINE_DB_MAX_CONNECTIONS")?;
        if (db_max_connections as usize) < max_concurrent + 2 {
            return Err(anyhow!(
                "PIPELINE_DB_MAX_CONNECTIONS={db_max_connections} minimal PIPELINE_MAX_CONCURRENT + 2 = {} (satu koneksi per rekaman, plus pengambil antrean dan heartbeat)",
                max_concurrent + 2
            ));
        }
        if heartbeat.as_secs() as i64 >= lease_seconds {
            return Err(anyhow!(
                "PIPELINE_HEARTBEAT_SECONDS={} harus lebih kecil dari PIPELINE_LEASE_SECONDS={lease_seconds}, kalau tidak kunci rekaman habis sebelum sempat diperpanjang",
                heartbeat.as_secs()
            ));
        }
        Ok(Self {
            database_url: ENV.required("DATABASE_URL")?,
            minio_endpoint: ENV.required("MINIO_ENDPOINT")?,
            minio_access_key: ENV.required("MINIO_ACCESS_KEY")?,
            minio_secret_key: ENV.required("MINIO_SECRET_KEY")?,
            minio_bucket: ENV.required("MINIO_BUCKET")?,
            minio_secure: ENV.parse_bool("MINIO_SECURE")?,
            llm_provider: ENV.required("LLM_PROVIDER")?.to_lowercase(),
            gemini_api_key: ENV.required("GEMINI_API_KEY")?,
            gemini_model: ENV.required("GEMINI_MODEL")?,
            gemini_base_url: ENV.required("GEMINI_BASE_URL")?,
            file_processing_timeout: Duration::from_secs(ENV.parse("GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS")?),
            file_poll_interval: positive_secs("GEMINI_FILE_POLL_INTERVAL_SECONDS")?,
            upload_status_retries: ENV.parse::<u32>("GEMINI_UPLOAD_STATUS_RETRIES")?.max(1),
            transcribe_timeout: Duration::from_secs(ENV.parse("LLM_TRANSCRIBE_TIMEOUT_SECONDS")?),
            extract_timeout: Duration::from_secs(ENV.parse("LLM_EXTRACT_TIMEOUT_SECONDS")?),
            max_retries: ENV.parse("PIPELINE_MAX_RETRIES")?,
            retry_backoff_seconds: ENV.parse("PIPELINE_RETRY_BACKOFF_SECONDS")?,
            retry_backoff_max_seconds: ENV.parse("PIPELINE_RETRY_BACKOFF_MAX_SECONDS")?,
            time_limit: Duration::from_secs(ENV.parse("PIPELINE_SOFT_TIME_LIMIT_SECONDS")?),
            engine,
            max_concurrent,
            db_max_connections,
            lease_seconds,
            heartbeat,
            poll_interval: Duration::from_secs(ENV.parse("PIPELINE_POLL_INTERVAL_SECONDS")?),
            prompts_dir: std::env::var("PROMPTS_DIR").context("PROMPTS_DIR belum diset (lihat Dockerfile)")?,
        })
    }

    /// Jeda sebelum percobaan ke-`attempt` (1 = retry pertama): BACKOFF × 2^(n−1), maks BACKOFF_MAX.
    /// Mengikuti setting `.env` (keputusan user); Celery Python memakai 180 dtk tetap.
    pub fn retry_delay(&self, attempt: u32) -> Duration {
        let exp = attempt.saturating_sub(1).min(32);
        let secs = self.retry_backoff_seconds.saturating_mul(1u64 << exp);
        Duration::from_secs(secs.min(self.retry_backoff_max_seconds))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_python() {
        kioku_common::oracle::assert_defaults_match(DEFAULTS);
    }

    fn cfg_with_backoff(base: u64, max: u64) -> Config {
        Config {
            database_url: String::new(),
            minio_endpoint: String::new(),
            minio_access_key: String::new(),
            minio_secret_key: String::new(),
            minio_bucket: String::new(),
            minio_secure: false,
            llm_provider: "gemini".into(),
            gemini_api_key: String::new(),
            gemini_model: String::new(),
            gemini_base_url: String::new(),
            file_processing_timeout: Duration::ZERO,
            file_poll_interval: Duration::ZERO,
            upload_status_retries: 3,
            transcribe_timeout: Duration::ZERO,
            extract_timeout: Duration::ZERO,
            max_retries: 3,
            retry_backoff_seconds: base,
            retry_backoff_max_seconds: max,
            time_limit: Duration::ZERO,
            engine: "rust".into(),
            max_concurrent: 3,
            db_max_connections: 5,
            lease_seconds: 300,
            heartbeat: Duration::from_secs(100),
            poll_interval: Duration::ZERO,
            prompts_dir: String::new(),
        }
    }

    #[test]
    fn zero_file_poll_interval_is_rejected() {
        // Sama dengan Field(ge=1) di config.py: dengan 0 loop tunggu file Gemini tidak pernah maju.
        std::env::set_var("GEMINI_FILE_POLL_INTERVAL_SECONDS", "0");
        let err = positive_secs("GEMINI_FILE_POLL_INTERVAL_SECONDS").unwrap_err();
        std::env::remove_var("GEMINI_FILE_POLL_INTERVAL_SECONDS");
        assert!(err.to_string().contains("GEMINI_FILE_POLL_INTERVAL_SECONDS"), "{err}");
        assert_eq!(positive_secs("GEMINI_FILE_POLL_INTERVAL_SECONDS").unwrap(), Duration::from_secs(2));
    }

    #[test]
    fn retry_delay_follows_env_backoff() {
        let c = cfg_with_backoff(60, 600);
        let got: Vec<u64> = (1..=5).map(|n| c.retry_delay(n).as_secs()).collect();
        assert_eq!(got, vec![60, 120, 240, 480, 600]);
    }
}
