//! Setting `kioku-api` dari environment (root `.env`). Default WAJIB sama dengan
//! `backend/app/config.py` (dicek `defaults_match_python` terhadap `parity/oracle/oracle.json`).
//! Setting wajib (tanpa default di Python) hanya dituntut kalau kelompok yang memakainya aktif.

use anyhow::{Context, Result};
use kioku_common::env::Env;

use crate::routes::Group;

pub const DEFAULTS: &[(&str, &str)] = &[
    ("JWT_EXPIRE_MINUTES", "1440"),
    ("PASSWORD_RESET_TOKEN_EXPIRE_MINUTES", "30"),
    ("AUTH_RATE_LIMIT_PER_MINUTE", "10"),
    ("GOOGLE_CLIENT_ID", ""),
    ("GOOGLE_SSO_ENABLED", "true"),
    ("GOOGLE_ID_TOKEN_CERTS_URL", "https://www.googleapis.com/oauth2/v1/certs"),
    ("SMTP_USER", ""),
    ("SMTP_PASSWORD", ""),
    ("SMTP_USE_TLS", "false"),
    ("APP_BASE_URL", "http://localhost:3000"),
    ("MINIO_SECURE", "false"),
    ("MINIO_PUBLIC_ENDPOINT", ""),
    ("AVATAR_MAX_SIZE_MB", "5"),
    ("GATEWAY_DB_MAX_CONNECTIONS", "5"),
];

const ENV: Env = Env { defaults: DEFAULTS };

#[derive(Clone, Debug)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    /// `True` = SMTP_SSL (TLS sejak awal, mis. port 465); tidak ada STARTTLS, sama dengan Python.
    pub use_tls: bool,
}

#[derive(Clone, Debug)]
pub struct S3Config {
    pub endpoint: String,
    pub access_key: String,
    pub secret_key: String,
    pub bucket: String,
    pub secure: bool,
    /// `settings.minio_public_endpoint`: MINIO_PUBLIC_ENDPOINT, atau MINIO_ENDPOINT kalau kosong.
    pub public_endpoint: String,
}

#[derive(Clone, Debug)]
pub struct ApiConfig {
    pub groups: Vec<Group>,
    pub database_url: String,
    pub db_max_connections: u32,
    pub jwt_secret: String,
    pub jwt_expire_minutes: i64,
    pub password_reset_expire_minutes: i64,
    pub auth_rate_limit_per_minute: u32,
    pub google_sso_enabled: bool,
    pub google_client_id: String,
    pub google_certs_url: String,
    pub app_base_url: String,
    pub avatar_max_size_mb: i64,
    /// Ada kalau kelompok `admin` aktif (email reset password).
    pub smtp: Option<SmtpConfig>,
    /// Ada kalau kelompok `profile` aktif (avatar).
    pub s3: Option<S3Config>,
}

impl ApiConfig {
    /// `None` kalau tidak ada kelompok kioku-api yang aktif (gateway cukup jadi proxy).
    pub fn from_env(groups: &[Group]) -> Result<Option<ApiConfig>> {
        if groups.is_empty() {
            return Ok(None);
        }
        let need = |name: &str| ENV.required(name).with_context(|| format!("dibutuhkan kelompok {groups:?}"));
        let smtp = if groups.contains(&Group::Admin) {
            Some(SmtpConfig {
                host: need("SMTP_HOST")?,
                port: ENV.parse("SMTP_PORT").context("SMTP_PORT")?,
                user: ENV.required("SMTP_USER")?,
                password: ENV.required("SMTP_PASSWORD")?,
                use_tls: ENV.parse_bool("SMTP_USE_TLS")?,
            })
        } else {
            None
        };
        let s3 = if groups.contains(&Group::Profile) {
            let endpoint = need("MINIO_ENDPOINT")?;
            let public = ENV.required("MINIO_PUBLIC_ENDPOINT")?;
            Some(S3Config {
                public_endpoint: if public.is_empty() { endpoint.clone() } else { public },
                endpoint,
                access_key: need("MINIO_ACCESS_KEY")?,
                secret_key: need("MINIO_SECRET_KEY")?,
                bucket: need("MINIO_BUCKET")?,
                secure: ENV.parse_bool("MINIO_SECURE")?,
            })
        } else {
            None
        };
        Ok(Some(ApiConfig {
            groups: groups.to_vec(),
            database_url: need("DATABASE_URL")?,
            db_max_connections: ENV.parse("GATEWAY_DB_MAX_CONNECTIONS")?,
            jwt_secret: need("JWT_SECRET_KEY")?,
            jwt_expire_minutes: ENV.parse("JWT_EXPIRE_MINUTES")?,
            password_reset_expire_minutes: ENV.parse("PASSWORD_RESET_TOKEN_EXPIRE_MINUTES")?,
            auth_rate_limit_per_minute: ENV.parse("AUTH_RATE_LIMIT_PER_MINUTE")?,
            google_sso_enabled: ENV.parse_bool("GOOGLE_SSO_ENABLED")?,
            google_client_id: ENV.required("GOOGLE_CLIENT_ID")?,
            google_certs_url: ENV.required("GOOGLE_ID_TOKEN_CERTS_URL")?,
            app_base_url: ENV.required("APP_BASE_URL")?,
            avatar_max_size_mb: ENV.parse("AVATAR_MAX_SIZE_MB")?,
            smtp,
            s3,
        }))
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
    fn defaults_match_python() {
        kioku_common::oracle::assert_defaults_match(DEFAULTS);
    }

    #[test]
    fn api_config_requires_jwt_only_when_group_enabled() {
        with_env(&[("JWT_SECRET_KEY", None), ("DATABASE_URL", Some("postgresql://x/y"))], || {
            assert!(ApiConfig::from_env(&[]).unwrap().is_none());
            let err = ApiConfig::from_env(&[Group::Auth]).unwrap_err();
            assert!(format!("{err:#}").contains("JWT_SECRET_KEY"), "{err:#}");
        });
    }

    #[test]
    fn smtp_and_s3_only_required_by_their_groups() {
        let base = [
            ("JWT_SECRET_KEY", Some("s")),
            ("DATABASE_URL", Some("postgresql://x/y")),
            ("SMTP_HOST", None),
            ("MINIO_ENDPOINT", Some("minio:9000")),
            ("MINIO_ACCESS_KEY", Some("a")),
            ("MINIO_SECRET_KEY", Some("b")),
            ("MINIO_BUCKET", Some("kioku")),
            ("MINIO_PUBLIC_ENDPOINT", None),
        ];
        with_env(&base, || {
            let cfg = ApiConfig::from_env(&[Group::Auth, Group::Profile]).unwrap().unwrap();
            assert!(cfg.smtp.is_none());
            assert_eq!(cfg.s3.unwrap().public_endpoint, "minio:9000");
            let err = ApiConfig::from_env(&[Group::Admin]).unwrap_err();
            assert!(format!("{err:#}").contains("SMTP_HOST"), "{err:#}");
        });
    }
}
