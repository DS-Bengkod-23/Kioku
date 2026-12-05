//! Setting gateway dari environment (compose mengisinya dari root `.env`).
//!
//! Default di sini WAJIB sama dengan `backend/app/config.py`; test `defaults_match_python`
//! membandingkannya dengan `parity/oracle/oracle.json`. Menambah setting: config.py +
//! `.env.example` dulu, lalu di sini dan di `RUST_SETTINGS` pada gen_oracle.py.

use crate::routes::RouteGroup;
use anyhow::{anyhow, Result};
use ipnet::IpNet;
use kioku_common::env::Env;
use serde::Serialize;
use std::net::IpAddr;
use std::time::Duration;

/// (nama, default sebagai teks) — sama dengan config.py.
pub const DEFAULTS: &[(&str, &str)] = &[
    ("GATEWAY_RUST_ROUTES", ""),
    ("GATEWAY_UPSTREAM_URL", "http://backend-api:8000"),
    ("GATEWAY_UPSTREAM_CONNECT_TIMEOUT_SECONDS", "5"),
    ("GATEWAY_UPSTREAM_POOL_IDLE_SECONDS", "3"),
    ("GATEWAY_TRUSTED_PROXIES", ""),
    ("APP_ENV", "development"),
    ("CORS_ORIGINS", "http://localhost:3000"),
    ("MAX_UPLOAD_SIZE_MB", "200"),
    ("ALLOWED_AUDIO_FORMATS", "mp3,mp4,wav,m4a"),
    ("AVATAR_MAX_SIZE_MB", "5"),
    ("RECORDING_POLL_INTERVAL_SECONDS", "3"),
    ("RECORDING_POLL_MAX_MINUTES", "60"),
    ("RECORDING_CHUNK_SECONDS", "10"),
    ("MAX_AUDIO_DURATION_HOURS", "2"),
    ("RECORDING_AUDIO_RETENTION_DAYS", "30"),
];

const ENV: Env = Env { defaults: DEFAULTS };

#[derive(Debug, Clone)]
pub struct Config {
    pub rust_routes: Vec<RouteGroup>,
    /// Tanpa '/' di akhir.
    pub upstream_url: String,
    pub upstream_connect_timeout: Duration,
    pub upstream_pool_idle: Duration,
    pub trusted_proxies: Vec<IpNet>,
    pub app_env: String,
    pub cors_origins: Vec<String>,
    pub public: PublicConfig,
}

/// Isi `GET /api/v1/config` (`PublicConfigResponse` di Python). Urutan field = urutan
/// JSON FastAPI; jangan diubah.
#[derive(Debug, Clone, Serialize)]
pub struct PublicConfig {
    pub max_upload_size_mb: i64,
    pub allowed_audio_formats: Vec<String>,
    pub avatar_max_size_mb: i64,
    pub recording_poll_interval_seconds: i64,
    pub recording_poll_max_minutes: i64,
    pub recording_chunk_seconds: i64,
    pub max_audio_duration_hours: i64,
    pub recording_audio_retention_days: i64,
}

/// `[x.strip() for x in s.split(",")]` Python — elemen kosong tetap ada.
pub fn py_split_list(s: &str) -> Vec<String> {
    s.split(',').map(|x| kioku_common::pycompat::py_strip(x).to_string()).collect()
}

/// Daftar setting khusus gateway: sama dengan `py_split_list`, tapi elemen kosong dibuang.
fn non_empty_items(name: &str) -> Result<Vec<String>> {
    Ok(py_split_list(&ENV.required(name)?).into_iter().filter(|x| !x.is_empty()).collect())
}

fn parse_proxy(item: &str) -> Result<IpNet> {
    item.parse::<IpNet>()
        .or_else(|_| item.parse::<IpAddr>().map(IpNet::from))
        .map_err(|_| anyhow!("GATEWAY_TRUSTED_PROXIES: {item:?} bukan IP atau CIDR"))
}

