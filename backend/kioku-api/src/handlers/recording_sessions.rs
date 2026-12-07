//! Sesi rekam langsung (`backend/app/services/recording_session.py`): mulai, kirim potongan,
//! selesai, status. `finish` tidak mengantre apa pun: worker Rust mengambil sesi `finalizing`
//! dari tabel `recording_sessions`.

use std::collections::BTreeSet;

use axum::body::Body;
use futures_util::StreamExt;
use http::{Request, Response, StatusCode};
use kioku_common::pycompat::py_strip;
use kioku_common::pyjson::PyValue;
use kioku_recording::session::{self as rs, chunk_key, chunk_prefix, ext_for_mime, index_of_key};
use sqlx::Row;
use uuid::Uuid;

use super::common::{dict, finish, int, json, json_body, opt_s, s, uuid_s};
use super::recordings::{rec_cfg, rec_storage, reject_if_pipeline_active, require_organizer, user};
use crate::fastapi::validate::{body_object, parse_int, parse_str, path_uuid, req, take};
use crate::fastapi::{ApiError, ErrorItem, LocPart};
use crate::routes::Matched;
use crate::state::ApiState;

fn not_found(msg: &str) -> ApiError {
    ApiError::detail(StatusCode::NOT_FOUND, msg)
}

/// `_get_meeting_or_404` versi sesi: meeting yang di-soft-delete dianggap tidak ada.
async fn meeting_or_404(st: &ApiState, meeting_id: Uuid) -> Result<(), ApiError> {
    let row = sqlx::query("SELECT 1 FROM meetings WHERE id = $1 AND deleted_at IS NULL").bind(meeting_id).fetch_optional(&st.db).await?;
    row.map(|_| ()).ok_or_else(|| not_found("Meeting tidak ditemukan."))
}

struct Session {
    id: Uuid,
    status: String,
    chunk_count: i32,
    error_message: Option<String>,
}

const SESSION_COLUMNS: &str = "id, status, chunk_count, error_message";

fn session_from(r: &sqlx::postgres::PgRow) -> Result<Session, sqlx::Error> {
    Ok(Session {
        id: r.try_get("id")?,
        status: r.try_get("status")?,
        chunk_count: r.try_get("chunk_count")?,
        error_message: r.try_get("error_message")?,
    })
}

async fn session_or_404(st: &ApiState, meeting_id: Uuid, session_id: Uuid) -> Result<Session, ApiError> {
    let row = sqlx::query(&format!("SELECT {SESSION_COLUMNS} FROM recording_sessions WHERE id = $1 AND meeting_id = $2"))
        .bind(session_id)
        .bind(meeting_id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| not_found("Sesi rekaman tidak ditemukan."))?;
    Ok(session_from(&row)?)
}

async fn find_active(st: &ApiState, meeting_id: Uuid) -> Result<Option<Session>, ApiError> {
    let row = sqlx::query(&format!(
        "SELECT {SESSION_COLUMNS} FROM recording_sessions WHERE meeting_id = $1 AND status IN ('recording', 'finalizing') LIMIT 1"
    ))
    .bind(meeting_id)
    .fetch_optional(&st.db)
    .await?;
    Ok(row.as_ref().map(session_from).transpose()?)
}

fn active_conflict(s: &Session) -> ApiError {
    ApiError::DetailExtra {
        status: StatusCode::CONFLICT,
        detail: "Sudah ada sesi rekaman aktif untuk meeting ini.".into(),
        extra: vec![("session_id", uuid_s(s.id)), ("chunk_count", int(s.chunk_count.into()))],
    }
}

/// Bentrok unique index sesi aktif: jawab dengan sesi pemenang; tanpa pemenang, `IntegrityError`
/// diteruskan ke handler global.
async fn winner_conflict(st: &ApiState, meeting_id: Uuid) -> ApiError {
    match find_active(st, meeting_id).await {
        Ok(Some(w)) => active_conflict(&w),
        Ok(None) => ApiError::Integrity,
        Err(e) => e,
    }
}

fn is_integrity(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if db.code().is_some_and(|c| c.starts_with("23")))
}

fn session_status_json(s_: &Session, status: StatusCode) -> Result<Response<Body>, ApiError> {
    json(
        status,
        &dict(vec![
            ("session_id", uuid_s(s_.id)),
            ("status", s(s_.status.clone())),
            ("chunk_count", int(s_.chunk_count.into())),
            ("error_message", opt_s(s_.error_message.clone())),
        ]),
    )
}

fn path_ids(m: &Matched, errs: &mut Vec<ErrorItem>) -> (Option<Uuid>, Option<Uuid>) {
    (take(errs, path_uuid(&m.params[0], "meeting_id")), take(errs, path_uuid(&m.params[1], "session_id")))
}

