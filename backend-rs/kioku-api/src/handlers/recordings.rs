//! Endpoint rekaman (`backend/app/routers/recordings.py` + `services/recording.py`): upload,
//! status pipeline, putar audio, hapus. Rekaman baru hanya ditulis `queued`; worker Rust yang
//! mengambilnya dari tabel (kelompok `recordings` mensyaratkan `PIPELINE_ENGINE=rust`).

use axum::body::Body;
use bytes::Bytes;
use http::{header, HeaderValue, Request, Response, StatusCode};
use kioku_common::pyjson::PyValue;
use kioku_recording::storage::RecStorage;
use kioku_recording::store::{self, StoreError};
use sqlx::Row;
use uuid::Uuid;

use super::common::{dict, finish, int, json, jsonb, no_content, opt_s, s, ts, uuid_s};
use crate::config::RecordingConfig;
use crate::fastapi::auth::{bearer_user, now_secs, CurrentUser};
use crate::fastapi::multipart::{read_form, FormValue};
use crate::fastapi::validate::{path_uuid, take};
use crate::fastapi::{ApiError, ErrorItem, LocPart};
use crate::routes::Matched;
use crate::state::ApiState;

pub(super) fn not_found(msg: &str) -> ApiError {
    ApiError::detail(StatusCode::NOT_FOUND, msg)
}

pub(super) fn forbidden(msg: &str) -> ApiError {
    ApiError::detail(StatusCode::FORBIDDEN, msg)
}

pub(super) async fn user(st: &ApiState, headers: &http::HeaderMap) -> Result<CurrentUser, ApiError> {
    bearer_user(&st.db, &st.cfg.jwt_secret, headers, now_secs()).await
}

pub(super) fn rec_cfg(st: &ApiState) -> Result<&RecordingConfig, ApiError> {
    st.cfg.recordings.as_ref().ok_or_else(|| ApiError::internal("kelompok recordings tidak dikonfigurasi"))
}

pub(super) fn rec_storage(st: &ApiState) -> Result<&RecStorage, ApiError> {
    st.rec_storage.as_ref().ok_or_else(|| ApiError::internal("storage rekaman tidak dikonfigurasi"))
}

pub(super) fn store_err(e: StoreError) -> ApiError {
    match e {
        StoreError::Http { status, detail } => {
            ApiError::detail(StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), detail)
        }
        StoreError::Internal(e) => ApiError::Internal(e),
        // Hanya mungkin dengan `SessionFinalize` (worker), bukan dari upload endpoint.
        StoreError::LeaseLost => ApiError::internal("klaim sesi hilang"),
    }
}

/// `_require_organizer`.
pub(super) async fn require_organizer(st: &ApiState, meeting_id: Uuid, user_id: Uuid) -> Result<(), ApiError> {
    let row = sqlx::query("SELECT 1 FROM meeting_participants WHERE meeting_id = $1 AND user_id = $2 AND role = 'organizer' LIMIT 1")
        .bind(meeting_id)
        .bind(user_id)
        .fetch_optional(&st.db)
        .await?;
    row.map(|_| ()).ok_or_else(|| forbidden("Only organizer can perform this action"))
}

/// `_reject_if_pipeline_active` untuk rekaman meeting (kalau ada).
pub(super) async fn reject_if_pipeline_active(st: &ApiState, meeting_id: Uuid) -> Result<(), ApiError> {
    let status = store::existing_status(&st.db, meeting_id).await?;
    match store::pipeline_active_error(status.as_deref()) {
        Some(e) => Err(store_err(e)),
        None => Ok(()),
    }
}

/// `_get_meeting_or_404` (tanpa filter soft-delete, seperti Python).
async fn meeting_or_404(st: &ApiState, meeting_id: Uuid) -> Result<(), ApiError> {
    let row = sqlx::query("SELECT 1 FROM meetings WHERE id = $1").bind(meeting_id).fetch_optional(&st.db).await?;
    row.map(|_| ()).ok_or_else(|| not_found("Meeting not found"))
}

/// `_require_participant`.
async fn require_participant(st: &ApiState, meeting_id: Uuid, user_id: Uuid) -> Result<(), ApiError> {
    let row = sqlx::query("SELECT 1 FROM meeting_participants WHERE meeting_id = $1 AND user_id = $2 LIMIT 1")
        .bind(meeting_id)
        .bind(user_id)
        .fetch_optional(&st.db)
        .await?;
    row.map(|_| ()).ok_or_else(|| forbidden("Not authorized to access this meeting"))
}

/// `(filename).rsplit(".", 1)[-1].lower()` kalau ada titik, selain itu `""`.
fn extension(filename: &str) -> String {
    match filename.rsplit_once('.') {
        Some((_, ext)) => ext.to_lowercase(),
        None => String::new(),
    }
}

