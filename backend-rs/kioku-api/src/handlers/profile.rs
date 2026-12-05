//! Kelompok `profile`: `GET/PATCH /auth/me`, `POST/DELETE /auth/me/avatar` (`routers/auth.py`,
//! `services/auth.py` update_profile / build_profile_response / upload_avatar / delete_avatar).

use axum::body::Body;
use http::{Request, Response, StatusCode};
use kioku_common::pycompat::py_isoformat_utc;
use kioku_common::pyjson::{PyStr, PyValue};

use super::common::{dict, finish, json, json_body, object, opt_s, s, text};
use super::verify::{send_verification, VerifyKind};
use crate::fastapi::auth::{bearer_user, now_secs, CurrentUser, USER_COLUMNS};
use crate::fastapi::error::{ErrorItem, LocPart};
use crate::fastapi::multipart::{read_form, FormValue};
use crate::fastapi::validate::{field_opt_str, take};
use crate::fastapi::ApiError;
use crate::infra::image::{pil_open_verify, PilOutcome};
use crate::infra::storage::Storage;
use crate::state::ApiState;

/// `_AVATAR_FORMAT_BY_EXT` (urutan sama dengan dict Python, dipakai di pesan error).
const AVATAR_FORMATS: &[(&str, &str)] = &[("jpg", "JPEG"), ("jpeg", "JPEG"), ("png", "PNG"), ("webp", "WEBP")];
const CHANGE_EMAIL_NEEDS_PASSWORD: &str = "Akun ini belum punya password, padahal ganti email harus dikonfirmasi dengan password. Buat password dulu lewat Lupa password, lalu ganti email lagi.";
const PROFILE_FIELDS: &[&str] = &["name", "email", "job_title", "department", "bio"];

fn storage(st: &ApiState) -> Result<&Storage, ApiError> {
    st.storage.as_ref().ok_or_else(|| ApiError::internal("storage tidak dikonfigurasi (kelompok profile)"))
}

/// `build_profile_response` → `UserProfileResponse`.
pub fn profile_json(st: &ApiState, u: &CurrentUser) -> Result<PyValue, ApiError> {
    let avatar_url = match u.avatar_object_key.as_deref() {
        Some(k) if !k.is_empty() => Some(storage(st)?.avatar_url(k)),
        _ => None,
    };
    // created_at NULL → validasi respons Pydantic gagal → 500
    let created = u.created_at.ok_or_else(|| ApiError::internal("created_at kosong"))?;
    Ok(dict(vec![
        ("id", s(u.id.to_string())),
        ("name", s(u.name.clone())),
        ("email", s(u.email.clone())),
        ("pending_email", opt_s(u.pending_email.clone())),
        ("role", s(u.role.as_str())),
        ("job_title", opt_s(u.job_title.clone())),
        ("department", opt_s(u.department.clone())),
        ("bio", opt_s(u.bio.clone())),
        ("avatar_url", opt_s(avatar_url)),
        ("created_at", s(py_isoformat_utc(created))),
    ]))
}

async fn reload(st: &ApiState, id: uuid::Uuid) -> Result<CurrentUser, ApiError> {
    let row = sqlx::query(&format!("SELECT {USER_COLUMNS} FROM users WHERE id = $1")).bind(id).fetch_one(&st.db).await?;
    CurrentUser::from_row(&row)
}

pub async fn me_get(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let user = bearer_user(&st.db, &st.cfg.jwt_secret, req.headers(), now_secs()).await?;
    json(StatusCode::OK, &profile_json(st, &user)?)
}

pub async fn me_patch(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let user = bearer_user(&st.db, &st.cfg.jwt_secret, &parts.headers, now_secs()).await?;
    let obj = object(&body)?;
    let mut errs = vec![];
    let mut set: Vec<(&str, Option<PyStr>)> = vec![];
    for f in PROFILE_FIELDS {
        if let Some(Some(v)) = take(&mut errs, field_opt_str(obj, f)) {
            set.push((f, v));
        }
    }
    finish(errs)?;
    // Email baru tidak langsung berlaku: disimpan di pending_email sampai tautan di email itu diklik.
    // Sama dengan email sekarang = batalkan permintaan. `email: null` tetap diteruskan apa adanya.
    let mut verify_target: Option<String> = None;
    if let Some(pos) = set.iter().position(|(k, v)| *k == "email" && matches!(v, Some(e) if !e.lone_surrogate)) {
        let email = set.remove(pos).1.expect("dicek di atas").text;
        if email == user.email {
            set.push(("pending_email", None));
        } else {
            // Tautannya dikonfirmasi dengan password (verify.rs `require_password`); akun Google tanpa
            // password tidak akan pernah bisa mengonfirmasinya.
            if user.password_hash.as_deref().map_or(true, str::is_empty) {
                return Err(ApiError::detail(StatusCode::BAD_REQUEST, CHANGE_EMAIL_NEEDS_PASSWORD));
            }
            // Akun belum terverifikasi tidak memblokir: ia dihapus saat tautan konfirmasi diklik.
            let taken = sqlx::query("SELECT 1 FROM users WHERE email = $1 AND email_verified_at IS NOT NULL LIMIT 1")
                .bind(&email)
                .fetch_optional(&st.db)
                .await?;
            if taken.is_some() {
                return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Email sudah terdaftar"));
            }
            set.push(("pending_email", Some(PyStr::new(email.clone()))));
            verify_target = Some(email);
        }
    }
    if !set.is_empty() {
        let assignments: Vec<String> = set.iter().enumerate().map(|(i, (k, _))| format!("{k} = ${}", i + 2)).collect();
        let sql = format!("UPDATE users SET {} WHERE id = $1", assignments.join(", "));
        let mut q = sqlx::query(&sql).bind(user.id);
        for (_, v) in set {
            q = q.bind(v.map(text).transpose()?);
        }
        q.execute(&st.db).await?;
    }
    let fresh = reload(st, user.id).await?;
    if let Some(target) = verify_target {
        send_verification(st, fresh.id, &fresh.name, &target, fresh.password_hash.as_deref(), VerifyKind::Change).await;
    }
    json(StatusCode::OK, &profile_json(st, &fresh)?)
}