pub async fn start(st: &ApiState, m: Matched, req_: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req_).await?;
    let u = user(st, &parts.headers).await?;
    let mut errs = vec![];
    let meeting_id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    let mut mime = None;
    match body_object(&body) {
        Err(e) => errs.push(e),
        Ok(obj) => mime = take(&mut errs, req(obj, "mime_type", parse_str)),
    }
    finish(errs)?;
    let (meeting_id, mime) = (meeting_id.unwrap(), mime.unwrap());

    meeting_or_404(st, meeting_id).await?;
    require_organizer(st, meeting_id, u.id).await?;
    // `(mime_type or "").split(";")[0].strip().lower()`
    let base = py_strip(mime.text.split(';').next().unwrap_or("")).to_lowercase();
    if ext_for_mime(&base).is_none() {
        return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Tipe audio tidak didukung. Gunakan rekaman WebM, Ogg, atau MP4."));
    }
    reject_if_pipeline_active(st, meeting_id).await?;
    if let Some(active) = find_active(st, meeting_id).await? {
        return Err(active_conflict(&active));
    }
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO recording_sessions (id, meeting_id, user_id, mime_type, status, chunk_count, last_activity_at, created_at) \
         VALUES ($1, $2, $3, $4, 'recording', 0, now(), now())",
    )
    .bind(id)
    .bind(meeting_id)
    .bind(u.id)
    .bind(&base)
    .execute(&st.db)
    .await;
    match inserted {
        Ok(_) => {}
        Err(e) if is_integrity(&e) => return Err(winner_conflict(st, meeting_id).await),
        Err(e) => return Err(e.into()),
    }
    json(StatusCode::CREATED, &dict(vec![("session_id", uuid_s(id)), ("status", s(rs::RECORDING))]))
}

/// `index: int` di path: string → int gaya pydantic, error 422 di `("path", "index")`.
fn path_index(raw: &str) -> Result<i64, ErrorItem> {
    let v = PyValue::Str(kioku_common::pyjson::PyStr::new(raw));
    parse_int(&v).map_err(|f| f.at(vec![LocPart::Key("path"), LocPart::Key("index")], &v))
}

/// Baca body sampai `limit + 1` byte; sisanya dibuang tanpa disimpan (klien tetap selesai
/// mengirim, bukan putus di tengah).
async fn read_capped(body: Body, limit: usize) -> Result<Vec<u8>, ApiError> {
    let mut stream = body.into_data_stream();
    let mut data = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| ApiError::internal(e.to_string()))?;
        if data.len() <= limit {
            let room = limit + 1 - data.len();
            data.extend_from_slice(&chunk[..chunk.len().min(room)]);
        }
    }
    Ok(data)
}

pub async fn put_chunk(st: &ApiState, m: Matched, req_: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = req_.into_parts();
    let u = user(st, &parts.headers).await?;
    let mut errs = vec![];
    let (meeting_id, session_id) = path_ids(&m, &mut errs);
    let index = take(&mut errs, path_index(&m.params[2]));
    finish(errs)?;
    let (meeting_id, session_id, index) = (meeting_id.unwrap(), session_id.unwrap(), index.unwrap());

    let cfg = rec_cfg(st)?;
    let chunk_max = (cfg.chunk_max_size_mb.max(0) as usize).saturating_mul(1024 * 1024);
    let data = read_capped(body, chunk_max).await?;

    meeting_or_404(st, meeting_id).await?;
    require_organizer(st, meeting_id, u.id).await?;
    let session = session_or_404(st, meeting_id, session_id).await?;
    if session.status != rs::RECORDING {
        return Err(ApiError::detail(
            StatusCode::CONFLICT,
            format!("Sesi rekaman sudah tidak menerima potongan (status: {}).", session.status),
        ));
    }
    if index < 0 || index >= cfg.max_chunk_count() {
        return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Indeks potongan di luar rentang yang diizinkan."));
    }
    if data.is_empty() {
        return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Potongan audio kosong."));
    }
    if data.len() > chunk_max {
        return Err(ApiError::detail(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("Potongan melebihi ukuran maksimum {}MB.", cfg.chunk_max_size_mb),
        ));
    }
    let storage = rec_storage(st)?;
    let key = chunk_key(session.id, index);
    let stored = storage.list_objects(&chunk_prefix(session.id)).await.map_err(ApiError::Internal)?;
    let existing = stored.iter().find(|(k, _)| *k == key).map(|(_, n)| *n);
    let total_after = stored.iter().map(|(_, n)| *n).sum::<i64>() - existing.unwrap_or(0) + data.len() as i64;
    if total_after > cfg.limits.max_upload_size_mb * 1024 * 1024 {
        return Err(ApiError::detail(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("Total ukuran rekaman melebihi batas {}MB.", cfg.limits.max_upload_size_mb),
        ));
    }
    storage.put_bytes(&key, data).await.map_err(ApiError::Internal)?;
    let chunk_count = stored.len() as i64 + if existing.is_some() { 0 } else { 1 };
    sqlx::query("UPDATE recording_sessions SET chunk_count = $2, last_activity_at = now() WHERE id = $1")
        .bind(session.id)
        .bind(chunk_count as i32)
        .execute(&st.db)
        .await?;
    json(StatusCode::OK, &dict(vec![("chunk_count", int(chunk_count))]))
}

