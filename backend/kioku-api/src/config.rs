//! Setting `kioku-api` dari environment (diisi dari root `.env`).
//! Setiap nama setting wajib terdokumentasi di `.env.example` (dicek unit test).

use anyhow::{anyhow, Context, Result};
use ipnet::IpNet;
use kioku_common::env::Env;
use serde::Serialize;
use std::net::IpAddr;
use std::time::Duration;

pub const DEFAULTS: &[(&str, &str)] = &[
    ("APP_ENV", "development"),
    ("CORS_ORIGINS", "http://localhost:3000"),
    ("API_TRUSTED_PROXIES", ""),
    ("API_DB_MAX_CONNECTIONS", "5"),
    ("JWT_EXPIRE_MINUTES", "1440"),
    ("PASSWORD_RESET_TOKEN_EXPIRE_MINUTES", "30"),
    ("EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES", "1440"),
    ("AUTH_RATE_LIMIT_PER_MINUTE", "10"),
    ("SUPERADMIN_EMAIL", ""),
    ("SUPERADMIN_PASSWORD", ""),
    ("ADMIN_EMAIL", ""),
    ("ADMIN_PASSWORD", ""),
    ("GOOGLE_CLIENT_ID", ""),
    ("GOOGLE_SSO_ENABLED", "true"),
    ("GOOGLE_ID_TOKEN_CERTS_URL", "https://www.googleapis.com/oauth2/v1/certs"),
    ("GOOGLE_CERTS_TIMEOUT_SECONDS", "120"),
    ("SMTP_USER", ""),
    ("SMTP_PASSWORD", ""),
    ("SMTP_USE_TLS", "false"),
    ("APP_BASE_URL", "http://localhost:3000"),
    ("MINIO_SECURE", "false"),
    ("MINIO_PUBLIC_ENDPOINT", ""),
    ("AVATAR_MAX_SIZE_MB", "5"),
    ("CHECKIN_RATE_LIMIT_PER_MINUTE", "30"),
    ("CHECKIN_TOKEN_EXPIRE_HOURS", "24"),
    ("GOOGLE_CALENDAR_SYNC_ENABLED", "true"),
    ("GOOGLE_CLIENT_SECRET", ""),
    ("GOOGLE_CALENDAR_REDIRECT_URI", ""),
    ("GOOGLE_TOKEN_ENCRYPTION_KEY", ""),
    ("GOOGLE_CALENDAR_API_BASE_URL", "https://www.googleapis.com/calendar/v3"),
    ("GOOGLE_OAUTH_TOKEN_URL", "https://oauth2.googleapis.com/token"),
    ("CALENDAR_API_TIMEOUT_SECONDS", "10"),
    ("ALLOWED_AUDIO_FORMATS", "mp3,mp4,wav,m4a"),
    ("MAX_UPLOAD_SIZE_MB", "200"),
    ("MAX_AUDIO_DURATION_HOURS", "2"),
    ("RECORDING_POLL_INTERVAL_SECONDS", "3"),
    ("RECORDING_POLL_MAX_MINUTES", "60"),
    ("RECORDING_CHUNK_SECONDS", "10"),
    ("RECORDING_CHUNK_MAX_SIZE_MB", "5"),
    ("RECORDING_CHUNK_COUNT_TOLERANCE_PERCENT", "10"),
    ("RECORDING_AUDIO_RETENTION_DAYS", "30"),
    ("ORG_NAME", "UNIVERSITAS DIAN NUSWANTORO"),
    ("ORG_LOGO_PATH", "assets/logo.png"),
];

pub const REQUIRED_KEYS: &[&str] = &[
    "DATABASE_URL",
    "JWT_SECRET_KEY",
    "SMTP_HOST",
    "SMTP_PORT",
    "MINIO_ENDPOINT",
    "MINIO_ACCESS_KEY",
    "MINIO_SECRET_KEY",
    "MINIO_BUCKET",
];

