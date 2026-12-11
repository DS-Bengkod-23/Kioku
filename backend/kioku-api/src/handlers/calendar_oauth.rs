//! Kelompok `calendar`: sambung Google Calendar lewat OAuth (connect → consent Google → callback),
//! status koneksi, dan putus. Meniru `routers/calendar.py` + `services/calendar.py`:
//! - connect & callback diakses lewat navigasi browser penuh, jadi login dibaca dari cookie
//!   `access_token`; state OAuth = JWT `purpose=calendar_connect` (10 menit) berisi user id;
//! - callback hanya menyimpan kalau user di cookie = user di state (OAuth login-CSRF), lalu
//!   menukar kode ke Google; token disimpan terenkripsi Fernet, refresh token lama dipertahankan
//!   kalau Google tidak mengirim yang baru. Kegagalan apa pun → redirect `?calendar=error`.

use axum::body::Body;
use chrono::{DateTime, Duration, Utc};
use http::{header, HeaderMap, HeaderValue, Request, Response, StatusCode};
use kioku_common::pycompat::{py_quote, py_urlencode};
use kioku_common::pyjson::{PyStr, PyValue};
use sqlx::Row;
use uuid::Uuid;

use super::common::{dict, json, ts};
use crate::config::CalendarOAuthConfig;
use crate::fastapi::auth::{bearer_user, cookie_user, now_secs};
use crate::fastapi::validate::query_last;
use crate::fastapi::ApiError;
use crate::security::jwt::{decode_hs256, encode_hs256, Claims};
use crate::state::ApiState;

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const CALENDAR_SCOPE: &str = "https://www.googleapis.com/auth/calendar.events";
const STATE_PURPOSE: &str = "calendar_connect";
/// `create_calendar_state_token`: `timedelta(minutes=10)` (konstanta di Python, bukan setting).
const STATE_TTL_SECONDS: i64 = 600;
/// `RedirectResponse`: `quote(str(url), safe=...)` Starlette 0.46.
const REDIRECT_SAFE: &str = ":/%#?=@[]!$&'()*+,;";

fn oauth_cfg(st: &ApiState) -> Result<&CalendarOAuthConfig, ApiError> {
    Ok(&st.cfg.calendar_oauth)
}

/// `RedirectResponse(url)`: 307, `location` di-quote, `content-length: 0`, tanpa content-type.
fn redirect(url: &str) -> Result<Response<Body>, ApiError> {
    let location = HeaderValue::from_str(&py_quote(url, REDIRECT_SAFE)).map_err(|e| ApiError::Internal(e.into()))?;
    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = StatusCode::TEMPORARY_REDIRECT;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(0));
    h.insert(header::LOCATION, location);
    Ok(resp)
}

/// `create_calendar_state_token(user_id)`: klaim berurutan `sub, purpose, exp` seperti dict Python.
pub fn state_token(user_id: Uuid, secret: &str, now: i64) -> String {
    encode_hs256(
        &[
            ("sub", PyValue::Str(PyStr::new(user_id.to_string()))),
            ("purpose", PyValue::Str(PyStr::new(STATE_PURPOSE))),
            ("exp", PyValue::Int((now + STATE_TTL_SECONDS).to_string())),
        ],
        secret,
    )
}

fn claim<'a>(claims: &'a Claims, name: &str) -> Option<&'a PyValue> {
    claims.iter().find(|(k, _)| k.text == name && !k.lone_surrogate).map(|(_, v)| v)
}

/// `decode_calendar_state_token`: tanda tangan + exp jose, `purpose` harus `calendar_connect`,
/// `sub` harus UUID (`uuid.UUID(...)` menerima juga bentuk tanpa tanda hubung / `{...}` / `urn:uuid:`).
fn decode_state(token: &str, secret: &str, now: i64) -> anyhow::Result<Uuid> {
    let claims = decode_hs256(token, secret, now).map_err(|e| anyhow::anyhow!("state tidak valid: {e:?}"))?;
    match claim(&claims, "purpose") {
        Some(PyValue::Str(p)) if p.text == STATE_PURPOSE && !p.lone_surrogate => {}
        _ => anyhow::bail!("state: purpose salah"),
    }
    match claim(&claims, "sub") {
        Some(PyValue::Str(s)) if !s.lone_surrogate => py_uuid(&s.text).ok_or_else(|| anyhow::anyhow!("state: sub bukan UUID")),
        _ => anyhow::bail!("state: sub tidak ada"),
    }
}

/// `uuid.UUID(hex)`: buang `urn:` / `uuid:` di depan, `{}` dan `-`, sisanya harus 32 hex.
fn py_uuid(s: &str) -> Option<Uuid> {
    let s = s.strip_prefix("urn:").unwrap_or(s);
    let s = s.strip_prefix("uuid:").unwrap_or(s);
    let hex: String = s.trim_matches(|c| c == '{' || c == '}').replace('-', "");
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Uuid::parse_str(&hex).ok()
}

