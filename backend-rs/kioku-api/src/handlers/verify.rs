//! Verifikasi email (kelompok `auth`): `POST /auth/verify-email/confirm` dan `/resend`, plus dua
//! bagian yang dipakai handler lain: penautan peserta saat email terbukti dan pengiriman tautan
//! (`services/auth.py`: link_participants_by_email, send_verification, confirm_email_verification,
//! resend_verification).

use std::net::IpAddr;

use axum::body::Body;
use chrono::{DateTime, Utc};
use http::{Request, Response, StatusCode};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::auth::rate_limit;
use super::common::{detail_only, finish, json_body, object, text};
use crate::fastapi::auth::now_secs;
use crate::fastapi::validate::{field_str, take};
use crate::fastapi::ApiError;
use crate::security::password::verify_password;
use crate::security::jwt::{decode_hs256, email_verify_token, password_fingerprint, verify_subject, JwtError};
use crate::state::ApiState;

pub const INVALID: &str = "Tautan verifikasi tidak valid atau sudah kedaluwarsa";
const WRONG_PASSWORD: &str = "Password salah";
const RESEND_DETAIL: &str = "Kalau email terdaftar dan belum diverifikasi, tautan verifikasi baru sudah dikirim";

#[derive(Clone, Copy, Debug)]
pub enum VerifyKind {
    Register,
    Change,
}

impl VerifyKind {
    /// `_VERIFICATION_INTRO` di services/email.py.
    fn intro(self) -> &'static str {
        match self {
            VerifyKind::Register => "Terima kasih telah mendaftar di Kioku.",
            VerifyKind::Change => "Ada permintaan mengganti email akun Kioku Anda ke alamat ini.",
        }
    }
}