pub async fn upload(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = req.into_parts();
    let form = read_form(&parts.headers, body).await?;
    let _u = user(st, &parts.headers).await?;
    let mut errs = vec![];
    let meeting_id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    let file_err = |kind: &'static str, msg: &str, input: PyValue, ctx| ErrorItem {
        kind,
        loc: vec![LocPart::Key("body"), LocPart::Key("file")],
        msg: msg.into(),
        input,
        ctx,
    };
    let file = match form.get("file") {
        None => {
            errs.push(file_err("missing", "Field required", PyValue::Null, None));
            None
        }
        Some(FormValue::Text(t)) => {
            errs.push(file_err(
                "value_error",
                "Value error, Expected UploadFile, received: <class 'str'>",
                s(t.clone()),
                Some(vec![("error", PyValue::Dict(vec![]))]),
            ));
            None
        }
        Some(FormValue::File { filename, path, .. }) => Some((filename.clone(), path)),
    };
    finish(errs)?;
    let (meeting_id, (filename, path)) = (meeting_id.unwrap(), file.unwrap());
    let user_id = _u.id;

    meeting_or_404(st, meeting_id).await?;
    require_organizer(st, meeting_id, user_id).await?;
    reject_if_pipeline_active(st, meeting_id).await?;

    let cfg = rec_cfg(st)?;
    let ext = extension(&filename);
    if !cfg.allowed_formats.contains(&ext) {
        return Err(ApiError::detail(
            StatusCode::BAD_REQUEST,
            format!("Invalid file format. Allowed: {}", cfg.allowed_formats.join(", ")),
        ));
    }
    let stored = store::store_recording_result(&st.db, rec_storage(st)?, &cfg.limits, meeting_id, path, &ext, None)
        .await
        .map_err(store_err)?;
    json(
        StatusCode::ACCEPTED,
        &dict(vec![
            ("id", uuid_s(stored.id)),
            ("file_url", s(stored.file_url)),
            ("duration", PyValue::Float(stored.duration)),
            ("size", int(stored.size)),
            ("uploaded_at", ts(Some(stored.uploaded_at))),
            ("processing_status", s("queued")),
            ("audio_deleted_at", PyValue::Null),
        ]),
    )
}

/// Auth + path untuk status/audio: meeting ada, viewer peserta.
async fn participant_recording(st: &ApiState, m: &Matched, headers: &http::HeaderMap) -> Result<sqlx::postgres::PgRow, ApiError> {
    let u = user(st, headers).await?;
    let mut errs = vec![];
    let meeting_id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    finish(errs)?;
    let meeting_id = meeting_id.unwrap();
    meeting_or_404(st, meeting_id).await?;
    require_participant(st, meeting_id, u.id).await?;
    sqlx::query(
        "SELECT file_url, size, processing_status::text AS status, processing_steps::text AS steps, error_message, \
         audio_deleted_at FROM recordings WHERE meeting_id = $1",
    )
    .bind(meeting_id)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| not_found("Recording not found"))
}

pub async fn status(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let r = participant_recording(st, &m, req.headers()).await?;
    json(
        StatusCode::OK,
        &dict(vec![
            ("processing_status", s(r.try_get::<String, _>("status")?)),
            ("steps", jsonb(r.try_get("steps")?)?),
            ("error", opt_s(r.try_get("error_message")?)),
        ]),
    )
}

/// `audio_deleted_detail()`.
pub fn audio_deleted_detail(retention_days: i64) -> String {
    format!("Audio rekaman dihapus otomatis setelah {retention_days} hari. Transkrip dan notulen tetap tersedia.")
}

fn audio_content_type(file_url: &str) -> &'static str {
    match extension(file_url).as_str() {
        "mp3" => "audio/mpeg",
        "mp4" => "audio/mp4",
        "wav" => "audio/wav",
        "m4a" => "audio/x-m4a",
        _ => "application/octet-stream",
    }
}

pub async fn audio(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let r = participant_recording(st, &m, req.headers()).await?;
    let deleted: Option<chrono::DateTime<chrono::Utc>> = r.try_get("audio_deleted_at")?;
    if deleted.is_some() {
        return Err(ApiError::detail(StatusCode::GONE, audio_deleted_detail(rec_cfg(st)?.audio_retention_days)));
    }
    let file_url: String = r.try_get("file_url")?;
    let size: i64 = r.try_get("size")?;
    let stream = match rec_storage(st)?.get_stream(&file_url).await.map_err(ApiError::Internal)? {
        Ok(b) => b,
        Err(_) => return Err(not_found("Recording file not found in storage")),
    };
    let body = futures_util::stream::unfold(stream, |mut bs| async move {
        bs.next().await.map(|chunk| (chunk.map(Bytes::from).map_err(std::io::Error::other), bs))
    });
    // StreamingResponse(headers={"Content-Length": ...}, media_type=...): header eksplisit dulu.
    let mut resp = Response::new(Body::from_stream(body));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(audio_content_type(&file_url)));
    Ok(resp)
}

pub async fn delete(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let mut errs = vec![];
    let meeting_id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    finish(errs)?;
    let meeting_id = meeting_id.unwrap();
    meeting_or_404(st, meeting_id).await?;
    require_organizer(st, meeting_id, u.id).await?;
    let row = sqlx::query("SELECT id, file_url, processing_status::text AS status FROM recordings WHERE meeting_id = $1")
        .bind(meeting_id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| not_found("Recording not found"))?;
    let status: String = row.try_get("status")?;
    if let Some(e) = store::pipeline_active_error(Some(&status)) {
        return Err(store_err(e));
    }
    let (id, file_url): (Uuid, String) = (row.try_get("id")?, row.try_get("file_url")?);
    rec_storage(st)?.delete_file(&file_url).await.map_err(ApiError::Internal)?;
    // Hanya file audio dan baris rekaman: transkrip, ringkasan, action item, notulen tetap ada.
    sqlx::query("DELETE FROM recordings WHERE id = $1").bind(id).execute(&st.db).await?;
    Ok(no_content())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_and_content_type_follow_python() {
        assert_eq!(extension("Rapat.Final.MP3"), "mp3");
        assert_eq!(extension("tanpa_titik"), "");
        assert_eq!(extension("akhir."), "");
        assert_eq!(audio_content_type("recordings/x/a.m4a"), "audio/x-m4a");
        assert_eq!(audio_content_type("recordings/x/a.ogg"), "application/octet-stream");
        assert_eq!(audio_content_type("tanpa"), "application/octet-stream");
    }
}
