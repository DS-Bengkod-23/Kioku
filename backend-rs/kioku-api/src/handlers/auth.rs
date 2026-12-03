//! Kelompok `auth`: `routers/auth.py` register, login, google, reset-password/confirm.

use std::net::IpAddr;
use std::time::Instant;

use axum::body::Body;
use chrono::Utc;
use http::{Request, Response, StatusCode};
use kioku_common::pyjson::{truthy, PyValue};
use sqlx::Row;
use uuid::Uuid;

use super::common::{detail_only, dict, finish, json, json_body, object, s, text};
use crate::fastapi::auth::{now_secs, CurrentUser, USER_COLUMNS};
use crate::fastapi::validate::{field_str, take, Object};
use crate::fastapi::ApiError;
use crate::security::google::GoogleError;
use crate::security::jwt::{access_token, decode_hs256, password_fingerprint, reset_subject, JwtError};
use crate::security::password::{hash_password, verify_password};
use crate::state::ApiState;

fn get<'a>(obj: &'a Object, name: &str) -> Option<&'a PyValue> {
    obj.iter().find(|(k, _)| !k.lone_surrogate && k.text == name).map(|(_, v)| v)
}

/// Dekorator slowapi: dicek setelah validasi body, sebelum isi endpoint.
fn rate_limit(st: &ApiState, endpoint: &'static str, ip: IpAddr) -> Result<(), ApiError> {
    if st.limiter.hit(endpoint, ip, Instant::now()) {
        Ok(())
    } else {
        Err(ApiError::RateLimited(st.limiter.limit_text()))
    }
}

async fn user_by_email(st: &ApiState, email: &str) -> Result<Option<CurrentUser>, ApiError> {
    let row = sqlx::query(&format!("SELECT {USER_COLUMNS} FROM users WHERE email = $1 LIMIT 1"))
        .bind(email)
        .fetch_optional(&st.db)
        .await?;
    row.as_ref().map(CurrentUser::from_row).transpose()
}

/// `TokenResponse`.
fn token_response(st: &ApiState, user_id: Uuid, name: &str, email: &str) -> Result<Response<Body>, ApiError> {
    let token = access_token(user_id, &st.cfg.jwt_secret, st.cfg.jwt_expire_minutes, now_secs());
    json(
        StatusCode::OK,
        &dict(vec![
            ("access_token", s(token)),
            ("token_type", s("bearer")),
            ("id", s(user_id.to_string())),
            ("name", s(name)),
            ("email", s(email)),
        ]),
    )
}

pub async fn register(st: &ApiState, req: Request<Body>, ip: IpAddr) -> Result<Response<Body>, ApiError> {
    let (_, body) = json_body(req).await?;
    let obj = object(&body)?;
    let mut errs = vec![];
    let name = take(&mut errs, field_str(obj, "name"));
    let email = take(&mut errs, field_str(obj, "email"));
    let password = take(&mut errs, field_str(obj, "password"));
    finish(errs)?;
    rate_limit(st, "register", ip)?;
    let (name, email, password) = (name.unwrap(), text(email.unwrap())?, password.unwrap());
    if user_by_email(st, &email).await?.is_some() {
        return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Email sudah terdaftar"));
    }
    let hash = hash_password(text(password)?).await?;
    let name = text(name)?;
    let row = sqlx::query(
        "INSERT INTO users (id, email, name, password_hash, auth_provider, role, created_at) \
         VALUES ($1, $2, $3, $4, 'local', 'user', $5) RETURNING id, name, email",
    )
    .bind(Uuid::new_v4())
    .bind(&email)
    .bind(&name)
    .bind(&hash)
    .bind(Utc::now())
    .fetch_one(&st.db)
    .await?;
    let id: Uuid = row.try_get("id")?;
    json(
        StatusCode::CREATED,
        &dict(vec![
            ("id", s(id.to_string())),
            ("name", s(row.try_get::<String, _>("name")?)),
            ("email", s(row.try_get::<String, _>("email")?)),
        ]),
    )
}

pub async fn login(st: &ApiState, req: Request<Body>, ip: IpAddr) -> Result<Response<Body>, ApiError> {
    let (_, body) = json_body(req).await?;
    let obj = object(&body)?;
    let mut errs = vec![];
    let email = take(&mut errs, field_str(obj, "email"));
    let password = take(&mut errs, field_str(obj, "password"));
    finish(errs)?;
    rate_limit(st, "login", ip)?;
    let wrong = || ApiError::detail(StatusCode::UNAUTHORIZED, "Email atau password salah");
    let user = user_by_email(st, &text(email.unwrap())?).await?.ok_or_else(wrong)?;
    let hash = user.password_hash.clone().filter(|h| !h.is_empty()).ok_or_else(wrong)?;
    if !verify_password(text(password.unwrap())?, hash).await? {
        return Err(wrong());
    }
    token_response(st, user.id, &user.name, &user.email)
}