/// Ekstensi dari nama file: `filename.rsplit(".", 1)[-1].lower()` kalau ada titik, selain itu "".
fn extension(filename: &str) -> String {
    match filename.rsplit_once('.') {
        Some((_, ext)) => ext.to_lowercase(),
        None => String::new(),
    }
}

pub async fn avatar_post(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = req.into_parts();
    let form = read_form(&parts.headers, body).await?;
    let user = bearer_user(&st.db, &st.cfg.jwt_secret, &parts.headers, now_secs()).await?;
    let file_err = |kind: &'static str, msg: String, input: PyValue, ctx| {
        ApiError::Validation(vec![ErrorItem { kind, loc: vec![LocPart::Key("body"), LocPart::Key("file")], msg, input, ctx }])
    };
    let (filename, path, size) = match form.get("file") {
        None => return Err(file_err("missing", "Field required".into(), PyValue::Null, None)),
        Some(FormValue::Text(t)) => {
            return Err(file_err(
                "value_error",
                "Value error, Expected UploadFile, received: <class 'str'>".into(),
                s(t.clone()),
                Some(vec![("error", PyValue::Dict(vec![]))]),
            ))
        }
        Some(FormValue::File { filename, path, size }) => (filename.clone(), path, *size),
    };

    let ext = if filename.contains('.') { extension(&filename) } else { String::new() };
    let Some(&(_, expected)) = AVATAR_FORMATS.iter().find(|(e, _)| *e == ext) else {
        let names: Vec<&str> = AVATAR_FORMATS.iter().map(|(e, _)| *e).collect();
        return Err(ApiError::detail(StatusCode::BAD_REQUEST, format!("Format file tidak didukung. Gunakan: {}", names.join(", "))));
    };
    let max = st.cfg.avatar_max_size_mb;
    if size > (max as u64) * 1024 * 1024 {
        return Err(ApiError::detail(StatusCode::BAD_REQUEST, format!("Ukuran file melebihi {max}MB")));
    }
    let bytes = tokio::fs::read(&**path).await.map_err(|e| ApiError::internal(e.to_string()))?;
    match pil_open_verify(&bytes) {
        PilOutcome::Unreadable => {
            return Err(ApiError::detail(StatusCode::BAD_REQUEST, "File tidak dapat dibaca sebagai gambar yang valid"))
        }
        PilOutcome::Format(f) if f != expected => {
            return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Isi file tidak sesuai dengan ekstensi yang diklaim"))
        }
        PilOutcome::Format(_) => {}
    }
    let store = storage(st)?;
    // upload_avatar_file(file_bytes, file.filename or f"avatar.{ext}", ...) menghitung ulang ekstensi
    let name = if filename.is_empty() { format!("avatar.{ext}") } else { filename };
    let key = store.put_avatar(user.id, &extension(&name), path).await?;
    sqlx::query("UPDATE users SET avatar_object_key = $1 WHERE id = $2").bind(&key).bind(user.id).execute(&st.db).await?;
    if let Some(old) = user.avatar_object_key.as_deref().filter(|k| !k.is_empty()) {
        store.delete_file(old).await?;
    }
    json(StatusCode::OK, &profile_json(st, &reload(st, user.id).await?)?)
}

pub async fn avatar_delete(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let user = bearer_user(&st.db, &st.cfg.jwt_secret, req.headers(), now_secs()).await?;
    if let Some(key) = user.avatar_object_key.as_deref().filter(|k| !k.is_empty()) {
        storage(st)?.delete_file(key).await?;
        sqlx::query("UPDATE users SET avatar_object_key = NULL WHERE id = $1").bind(user.id).execute(&st.db).await?;
    }
    json(StatusCode::OK, &profile_json(st, &reload(st, user.id).await?)?)
}