impl Config {
    pub fn from_env() -> Result<Config> {
        let rust_routes: Vec<RouteGroup> = non_empty_items("GATEWAY_RUST_ROUTES")?
            .iter()
            .map(|g| g.parse::<RouteGroup>().map_err(|e| anyhow!("GATEWAY_RUST_ROUTES: {e}")))
            .collect::<Result<_>>()?;
        // Hanya worker Rust yang menghapus audio: tanpa `recordings` tidak ada yang dihapus.
        let recording_audio_retention_days =
            if rust_routes.contains(&RouteGroup::Recordings) { ENV.parse("RECORDING_AUDIO_RETENTION_DAYS")? } else { 0 };
        let trusted_proxies =
            non_empty_items("GATEWAY_TRUSTED_PROXIES")?.iter().map(|p| parse_proxy(p)).collect::<Result<_>>()?;
        Ok(Config {
            rust_routes,
            upstream_url: ENV.required("GATEWAY_UPSTREAM_URL")?.trim_end_matches('/').to_string(),
            upstream_connect_timeout: Duration::from_secs(ENV.parse("GATEWAY_UPSTREAM_CONNECT_TIMEOUT_SECONDS")?),
            upstream_pool_idle: Duration::from_secs(ENV.parse("GATEWAY_UPSTREAM_POOL_IDLE_SECONDS")?),
            trusted_proxies,
            app_env: ENV.required("APP_ENV")?,
            cors_origins: py_split_list(&ENV.required("CORS_ORIGINS")?),
            public: PublicConfig {
                max_upload_size_mb: ENV.parse("MAX_UPLOAD_SIZE_MB")?,
                allowed_audio_formats: py_split_list(&ENV.required("ALLOWED_AUDIO_FORMATS")?),
                avatar_max_size_mb: ENV.parse("AVATAR_MAX_SIZE_MB")?,
                recording_poll_interval_seconds: ENV.parse("RECORDING_POLL_INTERVAL_SECONDS")?,
                recording_poll_max_minutes: ENV.parse("RECORDING_POLL_MAX_MINUTES")?,
                recording_chunk_seconds: ENV.parse("RECORDING_CHUNK_SECONDS")?,
                max_audio_duration_hours: ENV.parse("MAX_AUDIO_DURATION_HOURS")?,
                recording_audio_retention_days,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Test yang mengubah env tidak boleh jalan bersamaan.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn with_env<T>(vars: &[(&str, &str)], f: impl FnOnce() -> T) -> T {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        for (k, v) in vars {
            std::env::set_var(k, v);
        }
        let out = f();
        for (k, _) in vars {
            std::env::remove_var(k);
        }
        out
    }

    #[test]
    fn defaults_match_python() {
        kioku_common::oracle::assert_defaults_match(DEFAULTS);
    }

    #[test]
    fn py_split_list_keeps_empty_items_like_python() {
        assert_eq!(py_split_list("mp3,,wav "), vec!["mp3", "", "wav"]);
        assert_eq!(py_split_list(""), vec![""]);
    }

    #[test]
    fn unknown_route_group_is_rejected() {
        let err = with_env(&[("GATEWAY_RUST_ROUTES", "health,konfig")], Config::from_env).unwrap_err();
        assert!(err.to_string().contains("konfig"), "{err}");
    }

    #[test]
    fn empty_route_list_means_pure_proxy() {
        let cfg = with_env(&[("GATEWAY_RUST_ROUTES", " , ")], Config::from_env).unwrap();
        assert!(cfg.rust_routes.is_empty());
        let cfg = with_env(&[("GATEWAY_RUST_ROUTES", "config, health")], Config::from_env).unwrap();
        assert_eq!(cfg.rust_routes, vec![RouteGroup::Config, RouteGroup::Health]);
    }

    #[test]
    fn audio_retention_is_reported_only_when_rust_deletes_audio() {
        let cfg = with_env(&[("GATEWAY_RUST_ROUTES", "config")], Config::from_env).unwrap();
        assert_eq!(cfg.public.recording_audio_retention_days, 0);
        let cfg = with_env(&[("GATEWAY_RUST_ROUTES", "config,recordings")], Config::from_env).unwrap();
        assert_eq!(cfg.public.recording_audio_retention_days, 30);
    }

    #[test]
    fn invalid_trusted_proxy_is_rejected() {
        let err = with_env(&[("GATEWAY_TRUSTED_PROXIES", "10.0.0.0/8,bukan-ip")], Config::from_env).unwrap_err();
        assert!(err.to_string().contains("bukan-ip"), "{err}");
        let cfg = with_env(&[("GATEWAY_TRUSTED_PROXIES", "172.18.0.5, 10.0.0.0/8")], Config::from_env).unwrap();
        assert_eq!(cfg.trusted_proxies, vec!["172.18.0.5/32".parse::<IpNet>().unwrap(), "10.0.0.0/8".parse().unwrap()]);
    }

    #[test]
    fn defaults_build_public_config_like_python() {
        let cfg = with_env(&[], Config::from_env).unwrap();
        assert_eq!(cfg.upstream_url, "http://backend-api:8000");
        assert_eq!(cfg.cors_origins, vec!["http://localhost:3000"]);
        assert_eq!(cfg.public.allowed_audio_formats, vec!["mp3", "mp4", "wav", "m4a"]);
        assert_eq!(cfg.upstream_pool_idle, Duration::from_secs(3));
    }
}