/// Nilai klaim Google yang dipakai sebagai kolom teks; selain string tidak pernah dikirim Google.
fn claim_text(v: Option<&PyValue>) -> Result<Option<String>, ApiError> {
    match v {
        None | Some(PyValue::Null) => Ok(None),
        Some(PyValue::Str(x)) => Ok(Some(text(x.clone())?)),
        Some(_) => Err(ApiError::internal("klaim Google bukan string")),
    }
}

pub async fn google(st: &ApiState, req: Request<Body>, ip: IpAddr) -> Result<Response<Body>, ApiError> {
    let (_, body) = json_body(req).await?;
    let obj = object(&body)?;
    let mut errs = vec![];
    let id_token = take(&mut errs, field_str(obj, "id_token"));
    finish(errs)?;
    rate_limit(st, "google", ip)?;
    if !st.cfg.google_sso_enabled {
        return Err(ApiError::detail(StatusCode::NOT_FOUND, "Not Found"));
    }
    let payload = match st.google.verify(&text(id_token.unwrap())?, now_secs()).await {
        Ok(p) => p,
        Err(GoogleError::Invalid) => {
            return Err(ApiError::detail(StatusCode::BAD_REQUEST, "ID token Google tidak valid atau sudah expired"))
        }
        Err(GoogleError::Fatal) => return Err(ApiError::internal("klaim ID token Google tidak lengkap")),
    };
    if !get(&payload, "email_verified").is_some_and(truthy) {
        return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Email akun Google belum diverifikasi"));
    }
    // payload["sub"], payload["email"] → KeyError (500) kalau tidak ada
    let sub = claim_text(Some(get(&payload, "sub").ok_or_else(|| ApiError::internal("sub"))?))?
        .ok_or_else(|| ApiError::internal("sub null"))?;
    let email = claim_text(Some(get(&payload, "email").ok_or_else(|| ApiError::internal("email"))?))?
        .ok_or_else(|| ApiError::internal("email null"))?;
    // payload.get("name", email): key ada tapi null → None (INSERT gagal NOT NULL → 409)
    let name = match get(&payload, "name") {
        None => Some(email.clone()),
        v => claim_text(v)?,
    };

    let by_sub = sqlx::query(&format!("SELECT {USER_COLUMNS} FROM users WHERE google_sub = $1 LIMIT 1"))
        .bind(&sub)
        .fetch_optional(&st.db)
        .await?;
    let user = match by_sub {
        Some(row) => CurrentUser::from_row(&row)?,
        None => match user_by_email(st, &email).await? {
            Some(u) => {
                sqlx::query("UPDATE users SET google_sub = $1 WHERE id = $2").bind(&sub).bind(u.id).execute(&st.db).await?;
                u
            }
            None => {
                let row = sqlx::query(&format!(
                    "INSERT INTO users (id, email, name, password_hash, auth_provider, role, google_sub, created_at) \
                     VALUES ($1, $2, $3, NULL, 'google', 'user', $4, $5) RETURNING {USER_COLUMNS}"
                ))
                .bind(Uuid::new_v4())
                .bind(&email)
                .bind(&name)
                .bind(&sub)
                .bind(Utc::now())
                .fetch_one(&st.db)
                .await?;
                CurrentUser::from_row(&row)?
            }
        },
    };
    token_response(st, user.id, &user.name, &user.email)
}

pub async fn reset_confirm(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (_, body) = json_body(req).await?;
    let obj = object(&body)?;
    let mut errs = vec![];
    let token = take(&mut errs, field_str(obj, "token"));
    let new_password = take(&mut errs, field_str(obj, "new_password"));
    finish(errs)?;
    let invalid = || ApiError::detail(StatusCode::BAD_REQUEST, "Token reset tidak valid atau sudah expired");
    let claims = match decode_hs256(&text(token.unwrap())?, &st.cfg.jwt_secret, now_secs()) {
        Ok(c) => c,
        Err(JwtError::Fatal) => return Err(ApiError::internal("klaim token tidak bisa dibaca")),
        Err(_) => return Err(invalid()),
    };
    let (user_id, fingerprint) = reset_subject(&claims).ok_or_else(invalid)?;
    // FOR UPDATE: dua konfirmasi bersamaan dengan token yang sama tidak bisa sama-sama lolos.
    let mut tx = st.db.begin().await?;
    let row = sqlx::query("SELECT password_hash FROM users WHERE id = $1 FOR UPDATE")
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
    let current: Option<String> = match row {
        Some(r) => r.try_get("password_hash")?,
        None => None,
    };
    if current.as_deref().map(password_fingerprint) != Some(fingerprint) {
        return Err(invalid()); // user hilang, akun Google, atau password sudah berganti (token terpakai)
    }
    let hash = hash_password(text(new_password.unwrap())?).await?;
    sqlx::query("UPDATE users SET password_hash = $1 WHERE id = $2").bind(hash).bind(user_id).execute(&mut *tx).await?;
    tx.commit().await?;
    detail_only(StatusCode::OK, "Password berhasil direset")
}