/// Tautkan baris peserta tanpa pemilik dengan email ini ke user yang baru membuktikannya. NOT EXISTS:
/// user yang sudah punya baris di rapat itu tidak mendapat baris kedua.
pub async fn link_participants(tx: &mut Transaction<'_, Postgres>, user_id: Uuid, email: &str) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE meeting_participants mp SET user_id = $1 \
         WHERE mp.user_id IS NULL AND mp.email = $2 \
         AND NOT EXISTS (SELECT 1 FROM meeting_participants x WHERE x.meeting_id = mp.meeting_id AND x.user_id = $1)",
    )
    .bind(user_id)
    .bind(email)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Kirim tautan verifikasi ke `email`. Dipanggil setelah commit; gagal kirim hanya dicatat (user bisa
/// meminta kirim ulang), sama seperti Python.
pub async fn send_verification(
    st: &ApiState,
    user_id: Uuid,
    name: &str,
    email: &str,
    password_hash: Option<&str>,
    kind: VerifyKind,
) {
    let token = email_verify_token(
        user_id,
        email,
        password_hash,
        &st.cfg.jwt_secret,
        st.cfg.email_verification_expire_minutes,
        now_secs(),
    );
    let result = match &st.mailer {
        Some(m) => m.send_email_verification(email, name, &token, kind.intro()).await,
        None => Err(anyhow::anyhow!("mailer tidak dikonfigurasi")),
    };
    if let Err(e) = result {
        tracing::error!("Gagal mengirim email verifikasi ke {email}: {e:#}");
    }
}

/// `_require_password`: mengklik tautan hanya membuktikan inbox; password membuktikan bahwa yang
/// mengklik juga yang membuat akun/permintaan ini (mencegah pendaftaran dengan email korban lalu
/// menunggu korban mengklik tautannya).
async fn require_password(hash: &Option<String>, password: String) -> Result<(), ApiError> {
    let wrong = || ApiError::detail(StatusCode::BAD_REQUEST, WRONG_PASSWORD);
    let hash = hash.clone().filter(|h| !h.is_empty()).ok_or_else(wrong)?;
    if verify_password(password, hash).await? {
        Ok(())
    } else {
        Err(wrong())
    }
}

pub async fn confirm(st: &ApiState, req: Request<Body>, ip: IpAddr) -> Result<Response<Body>, ApiError> {
    let (_, body) = json_body(req).await?;
    let obj = object(&body)?;
    let mut errs = vec![];
    let token = take(&mut errs, field_str(obj, "token"));
    let password = take(&mut errs, field_str(obj, "password"));
    finish(errs)?;
    rate_limit(st, "verify_confirm", ip)?;
    let password = text(password.unwrap())?;
    let invalid = || ApiError::detail(StatusCode::BAD_REQUEST, INVALID);
    let claims = match decode_hs256(&text(token.unwrap())?, &st.cfg.jwt_secret, now_secs()) {
        Ok(c) => c,
        Err(JwtError::Fatal) => return Err(ApiError::internal("klaim token tidak bisa dibaca")),
        Err(_) => return Err(invalid()),
    };
    let (user_id, email, fingerprint) = verify_subject(&claims).ok_or_else(invalid)?;

    // FOR UPDATE: konfirmasi bersamaan untuk akun yang sama dijalankan satu per satu.
    let mut tx = st.db.begin().await?;
    let row = sqlx::query(
        "SELECT email, pending_email, email_verified_at, password_hash FROM users WHERE id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(invalid)?;
    let current: String = row.try_get("email")?;
    let pending: Option<String> = row.try_get("pending_email")?;
    let verified: Option<DateTime<Utc>> = row.try_get("email_verified_at")?;
    let hash: Option<String> = row.try_get("password_hash")?;

    let now_fp = hash.as_deref().filter(|h| !h.is_empty()).map(password_fingerprint).unwrap_or_default();
    if pending.as_deref() == Some(email.as_str()) {
        if now_fp != fingerprint {
            return Err(invalid()); // password diganti sejak tautan dibuat (mis. setelah sesi dicuri lalu direset)
        }
        require_password(&hash, password).await?;
        // Ganti email: alamat tujuan bisa sudah diambil akun lain sejak tautan dikirim. Akun yang belum
        // terverifikasi tidak dihitung: yang mengklik tautan ini terbukti pemilik inbox-nya, jadi baris
        // itu (penyerobot, atau pendaftaran lama yang tak pernah selesai) dihapus.
        let other = sqlx::query("SELECT id, email_verified_at FROM users WHERE email = $1 AND id <> $2 LIMIT 1 FOR UPDATE")
            .bind(&email)
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
        if let Some(o) = other {
            if o.try_get::<Option<DateTime<Utc>>, _>("email_verified_at")?.is_some() {
                return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Email sudah terdaftar"));
            }
            sqlx::query("DELETE FROM users WHERE id = $1").bind(o.try_get::<Uuid, _>("id")?).execute(&mut *tx).await?;
        }
        sqlx::query(
            "UPDATE users SET email = $1, pending_email = NULL, email_verified_at = COALESCE(email_verified_at, $2) \
             WHERE id = $3",
        )
        .bind(&email)
        .bind(Utc::now())
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    } else if current == email {
        if verified.is_some() {
            return detail_only(StatusCode::OK, "Email berhasil diverifikasi"); // klik kedua: tanpa perubahan
        }
        if now_fp != fingerprint {
            return Err(invalid()); // tautan dari sebelum register ulang
        }
        require_password(&hash, password).await?;
        sqlx::query("UPDATE users SET email_verified_at = $1 WHERE id = $2")
            .bind(Utc::now())
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
    } else {
        return Err(invalid());
    }
    link_participants(&mut tx, user_id, &email).await?;
    tx.commit().await?;
    detail_only(StatusCode::OK, "Email berhasil diverifikasi")
}

pub async fn resend(st: &ApiState, req: Request<Body>, ip: IpAddr) -> Result<Response<Body>, ApiError> {
    let (_, body) = json_body(req).await?;
    let obj = object(&body)?;
    let mut errs = vec![];
    let email = take(&mut errs, field_str(obj, "email"));
    finish(errs)?;
    rate_limit(st, "verify_resend", ip)?;
    let email = text(email.unwrap())?;
    let row = sqlx::query("SELECT id, name, password_hash, email_verified_at FROM users WHERE email = $1 LIMIT 1")
        .bind(&email)
        .fetch_optional(&st.db)
        .await?;
    if let Some(r) = row {
        let verified: Option<DateTime<Utc>> = r.try_get("email_verified_at")?;
        let hash: Option<String> = r.try_get("password_hash")?;
        if verified.is_none() && hash.as_deref().is_some_and(|h| !h.is_empty()) {
            let name: String = r.try_get("name")?;
            send_verification(st, r.try_get("id")?, &name, &email, hash.as_deref(), VerifyKind::Register).await;
        }
    }
    detail_only(StatusCode::ACCEPTED, RESEND_DETAIL)
}