/// `GET /auth/google/calendar/connect`.
pub async fn connect(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let cfg = oauth_cfg(st)?;
    if !cfg.sync_enabled {
        return Err(ApiError::detail(StatusCode::NOT_FOUND, "Not Found"));
    }
    let now = now_secs();
    let user = cookie_user(&st.db, &st.cfg.jwt_secret, req.headers(), now).await?;
    let state = state_token(user.id, &st.cfg.jwt_secret, now);
    let query = py_urlencode(&[
        ("client_id", &cfg.client_id),
        ("redirect_uri", &cfg.redirect_uri),
        ("response_type", "code"),
        ("scope", CALENDAR_SCOPE),
        // offline + consent: Google selalu mengirim refresh_token (lihat komentar Python)
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("state", &state),
    ]);
    redirect(&format!("{AUTH_URL}?{query}"))
}

/// `GET /auth/google/calendar/callback`.
pub async fn callback(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let cfg = oauth_cfg(st)?;
    let base = format!("{}/profile", st.cfg.app_base_url);
    let q = req.uri().query();
    let code = query_last(q, "code").unwrap_or_default();
    let state = query_last(q, "state").unwrap_or_default();
    let error = query_last(q, "error").unwrap_or_default();
    if !error.is_empty() || code.is_empty() || state.is_empty() {
        return redirect(&format!("{base}?calendar=error"));
    }
    match finish_oauth(st, cfg, req.headers(), &code, &state).await {
        Ok(()) => redirect(&format!("{base}?calendar=connected")),
        Err(e) => {
            tracing::error!("Gagal menyelesaikan Google Calendar OAuth callback: {e:#}");
            redirect(&format!("{base}?calendar=error"))
        }
    }
}

/// Token hasil tukar kode, sudah dienkripsi; `refresh` `None` = pertahankan yang lama.
struct Tokens {
    access: String,
    refresh: Option<String>,
    expiry: DateTime<Utc>,
}