pub async fn finish_session(st: &ApiState, m: Matched, req_: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req_).await?;
    let u = user(st, &parts.headers).await?;
    let mut errs = vec![];
    let (meeting_id, session_id) = path_ids(&m, &mut errs);
    let mut total = None;
    match body_object(&body) {
        Err(e) => errs.push(e),
        Ok(obj) => total = take(&mut errs, req(obj, "total_chunks", parse_int)),
    }
    finish(errs)?;
    let (meeting_id, session_id, total) = (meeting_id.unwrap(), session_id.unwrap(), total.unwrap());

    meeting_or_404(st, meeting_id).await?;
    require_organizer(st, meeting_id, u.id).await?;
    let session = session_or_404(st, meeting_id, session_id).await?;
    if session.status == rs::FINALIZING || session.status == rs::FINALIZED {
        return session_status_json(&session, StatusCode::ACCEPTED);
    }
    if session.status == rs::ABANDONED {
        return Err(ApiError::detail(
            StatusCode::CONFLICT,
            "Sesi rekaman ini sudah dibuang (terlantar atau masa simpannya habis). Mulai rekaman baru.",
        ));
    }
    let cfg = rec_cfg(st)?;
    if total < 1 || total > cfg.max_chunk_count() {
        return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Jumlah potongan di luar rentang yang diizinkan."));
    }
    let stored: BTreeSet<i64> = rec_storage(st)?
        .list_objects(&chunk_prefix(session.id))
        .await
        .map_err(ApiError::Internal)?
        .iter()
        .filter_map(|(k, _)| index_of_key(k))
        .collect();
    let missing: Vec<PyValue> = (0..total).filter(|i| !stored.contains(i)).map(int).collect();
    if !missing.is_empty() {
        return Err(ApiError::DetailExtra {
            status: StatusCode::CONFLICT,
            detail: "Potongan rekaman belum lengkap. Kirim ulang potongan yang hilang lalu selesaikan lagi.".into(),
            extra: vec![("missing_indices", PyValue::List(missing))],
        });
    }
    // Klaim atomik: hanya `recording`/`failed` yang pindah ke `finalizing` (antrean worker).
    let claimed = sqlx::query(
        "UPDATE recording_sessions SET status = 'finalizing', chunk_count = $2, error_message = NULL, finished_at = NULL, \
         last_activity_at = now(), finalize_locked_until = NULL WHERE id = $1 AND status IN ('recording', 'failed')",
    )
    .bind(session.id)
    .bind(total as i32)
    .execute(&st.db)
    .await;
    match claimed {
        Ok(_) => {}
        Err(e) if is_integrity(&e) => return Err(winner_conflict(st, meeting_id).await),
        Err(e) => return Err(e.into()),
    }
    let session = session_or_404(st, meeting_id, session_id).await?;
    session_status_json(&session, StatusCode::ACCEPTED)
}

pub async fn get(st: &ApiState, m: Matched, req_: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req_.headers()).await?;
    let mut errs = vec![];
    let (meeting_id, session_id) = path_ids(&m, &mut errs);
    finish(errs)?;
    let (meeting_id, session_id) = (meeting_id.unwrap(), session_id.unwrap());
    meeting_or_404(st, meeting_id).await?;
    require_organizer(st, meeting_id, u.id).await?;
    let session = session_or_404(st, meeting_id, session_id).await?;
    session_status_json(&session, StatusCode::OK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_index_reports_pydantic_int_error() {
        assert_eq!(path_index(" 7 ").unwrap(), 7);
        assert_eq!(path_index("-1").unwrap(), -1);
        let e = path_index("abc").unwrap_err();
        assert_eq!((e.kind, e.loc), ("int_parsing", vec![LocPart::Key("path"), LocPart::Key("index")]));
    }

    #[tokio::test]
    async fn read_capped_keeps_one_byte_over_limit() {
        let body = Body::from(vec![1u8; 50]);
        assert_eq!(read_capped(body, 10).await.unwrap().len(), 11);
        assert_eq!(read_capped(Body::from(vec![1u8; 5]), 10).await.unwrap().len(), 5);
    }
}