const ENV: Env = Env { defaults: DEFAULTS };

pub use kioku_common::mail::SmtpConfig;

/// Isi `GET /api/v1/config`. Urutan field dipertahankan sesuai kontrak frontend (`AppConfig`).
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

#[derive(Clone, Debug)]
pub struct S3Config {
    pub endpoint: String,
    pub access_key: String,
    pub secret_key: String,
    pub bucket: String,
    pub secure: bool,
    /// `MINIO_PUBLIC_ENDPOINT`, atau `MINIO_ENDPOINT` bila kosong.
    pub public_endpoint: String,
}

#[derive(Clone, Debug)]
pub struct CalendarOAuthConfig {
    pub sync_enabled: bool,
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
    pub encryption_key: String,
    pub token_url: String,
    pub timeout_seconds: u64,
}

#[derive(Clone, Debug)]
pub struct CalendarConfig {
    pub client_id: String,
    pub client_secret: String,
    pub encryption_key: String,
    pub api_base_url: String,
    pub token_url: String,
    pub timeout_seconds: u64,
}

#[derive(Clone, Debug)]
pub struct RecordingConfig {
    pub allowed_formats: Vec<String>,
    pub limits: kioku_recording::store::StoreLimits,
    pub chunk_seconds: i64,
    pub chunk_max_size_mb: i64,
    pub chunk_count_tolerance_percent: i64,
    pub audio_retention_days: i64,
}

impl RecordingConfig {
    pub fn max_chunk_count(&self) -> i64 {
        kioku_recording::session::max_chunk_count(
            self.limits.max_audio_duration_hours,
            self.chunk_count_tolerance_percent,
            self.chunk_seconds,
        )
    }

    fn from_env() -> Result<RecordingConfig> {
        let allowed = py_split_list(&ENV.required("ALLOWED_AUDIO_FORMATS")?);
        if let Some(bad) = allowed.iter().find(|f| !kioku_recording::probe::SUPPORTED_EXTS.contains(&f.as_str())) {
            anyhow::bail!(
                "ALLOWED_AUDIO_FORMATS berisi {bad:?}; format yang didukung hanya {:?}",
                kioku_recording::probe::SUPPORTED_EXTS
            );
        }
        let chunk_seconds: i64 = ENV.parse("RECORDING_CHUNK_SECONDS")?;
        anyhow::ensure!(chunk_seconds > 0, "RECORDING_CHUNK_SECONDS harus > 0");
        Ok(RecordingConfig {
            allowed_formats: allowed,
            limits: kioku_recording::store::StoreLimits {
                max_upload_size_mb: ENV.parse("MAX_UPLOAD_SIZE_MB")?,
                max_audio_duration_hours: ENV.parse("MAX_AUDIO_DURATION_HOURS")?,
            },
            chunk_seconds,
            chunk_max_size_mb: ENV.parse("RECORDING_CHUNK_MAX_SIZE_MB")?,
            chunk_count_tolerance_percent: ENV.parse("RECORDING_CHUNK_COUNT_TOLERANCE_PERCENT")?,
            audio_retention_days: ENV.parse("RECORDING_AUDIO_RETENTION_DAYS")?,
        })
    }
}

#[derive(Clone, Debug)]
pub struct ApiConfig {
    pub app_env: String,
    pub cors_origins: Vec<String>,
    pub trusted_proxies: Vec<IpNet>,
    pub public: PublicConfig,
    pub database_url: String,
    pub db_max_connections: u32,
    pub jwt_secret: String,
    pub jwt_expire_minutes: i64,
    pub password_reset_expire_minutes: i64,
    pub email_verification_expire_minutes: i64,
    pub auth_rate_limit_per_minute: u32,
    pub google_sso_enabled: bool,
    pub google_client_id: String,
    pub google_certs_url: String,
    pub google_certs_timeout: Duration,
    pub app_base_url: String,
    pub avatar_max_size_mb: i64,
    pub smtp: SmtpConfig,
    pub s3: S3Config,
    pub recordings: RecordingConfig,
    pub checkin_rate_limit_per_minute: u32,
    pub checkin_token_expire_hours: i64,
    /// `Some` bila `GOOGLE_CALENDAR_SYNC_ENABLED=true`.
    pub calendar: Option<CalendarConfig>,
    pub org_name: String,
    pub org_logo_path: String,
    pub calendar_oauth: CalendarOAuthConfig,
}

