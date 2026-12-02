//! Setting worker dari environment (compose mengisinya dari root `.env`).
//!
//! Default di sini WAJIB sama dengan `backend/app/config.py`; test `defaults_match_python`
//! membandingkannya dengan `parity/oracle/oracle.json` (dihasilkan dari `Settings` Python).
//! Menambah setting: tambah di config.py + `.env.example` dulu, lalu di sini dan di
//! `RUST_SETTINGS` pada gen_oracle.py.

use anyhow::{anyhow, Context, Result};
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
    pub transcribe_timeout: Duration,
    pub extract_timeout: Duration,
    pub max_retries: u32,
    pub retry_backoff_seconds: u64,
    pub retry_backoff_max_seconds: u64,
    pub time_limit: Duration,
    pub engine: String,
    pub max_concurrent: usize,
    pub lease_seconds: i64,
    pub poll_interval: Duration,
    /// Lokasi `ml/prompts` di image (tata letak image, bukan setting `.env`).
    pub prompts_dir: String,
}

fn default_of(name: &str) -> Option<&'static str> {
    DEFAULTS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// Sama seperti pydantic-settings: nama tidak peka huruf besar/kecil, nilai env menang atas default.
fn raw(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .or_else(|| std::env::vars().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v))
        .or_else(|| default_of(name).map(str::to_string))
}

fn required(name: &str) -> Result<String> {
    raw(name).ok_or_else(|| anyhow!("{name} tidak ditemukan di environment (isi di .env)"))
}

fn parse<T: std::str::FromStr>(name: &str) -> Result<T>
where
    T::Err: std::fmt::Display,
{
    let v = required(name)?;
    v.trim().parse::<T>().map_err(|e| anyhow!("{name}={v:?} tidak valid: {e}"))
}

/// Bool gaya pydantic: true/false, 1/0, yes/no, on/off (tidak peka huruf besar/kecil).
fn parse_bool(name: &str) -> Result<bool> {
    let v = required(name)?;
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "t" | "yes" | "y" | "on" => Ok(true),
        "0" | "false" | "f" | "no" | "n" | "off" => Ok(false),
        _ => Err(anyhow!("{name}={v:?} bukan boolean")),
    }
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let engine = required("PIPELINE_ENGINE")?;
        if engine != "python" && engine != "rust" {
            return Err(anyhow!("PIPELINE_ENGINE={engine:?} harus 'python' atau 'rust'"));
        }
        Ok(Self {
            database_url: required("DATABASE_URL")?,
            minio_endpoint: required("MINIO_ENDPOINT")?,
            minio_access_key: required("MINIO_ACCESS_KEY")?,
            minio_secret_key: required("MINIO_SECRET_KEY")?,
            minio_bucket: required("MINIO_BUCKET")?,
            minio_secure: parse_bool("MINIO_SECURE")?,
            llm_provider: required("LLM_PROVIDER")?.to_lowercase(),
            gemini_api_key: required("GEMINI_API_KEY")?,
            gemini_model: required("GEMINI_MODEL")?,
            gemini_base_url: required("GEMINI_BASE_URL")?,
            file_processing_timeout: Duration::from_secs(parse("GEMINI_FILE_PROCESSING_TIMEOUT_SECONDS")?),
            file_poll_interval: Duration::from_secs(parse("GEMINI_FILE_POLL_INTERVAL_SECONDS")?),
            transcribe_timeout: Duration::from_secs(parse("LLM_TRANSCRIBE_TIMEOUT_SECONDS")?),
            extract_timeout: Duration::from_secs(parse("LLM_EXTRACT_TIMEOUT_SECONDS")?),
            max_retries: parse("PIPELINE_MAX_RETRIES")?,
            retry_backoff_seconds: parse("PIPELINE_RETRY_BACKOFF_SECONDS")?,
            retry_backoff_max_seconds: parse("PIPELINE_RETRY_BACKOFF_MAX_SECONDS")?,
            time_limit: Duration::from_secs(parse("PIPELINE_SOFT_TIME_LIMIT_SECONDS")?),
            engine,
            max_concurrent: parse::<usize>("PIPELINE_MAX_CONCURRENT")?.max(1),
            lease_seconds: parse("PIPELINE_LEASE_SECONDS")?,
            poll_interval: Duration::from_secs(parse("PIPELINE_POLL_INTERVAL_SECONDS")?),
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
    use serde_json::Value;

    #[test]
    fn defaults_match_python() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        let oracle: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let py = oracle["settings_defaults"].as_object().unwrap();
        assert_eq!(py.len(), DEFAULTS.len(), "jumlah setting beda dengan RUST_SETTINGS di gen_oracle.py");
        for (name, rust_default) in DEFAULTS {
            let want = match &py[*name] {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            assert_eq!(*rust_default, want, "default {name} beda dengan config.py");
        }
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
            transcribe_timeout: Duration::ZERO,
            extract_timeout: Duration::ZERO,
            max_retries: 3,
            retry_backoff_seconds: base,
            retry_backoff_max_seconds: max,
            time_limit: Duration::ZERO,
            engine: "rust".into(),
            max_concurrent: 3,
            lease_seconds: 300,
            poll_interval: Duration::ZERO,
            prompts_dir: String::new(),
        }
    }

    #[test]
    fn retry_delay_follows_env_backoff() {
        let c = cfg_with_backoff(60, 600);
        let got: Vec<u64> = (1..=5).map(|n| c.retry_delay(n).as_secs()).collect();
        assert_eq!(got, vec![60, 120, 240, 480, 600]);
    }
}