async fn finish_oauth(st: &ApiState, cfg: &CalendarOAuthConfig, headers: &HeaderMap, code: &str, state: &str) -> anyhow::Result<()> {
    let now = now_secs();
    // Sesi browser yang menyelesaikan consent harus akun pemilik state.
    let session = cookie_user(&st.db, &st.cfg.jwt_secret, headers, now).await.map_err(|e| anyhow::anyhow!("sesi browser: {e:?}"))?;
    let user_id = decode_state(state, &st.cfg.jwt_secret, now)?;
    anyhow::ensure!(user_id == session.id, "state OAuth Calendar bukan milik sesi browser ini");

    let resp = st
        .calendar_http
        .post(&cfg.token_url)
        .form(&[
            ("code", code),
            ("client_id", cfg.client_id.as_str()),
            ("client_secret", cfg.client_secret.as_str()),
            ("redirect_uri", cfg.redirect_uri.as_str()),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await?;
    let status = resp.status();
    let body = resp.bytes().await?;
    anyhow::ensure!(!status.is_client_error() && !status.is_server_error(), "tukar kode Google gagal: HTTP {status}");
    let tokens = encrypt_tokens(cfg, &serde_json::from_slice(&body)?)?;
    save(&st.db, user_id, tokens).await
}

/// Isi respons token Google → nilai kolom, dengan aturan `handle_oauth_callback`. Semua yang bisa
/// gagal (kunci Fernet, tipe nilai) terjadi di sini, sebelum ada yang ditulis ke DB.
fn encrypt_tokens(cfg: &CalendarOAuthConfig, v: &serde_json::Value) -> anyhow::Result<Tokens> {
    use serde_json::Value;
    anyhow::ensure!(!cfg.encryption_key.is_empty(), "GOOGLE_TOKEN_ENCRYPTION_KEY belum di-set di .env");
    let fernet = fernet::Fernet::new(&cfg.encryption_key).ok_or_else(|| anyhow::anyhow!("GOOGLE_TOKEN_ENCRYPTION_KEY bukan kunci Fernet"))?;
    let obj = v.as_object().ok_or_else(|| anyhow::anyhow!("respons token bukan objek"))?;
    let access = match obj.get("access_token") {
        Some(Value::String(s)) => fernet.encrypt(s.as_bytes()),
        _ => anyhow::bail!("respons token tanpa access_token string"),
    };
    // `if token_data.get("refresh_token")`: nilai falsy → refresh lama dipertahankan; nilai truthy
    // yang bukan string gagal di `encrypt_token` (Python: AttributeError).
    let refresh = match obj.get("refresh_token") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        Some(Value::String(s)) => Some(fernet.encrypt(s.as_bytes())),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => None,
        Some(Value::Array(a)) if a.is_empty() => None,
        Some(Value::Object(o)) if o.is_empty() => None,
        Some(_) => anyhow::bail!("refresh_token bukan string"),
    };
    // `timedelta(seconds=token_data.get("expires_in", 3600))`
    let seconds = match obj.get("expires_in") {
        None => 3600.0,
        Some(Value::Number(n)) => n.as_f64().ok_or_else(|| anyhow::anyhow!("expires_in tidak terbaca"))?,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(_) => anyhow::bail!("expires_in bukan angka"),
    };
    anyhow::ensure!(seconds.is_finite() && seconds.abs() < 1e15, "expires_in di luar jangkauan");
    let expiry = Utc::now()
        .checked_add_signed(Duration::microseconds((seconds * 1e6).round() as i64))
        .filter(|t| (1..=9999).contains(&chrono::Datelike::year(t)))
        .ok_or_else(|| anyhow::anyhow!("token_expiry di luar jangkauan datetime"))?;
    Ok(Tokens { access, refresh, expiry })
}

/// Upsert kredensial per user (satu commit, seperti `db.commit()` Python).
async fn save(db: &sqlx::PgPool, user_id: Uuid, t: Tokens) -> anyhow::Result<()> {
    let mut tx = db.begin().await?;
    let now = Utc::now();
    let existing: Option<Uuid> = sqlx::query_scalar("SELECT id FROM google_calendar_credentials WHERE user_id = $1 LIMIT 1")
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
    match existing {
        Some(id) => {
            sqlx::query(
                "UPDATE google_calendar_credentials SET access_token = $2, refresh_token = COALESCE($3, refresh_token), \
                 token_expiry = $4, connected = true, updated_at = $5 WHERE id = $1",
            )
            .bind(id)
            .bind(&t.access)
            .bind(&t.refresh)
            .bind(t.expiry)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query(
                "INSERT INTO google_calendar_credentials \
                 (id, user_id, access_token, refresh_token, token_expiry, connected, created_at, updated_at) \
                 VALUES ($1, $2, $3, $4, $5, true, $6, $6)",
            )
            .bind(Uuid::new_v4())
            .bind(user_id)
            .bind(&t.access)
            .bind(&t.refresh)
            .bind(t.expiry)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

fn status_json(connected_at: Option<Option<DateTime<Utc>>>) -> PyValue {
    match connected_at {
        Some(at) => dict(vec![("connected", PyValue::Bool(true)), ("connected_at", ts(at))]),
        None => dict(vec![("connected", PyValue::Bool(false)), ("connected_at", PyValue::Null)]),
    }
}

/// `GET /me/calendar-status`.
pub async fn status(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let user = bearer_user(&st.db, &st.cfg.jwt_secret, req.headers(), now_secs()).await?;
    let row = sqlx::query("SELECT connected, created_at FROM google_calendar_credentials WHERE user_id = $1 LIMIT 1")
        .bind(user.id)
        .fetch_optional(&st.db)
        .await?;
    let connected_at = match row {
        Some(r) if r.try_get::<bool, _>("connected")? => Some(r.try_get::<Option<DateTime<Utc>>, _>("created_at")?),
        _ => None,
    };
    json(StatusCode::OK, &status_json(connected_at))
}

/// `DELETE /auth/google/calendar`: hapus kredensial saja; event yang sudah ter-sync dibiarkan.
pub async fn disconnect(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let user = bearer_user(&st.db, &st.cfg.jwt_secret, req.headers(), now_secs()).await?;
    sqlx::query("DELETE FROM google_calendar_credentials WHERE user_id = $1").bind(user.id).execute(&st.db).await?;
    json(StatusCode::OK, &status_json(None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(key: &str) -> CalendarOAuthConfig {
        CalendarOAuthConfig {
            sync_enabled: true,
            client_id: "cid".into(),
            client_secret: "sec".into(),
            redirect_uri: "http://x/cb".into(),
            encryption_key: key.into(),
            token_url: "http://x/token".into(),
            timeout_seconds: 1,
        }
    }

    #[test]
    fn bad_fernet_key_fails_before_anything_is_written() {
        let v = serde_json::json!({"access_token": "a", "refresh_token": "r"});
        assert!(encrypt_tokens(&cfg(""), &v).is_err());
        assert!(encrypt_tokens(&cfg("bukan-kunci"), &v).is_err());
        let ok = encrypt_tokens(&cfg(&fernet::Fernet::generate_key()), &v).unwrap();
        assert!(ok.refresh.is_some());
    }

    #[test]
    fn falsy_refresh_token_keeps_old_one() {
        let key = fernet::Fernet::generate_key();
        for v in [serde_json::json!({"access_token": "a"}), serde_json::json!({"access_token": "a", "refresh_token": ""})] {
            assert!(encrypt_tokens(&cfg(&key), &v).unwrap().refresh.is_none());
        }
        assert!(encrypt_tokens(&cfg(&key), &serde_json::json!({"access_token": "a", "refresh_token": 5})).is_err());
        assert!(encrypt_tokens(&cfg(&key), &serde_json::json!({"refresh_token": "r"})).is_err());
    }

    #[test]
    fn state_token_round_trips_and_rejects_other_purposes() {
        let id = Uuid::new_v4();
        let tok = state_token(id, "s", 1_000);
        assert_eq!(decode_state(&tok, "s", 1_000).unwrap(), id);
        assert!(decode_state(&tok, "s", 1_000 + STATE_TTL_SECONDS + 1).is_err());
        assert!(decode_state(&tok, "lain", 1_000).is_err());
        let access = crate::security::jwt::access_token(id, "s", 10, 1_000);
        assert!(decode_state(&access, "s", 1_000).is_err());
    }

    #[test]
    fn expiry_before_year_one_is_rejected_like_python_overflow() {
        let key = fernet::Fernet::generate_key();
        let v = serde_json::json!({"access_token": "a", "expires_in": -100000000000i64});
        assert!(encrypt_tokens(&cfg(&key), &v).is_err());
    }

    #[test]
    fn redirect_quotes_like_starlette() {
        let r = redirect("http://x.test/profile?calendar=error é").unwrap();
        assert_eq!(r.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(r.headers()[header::LOCATION], "http://x.test/profile?calendar=error%20%C3%A9");
        assert_eq!(r.headers()[header::CONTENT_LENGTH], "0");
        assert!(r.headers().get(header::CONTENT_TYPE).is_none());
    }

    #[tokio::test]
    async fn connect_returns_404_before_cookie_check_when_sync_disabled() {
        use crate::config::{ApiConfig, PublicConfig, RecordingConfig, S3Config, SmtpConfig};
        use http_body_util::BodyExt;
        use kioku_recording::store::StoreLimits;

        let mut oauth = cfg("k");
        oauth.sync_enabled = false;
        let st = ApiState::new(ApiConfig {
            app_env: "test".into(),
            cors_origins: vec![],
            trusted_proxies: vec![],
            public: PublicConfig {
                max_upload_size_mb: 200,
                allowed_audio_formats: vec!["mp3".into()],
                avatar_max_size_mb: 5,
                recording_poll_interval_seconds: 3,
                recording_poll_max_minutes: 60,
                recording_chunk_seconds: 10,
                max_audio_duration_hours: 2,
                recording_audio_retention_days: 30,
            },
            database_url: "postgresql://x/y".into(),
            db_max_connections: 1,
            jwt_secret: "s".into(),
            jwt_expire_minutes: 60,
            password_reset_expire_minutes: 30,
            email_verification_expire_minutes: 60,
            auth_rate_limit_per_minute: 10,
            google_sso_enabled: false,
            google_client_id: String::new(),
            google_certs_url: "http://x/certs".into(),
            google_certs_timeout: std::time::Duration::from_secs(1),
            app_base_url: "http://app.test".into(),
            avatar_max_size_mb: 5,
            smtp: SmtpConfig {
                host: "mailhog".into(),
                port: 1025,
                user: String::new(),
                password: String::new(),
                use_tls: false,
            },
            s3: S3Config {
                endpoint: "minio:9000".into(),
                access_key: "a".into(),
                secret_key: "b".into(),
                bucket: "kioku".into(),
                secure: false,
                public_endpoint: "minio:9000".into(),
            },
            recordings: RecordingConfig {
                allowed_formats: vec!["mp3".into()],
                limits: StoreLimits { max_upload_size_mb: 200, max_audio_duration_hours: 2 },
                chunk_seconds: 10,
                chunk_max_size_mb: 5,
                chunk_count_tolerance_percent: 10,
                audio_retention_days: 30,
            },
            checkin_rate_limit_per_minute: 30,
            checkin_token_expire_hours: 24,
            calendar: None,
            org_name: "K".into(),
            org_logo_path: String::new(),
            calendar_oauth: oauth,
        })
        .unwrap();
        let err = connect(&st, Request::new(Body::empty())).await.unwrap_err();
        let (resp, cors) = err.into_response();
        assert!(cors);
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        assert!(resp.headers().get(header::WWW_AUTHENTICATE).is_none());
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(body.as_ref(), br#"{"detail":"Not Found"}"#);
    }
}