/// `[x.strip() for x in s.split(",")]` — elemen kosong dipertahankan agar ketahuan saat validasi.
pub fn py_split_list(s: &str) -> Vec<String> {
    s.split(',').map(|x| kioku_common::pycompat::py_strip(x).to_string()).collect()
}

fn parse_proxy(item: &str) -> Result<IpNet> {
    item.parse::<IpNet>()
        .or_else(|_| item.parse::<IpAddr>().map(IpNet::from))
        .map_err(|_| anyhow!("API_TRUSTED_PROXIES: {item:?} bukan IP atau CIDR"))
}

impl ApiConfig {
    pub fn from_env() -> Result<ApiConfig> {
        let trusted_proxies = py_split_list(&ENV.required("API_TRUSTED_PROXIES")?)
            .into_iter()
            .filter(|x| !x.is_empty())
            .map(|p| parse_proxy(&p))
            .collect::<Result<_>>()?;
        let recordings = RecordingConfig::from_env()?;
        let endpoint = ENV.required("MINIO_ENDPOINT")?;
        let public_ep = ENV.required("MINIO_PUBLIC_ENDPOINT")?;
        let s3 = S3Config {
            public_endpoint: if public_ep.is_empty() { endpoint.clone() } else { public_ep },
            endpoint,
            access_key: ENV.required("MINIO_ACCESS_KEY")?,
            secret_key: ENV.required("MINIO_SECRET_KEY")?,
            bucket: ENV.required("MINIO_BUCKET")?,
            secure: ENV.parse_bool("MINIO_SECURE")?,
        };
        let sync_enabled = ENV.parse_bool("GOOGLE_CALENDAR_SYNC_ENABLED")?;
        let calendar = if sync_enabled {
            Some(CalendarConfig {
                client_id: ENV.required("GOOGLE_CLIENT_ID")?,
                client_secret: ENV.required("GOOGLE_CLIENT_SECRET")?,
                encryption_key: ENV.required("GOOGLE_TOKEN_ENCRYPTION_KEY")?,
                api_base_url: ENV.required("GOOGLE_CALENDAR_API_BASE_URL")?,
                token_url: ENV.required("GOOGLE_OAUTH_TOKEN_URL")?,
                timeout_seconds: ENV.parse("CALENDAR_API_TIMEOUT_SECONDS")?,
            })
        } else {
            None
        };
        let avatar_max_size_mb = ENV.parse("AVATAR_MAX_SIZE_MB")?;
        let public = PublicConfig {
            max_upload_size_mb: recordings.limits.max_upload_size_mb,
            allowed_audio_formats: recordings.allowed_formats.clone(),
            avatar_max_size_mb,
            recording_poll_interval_seconds: ENV.parse("RECORDING_POLL_INTERVAL_SECONDS")?,
            recording_poll_max_minutes: ENV.parse("RECORDING_POLL_MAX_MINUTES")?,
            recording_chunk_seconds: recordings.chunk_seconds,
            max_audio_duration_hours: recordings.limits.max_audio_duration_hours,
            recording_audio_retention_days: recordings.audio_retention_days,
        };
        Ok(ApiConfig {
            app_env: ENV.required("APP_ENV")?,
            cors_origins: py_split_list(&ENV.required("CORS_ORIGINS")?),
            trusted_proxies,
            public,
            database_url: ENV.required("DATABASE_URL")?,
            db_max_connections: ENV.parse("API_DB_MAX_CONNECTIONS")?,
            jwt_secret: ENV.required("JWT_SECRET_KEY")?,
            jwt_expire_minutes: ENV.parse("JWT_EXPIRE_MINUTES")?,
            password_reset_expire_minutes: ENV.parse("PASSWORD_RESET_TOKEN_EXPIRE_MINUTES")?,
            email_verification_expire_minutes: ENV.parse("EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES")?,
            auth_rate_limit_per_minute: ENV.parse("AUTH_RATE_LIMIT_PER_MINUTE")?,
            google_sso_enabled: ENV.parse_bool("GOOGLE_SSO_ENABLED")?,
            google_client_id: ENV.required("GOOGLE_CLIENT_ID")?,
            google_certs_url: ENV.required("GOOGLE_ID_TOKEN_CERTS_URL")?,
            google_certs_timeout: Duration::from_secs(ENV.parse::<u64>("GOOGLE_CERTS_TIMEOUT_SECONDS")?.max(1)),
            app_base_url: ENV.required("APP_BASE_URL")?,
            avatar_max_size_mb,
            smtp: SmtpConfig {
                host: ENV.required("SMTP_HOST")?,
                port: ENV.parse("SMTP_PORT").context("SMTP_PORT")?,
                user: ENV.required("SMTP_USER")?,
                password: ENV.required("SMTP_PASSWORD")?,
                use_tls: ENV.parse_bool("SMTP_USE_TLS")?,
            },
            s3,
            recordings,
            checkin_rate_limit_per_minute: ENV.parse("CHECKIN_RATE_LIMIT_PER_MINUTE")?,
            checkin_token_expire_hours: ENV.parse("CHECKIN_TOKEN_EXPIRE_HOURS")?,
            calendar,
            org_name: ENV.required("ORG_NAME")?,
            org_logo_path: ENV.required("ORG_LOGO_PATH")?,
            calendar_oauth: CalendarOAuthConfig {
                sync_enabled,
                client_id: ENV.required("GOOGLE_CLIENT_ID")?,
                client_secret: ENV.required("GOOGLE_CLIENT_SECRET")?,
                redirect_uri: ENV.required("GOOGLE_CALENDAR_REDIRECT_URI")?,
                encryption_key: ENV.required("GOOGLE_TOKEN_ENCRYPTION_KEY")?,
                token_url: ENV.required("GOOGLE_OAUTH_TOKEN_URL")?,
                timeout_seconds: ENV.parse("CALENDAR_API_TIMEOUT_SECONDS")?,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn with_env<T>(vars: &[(&str, Option<&str>)], f: impl FnOnce() -> T) -> T {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let old: Vec<_> = vars.iter().map(|(k, _)| (k.to_string(), std::env::var(k).ok())).collect();
        for (k, v) in vars {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        let out = f();
        for (k, v) in old {
            match v {
                Some(v) => std::env::set_var(&k, v),
                None => std::env::remove_var(&k),
            }
        }
        out
    }

    #[test]
    fn settings_documented_and_no_stale_switches_in_env_example() {
        let mut keys: Vec<&str> = DEFAULTS.iter().map(|(k, _)| *k).collect();
        keys.extend_from_slice(REQUIRED_KEYS);
        kioku_common::oracle::assert_documented_in_env_example(&keys);

        let documented = kioku_common::oracle::env_example_keys();
        let retired = [
            "GATEWAY_RUST_ROUTES",
            "GATEWAY_UPSTREAM_URL",
            "GATEWAY_UPSTREAM_CONNECT_TIMEOUT_SECONDS",
            "GATEWAY_UPSTREAM_POOL_IDLE_SECONDS",
            "GATEWAY_TRUSTED_PROXIES",
            "GATEWAY_DB_MAX_CONNECTIONS",
            "GATEWAY_PUBLISH",
            "API_PUBLISH",
            "PIPELINE_ENGINE",
            "REMINDER_ENGINE",
            "REDIS_URL",
            "REDIS_PASSWORD",
            "CELERY_WORKER_CONCURRENCY",
            "PIPELINE_TIME_LIMIT_SECONDS",
            "CALENDAR_SYNC_MAX_RETRIES",
            "CALENDAR_SYNC_RETRY_BACKOFF_SECONDS",
            "CALENDAR_SYNC_RETRY_BACKOFF_MAX_SECONDS",
            "LLM_PROVIDER",
            "OPENAI_API_KEY",
            "OPENAI_TRANSCRIBE_MODEL",
            "OPENAI_MODEL",
            "OPENAI_TRANSCRIBE_MAX_UPLOAD_MB",
            "INSTALL_LOCAL_DIARIZATION",
            "HF_TOKEN",
            "BACKEND_BASE_URL",
        ];
        for r in retired {
            assert!(!documented.contains(r), "setting usang {r} masih tertinggal di .env.example");
        }
    }

    #[test]
    fn loads_full_config_and_reports_audio_retention_directly() {
        let base = [
            ("DATABASE_URL", Some("postgresql://x/y")),
            ("JWT_SECRET_KEY", Some("s")),
            ("SMTP_HOST", Some("mailhog")),
            ("SMTP_PORT", Some("1025")),
            ("MINIO_ENDPOINT", Some("minio:9000")),
            ("MINIO_ACCESS_KEY", Some("a")),
            ("MINIO_SECRET_KEY", Some("b")),
            ("MINIO_BUCKET", Some("kioku")),
            ("MINIO_PUBLIC_ENDPOINT", None),
            ("RECORDING_AUDIO_RETENTION_DAYS", Some("30")),
            ("API_TRUSTED_PROXIES", Some("172.18.0.5, 10.0.0.0/8")),
            ("ALLOWED_AUDIO_FORMATS", Some(" mp3 , wav")),
        ];
        with_env(&base, || {
            let cfg = ApiConfig::from_env().unwrap();
            assert_eq!(cfg.public.recording_audio_retention_days, 30);
            assert_eq!(cfg.s3.public_endpoint, "minio:9000");
            assert_eq!(cfg.recordings.allowed_formats, ["mp3", "wav"]);
            assert_eq!(cfg.recordings.max_chunk_count(), 792);
            assert_eq!(
                cfg.trusted_proxies,
                vec!["172.18.0.5/32".parse::<IpNet>().unwrap(), "10.0.0.0/8".parse().unwrap()]
            );
        });
    }

    #[test]
    fn rejects_unsupported_audio_format_and_bad_trusted_proxy() {
        let base = [
            ("DATABASE_URL", Some("postgresql://x/y")),
            ("JWT_SECRET_KEY", Some("s")),
            ("SMTP_HOST", Some("mailhog")),
            ("SMTP_PORT", Some("1025")),
            ("MINIO_ENDPOINT", Some("minio:9000")),
            ("MINIO_ACCESS_KEY", Some("a")),
            ("MINIO_SECRET_KEY", Some("b")),
            ("MINIO_BUCKET", Some("kioku")),
        ];
        let run = |extra: &[(&str, Option<&str>)]| {
            let vars = [&base[..], extra].concat();
            with_env(&vars, ApiConfig::from_env)
        };
        assert!(format!("{:#}", run(&[("ALLOWED_AUDIO_FORMATS", Some("mp3,flac"))]).unwrap_err()).contains("\"flac\""));
        assert!(format!("{:#}", run(&[("ALLOWED_AUDIO_FORMATS", Some("mp3,"))]).unwrap_err()).contains("\"\""));
        assert!(format!("{:#}", run(&[("API_TRUSTED_PROXIES", Some("bukan-ip"))]).unwrap_err()).contains("bukan-ip"));
    }
}
