//! Kelompok `notulen` (`routers/notulen.py`, logika `services/notulen.py`): edit ringkasan dan
//! ganti nama speaker. Hanya organizer; tidak menyaring `deleted_at` (sama seperti
//! `get_organizer_meeting` Python). Edit ringkasan mencatat `meetings.notulen_edited_at`;
//! ganti nama speaker tidak (nama speaker tidak masuk email/PDF notulen).

use axum::body::Body;
use chrono::Utc;
use http::{header, HeaderValue, Request, Response, StatusCode};
use kioku_common::pycompat::py_strip;
use kioku_common::pyjson::{dumps, PyStr, PyValue};
use sqlx::Row;
use uuid::Uuid;

use super::common::{dict, finish, json, json_body, jsonb, opt_date, opt_s, opt_uuid, s, text, uuid_s};
use super::meeting_view::{latest_published, load_action_items, load_meeting, notulen_meta, MeetingRow};
use super::notulen_send;
use crate::fastapi::auth::{bearer_user, now_secs, CurrentUser};
use crate::fastapi::validate::{
    body_object, opt, opt_str_list_all, parse_str, path_uuid, raw_field, req_str_dict_nonempty, take, value_error,
};
use crate::fastapi::{ApiError, ErrorItem};
use crate::routes::Matched;
use crate::state::ApiState;

const ORGANIZER_ONLY: &str = "Hanya organizer yang bisa mengedit notulen";
const NOT_AVAILABLE: &str = "Notulen belum tersedia";

async fn user(st: &ApiState, headers: &http::HeaderMap) -> Result<CurrentUser, ApiError> {
    bearer_user(&st.db, &st.cfg.jwt_secret, headers, now_secs()).await
}

fn not_found(msg: &str) -> ApiError {
    ApiError::detail(StatusCode::NOT_FOUND, msg)
}

/// `get_organizer_meeting`: 404 kalau tidak ada, 403 kalau bukan organizer.
pub(crate) async fn organizer_meeting(st: &ApiState, id: Uuid, user: &CurrentUser) -> Result<MeetingRow, ApiError> {
    let m = load_meeting(&st.db, id).await?.ok_or_else(|| not_found("Meeting not found"))?;
    if m.organizer_id != user.id {
        return Err(ApiError::detail(StatusCode::FORBIDDEN, ORGANIZER_ONLY));
    }
    Ok(m)
}

fn stripped(s: &PyStr) -> PyStr {
    PyStr { text: py_strip(&s.text).to_string(), lone_surrogate: s.lone_surrogate }
}

/// `_clean_items`: strip tiap item, buang yang kosong.
fn clean_items(items: Vec<PyStr>) -> Result<PyValue, ApiError> {
    let kept: Vec<PyValue> =
        items.iter().map(stripped).filter(|s| !s.text.is_empty()).map(|s| text(s).map(|t| PyValue::Str(PyStr::new(t)))).collect::<Result<_, _>>()?;
    Ok(PyValue::List(kept))
}

fn dump(v: &PyValue) -> Result<String, ApiError> {
    dumps(v).map_err(|e| ApiError::internal(format!("json: {e:?}")))
}

/// `PATCH /meetings/{id}/summary` (`SummaryUpdateRequest`): field parsial; `null` = tidak diubah.
pub async fn update_summary(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let u = user(st, &parts.headers).await?;
    let mut errs: Vec<ErrorItem> = vec![];
    let id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    let (mut tldr, mut decisions, mut topics) = (None, None, None);
    match body_object(&body) {
        Err(e) => errs.push(e),
        Ok(obj) => {
            if let Some(Some(Some(t))) = take(&mut errs, opt(obj, "tldr", parse_str)) {
                let t = stripped(&t);
                if t.text.is_empty() {
                    errs.push(value_error("tldr", raw_field(obj, "tldr").expect("tldr ada"), "Ringkasan eksekutif tidak boleh kosong"));
                } else {
                    tldr = Some(t);
                }
            }
            for (name, slot) in [("decisions", &mut decisions), ("topics", &mut topics)] {
                match opt_str_list_all(obj, name) {
                    Ok(v) => *slot = v.flatten(),
                    Err(e) => errs.extend(e),
                }
            }
        }
    }
    finish(errs)?;
    let id = id.expect("lolos validasi");
    organizer_meeting(st, id, &u).await?;
    let summary_id: Uuid = sqlx::query("SELECT id FROM summaries WHERE meeting_id = $1")
        .bind(id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| not_found(NOT_AVAILABLE))?
        .get("id");
    let tldr = tldr.map(text).transpose()?;
    let decisions = decisions.map(clean_items).transpose()?.map(|v| dump(&v)).transpose()?;
    let topics = topics.map(clean_items).transpose()?.map(|v| dump(&v)).transpose()?;

    let mut tx = st.db.begin().await?;
    let row = sqlx::query(
        "UPDATE summaries SET tldr = COALESCE($2, tldr), decisions = COALESCE($3::jsonb, decisions), \
         topics = COALESCE($4::jsonb, topics) WHERE id = $1 \
         RETURNING id, tldr, decisions::text AS decisions, topics::text AS topics",
    )
    .bind(summary_id)
    .bind(tldr)
    .bind(decisions)
    .bind(topics)
    .fetch_one(&mut *tx)
    .await?;
    // Edit apa pun (juga body `{}`) mencatat waktu edit, seperti `mark_edited` Python.
    sqlx::query("UPDATE meetings SET notulen_edited_at = $2 WHERE id = $1").bind(id).bind(Utc::now()).execute(&mut *tx).await?;
    tx.commit().await?;
    json(
        StatusCode::OK,
        &dict(vec![
            ("id", uuid_s(row.get("id"))),
            ("tldr", s(row.get::<String, _>("tldr"))),
            ("decisions", jsonb(row.get("decisions"))?),
            ("topics", jsonb(row.get("topics"))?),
        ]),
    )
}

/// `PATCH /meetings/{id}/transcript/speakers` (`SpeakerRenameRequest`): semua label dicek dulu,
/// rename parsial tidak pernah tersimpan.
pub async fn rename_speakers(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let u = user(st, &parts.headers).await?;
    let mut errs: Vec<ErrorItem> = vec![];
    let id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    let mut renames: Vec<(PyStr, PyStr)> = vec![];
    match body_object(&body) {
        Err(e) => errs.push(e),
        Ok(obj) => match req_str_dict_nonempty(obj, "renames") {
            Err(e) => errs.extend(e),
            Ok(pairs) => {
                renames = pairs.into_iter().map(|(k, v)| (k, stripped(&v))).collect();
                // `len()` Python = jumlah code point.
                if renames.iter().any(|(_, n)| !(1..=100).contains(&n.text.chars().count())) {
                    errs.push(value_error("renames", raw_field(obj, "renames").expect("renames ada"), "Nama speaker harus 1-100 karakter"));
                }
            }
        },
    }
    finish(errs)?;
    let id = id.expect("lolos validasi");
    organizer_meeting(st, id, &u).await?;
    let row = sqlx::query("SELECT id, segments::text AS segments FROM transcripts WHERE meeting_id = $1")
        .bind(id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| not_found(NOT_AVAILABLE))?;
    let transcript_id: Uuid = row.get("id");
    let PyValue::List(segments) = jsonb(row.get("segments"))? else {
        return Err(ApiError::internal("segments bukan list"));
    };
    let speaker = |seg: &PyValue| -> PyValue {
        match seg {
            PyValue::Dict(items) => items.iter().find(|(k, _)| k.text == "speaker").map(|(_, v)| v.clone()).unwrap_or(PyValue::Null),
            _ => PyValue::Null,
        }
    };
    let existing: Vec<PyValue> = segments.iter().map(speaker).collect();
    for (label, _) in &renames {
        let label_v = PyValue::Str(label.clone());
        if !existing.contains(&label_v) {
            return Err(ApiError::detail(StatusCode::BAD_REQUEST, &format!("Speaker '{}' tidak ada di transkrip", label.text)));
        }
    }
    // `{**seg, "speaker": renames.get(old, old)}`: kunci `speaker` yang belum ada ditambahkan di akhir.
    let mut renamed = Vec::with_capacity(segments.len());
    for seg in segments {
        let PyValue::Dict(mut items) = seg else { return Err(ApiError::internal("segmen bukan dict")) };
        let old = items.iter().find(|(k, _)| k.text == "speaker").map(|(_, v)| v.clone()).unwrap_or(PyValue::Null);
        let new = match &old {
            PyValue::Str(o) => renames.iter().find(|(l, _)| l == o).map(|(_, n)| PyValue::Str(n.clone())).unwrap_or(old.clone()),
            _ => old.clone(),
        };
        match items.iter_mut().find(|(k, _)| k.text == "speaker") {
            Some(slot) => slot.1 = new,
            None => items.push((PyStr::new("speaker"), new)),
        }
        renamed.push(PyValue::Dict(items));
    }
    let for_db = dump(&PyValue::List(renamed))?;
    if renames.iter().any(|(_, n)| n.lone_surrogate) {
        return Err(ApiError::internal("string tidak bisa di-encode UTF-8"));
    }
    let row = sqlx::query("UPDATE transcripts SET segments = $2::jsonb WHERE id = $1 RETURNING id, segments::text AS segments")
        .bind(transcript_id)
        .bind(for_db)
        .fetch_one(&st.db)
        .await?;
    json(StatusCode::OK, &dict(vec![("id", uuid_s(row.get("id"))), ("segments", jsonb(row.get("segments"))?)]))
}


/// `build_published_snapshot`: isi notulen yang dikirim (item urut `id`, nama assignee = nama akun
/// atau email peserta).
async fn published_snapshot(tx: &mut sqlx::PgConnection, meeting_id: Uuid) -> Result<String, ApiError> {
    let sum = sqlx::query("SELECT tldr, decisions::text AS decisions, topics::text AS topics FROM summaries WHERE meeting_id = $1")
        .bind(meeting_id)
        .fetch_one(&mut *tx)
        .await?;
    let items = sqlx::query(
        "SELECT ai.id, ai.task, ai.assignee_participant_id, COALESCE(u.name, p.email) AS assignee_name, ai.due_date \
         FROM action_items ai LEFT JOIN meeting_participants p ON p.id = ai.assignee_participant_id \
         LEFT JOIN users u ON u.id = p.user_id WHERE ai.meeting_id = $1 ORDER BY ai.id",
    )
    .bind(meeting_id)
    .fetch_all(&mut *tx)
    .await?;
    let items = items
        .iter()
        .map(|r| {
            Ok(dict(vec![
                ("id", uuid_s(r.try_get("id")?)),
                ("task", s(r.try_get::<String, _>("task")?)),
                ("assignee_participant_id", opt_uuid(r.try_get("assignee_participant_id")?)),
                ("assignee_name", opt_s(r.try_get("assignee_name")?)),
                ("due_date", opt_date(r.try_get("due_date")?)),
            ]))
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    dump(&dict(vec![
        ("tldr", s(sum.try_get::<String, _>("tldr")?)),
        ("decisions", jsonb(sum.try_get("decisions")?)?),
        ("topics", jsonb(sum.try_get("topics")?)?),
        ("action_items", PyValue::List(items)),
    ]))
}

/// Kunci baris meeting `FOR UPDATE` di dalam transaksi tulis agar dua publish/kirim ulang
/// bersamaan tidak sama-sama lolos cek status lalu menerbitkan dua versi beruntun.
async fn lock_meeting_state(
    tx: &mut sqlx::PgConnection,
    meeting_id: Uuid,
) -> Result<(Option<String>, Option<chrono::DateTime<Utc>>, bool), ApiError> {
    let row = sqlx::query(
        "SELECT notulen_status::text AS notulen_status, notulen_edited_at FROM meetings WHERE id = $1 FOR UPDATE",
    )
    .bind(meeting_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| not_found("Meeting not found"))?;
    let status: Option<String> = row.try_get("notulen_status")?;
    let edited_at: Option<chrono::DateTime<Utc>> = row.try_get("notulen_edited_at")?;
    let has_sum = sqlx::query("SELECT 1 FROM summaries WHERE meeting_id = $1")
        .bind(meeting_id)
        .fetch_optional(&mut *tx)
        .await?
        .is_some();
    Ok((status, edited_at, has_sum))
}

/// `_send_new_version`: versi published berikutnya (nomor dari DB di dalam transaksi yang sudah
/// mengunci baris `meetings`), status `published`, lalu kirim di latar. Unique (meeting_id, version)
/// tetap dijaga sebagai pelindung berlapis → 409 khusus.
async fn send_new_version(
    st: &ApiState,
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    meeting_id: Uuid,
    user_id: Uuid,
    edited_at: Option<chrono::DateTime<Utc>>,
) -> Result<Response<Body>, ApiError> {
    let latest: Option<i32> = sqlx::query_scalar(
        "SELECT max(version) FROM notulen_versions WHERE meeting_id = $1 AND kind = 'published'",
    )
    .bind(meeting_id)
    .fetch_one(&mut *tx)
    .await?;
    let version = latest.unwrap_or(0) + 1;
    let content = published_snapshot(&mut tx, meeting_id).await?;
    let created_at = edited_at.map_or_else(Utc::now, |ed| Utc::now().max(ed));
    let insert = sqlx::query(
        "INSERT INTO notulen_versions (id, meeting_id, kind, version, content, created_by, created_at) \
         VALUES ($1, $2, 'published', $3, $4::jsonb, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(meeting_id)
    .bind(version)
    .bind(content)
    .bind(user_id)
    .bind(created_at)
    .execute(&mut *tx)
    .await;
    let conflict = || ApiError::detail(StatusCode::CONFLICT, "Notulen sedang dikirim, muat ulang halaman");
    match insert {
        Err(sqlx::Error::Database(e)) if e.code().is_some_and(|c| c.starts_with("23")) => return Err(conflict()),
        r => r?,
    };
    sqlx::query("UPDATE meetings SET notulen_status = 'published' WHERE id = $1").bind(meeting_id).execute(&mut *tx).await?;
    match tx.commit().await {
        Err(sqlx::Error::Database(e)) if e.code().is_some_and(|c| c.starts_with("23")) => return Err(conflict()),
        r => r?,
    }
    notulen_send::spawn_send(st, meeting_id, version);
    let m = load_meeting(&st.db, meeting_id).await?.ok_or_else(|| not_found("Meeting not found"))?;
    let latest = latest_published(&st.db, meeting_id).await?;
    let items = load_action_items(&st.db, meeting_id).await?;
    json(StatusCode::OK, &notulen_meta(&m, latest, &items, false))
}

async fn has_summary(st: &ApiState, meeting_id: Uuid) -> Result<bool, ApiError> {
    Ok(sqlx::query("SELECT 1 FROM summaries WHERE meeting_id = $1").bind(meeting_id).fetch_optional(&st.db).await?.is_some())
}

/// `POST /meetings/{id}/notulen/publish` (draft → published v1, atau v berikutnya bila draft lagi).
pub async fn publish(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let mut errs = vec![];
    let id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    finish(errs)?;
    let id = id.expect("lolos validasi");
    organizer_meeting(st, id, &u).await?;
    let mut tx = st.db.begin().await?;
    let (status, edited_at, has_sum) = lock_meeting_state(&mut tx, id).await?;
    if !has_sum || status.is_none() {
        return Err(not_found(NOT_AVAILABLE));
    }
    if status.as_deref() != Some("draft") {
        return Err(ApiError::detail(StatusCode::CONFLICT, "Notulen sudah dipublikasikan"));
    }
    send_new_version(st, tx, id, u.id, edited_at).await
}

/// `POST /meetings/{id}/notulen/resend`: hanya kalau ada perubahan sejak versi terakhir.
pub async fn resend(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let mut errs = vec![];
    let id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    finish(errs)?;
    let id = id.expect("lolos validasi");
    organizer_meeting(st, id, &u).await?;
    let mut tx = st.db.begin().await?;
    let (status, edited_at, has_sum) = lock_meeting_state(&mut tx, id).await?;
    if !has_sum {
        return Err(not_found(NOT_AVAILABLE));
    }
    if status.as_deref() != Some("published") {
        return Err(ApiError::detail(StatusCode::CONFLICT, "Notulen belum dipublikasikan"));
    }
    let latest: Option<(i32, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT version, created_at FROM notulen_versions WHERE meeting_id = $1 AND kind = 'published' \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let unsent = matches!((latest, edited_at), (Some((_, created)), Some(edited)) if edited > created);
    if !unsent {
        return Err(ApiError::detail(StatusCode::CONFLICT, "Tidak ada perubahan sejak versi terakhir"));
    }
    send_new_version(st, tx, id, u.id, edited_at).await
}

/// `Content-Disposition` PDF rapat. Starlette meng-encode nilai header sebagai latin-1: judul dengan
/// karakter di luar latin-1 (mis. `日本`, yang lolos `isalnum`) → 500 plain text, seperti Python.
pub(crate) fn content_disposition(title: &str) -> Result<HeaderValue, ApiError> {
    let v = format!("attachment; filename=\"notulen-{}.pdf\"", kioku_common::mail::safe_title(title));
    if v.chars().any(|c| c as u32 > 0xFF) {
        return Err(ApiError::internal("UnicodeEncodeError: nilai header di luar latin-1"));
    }
    let latin1: Vec<u8> = v.chars().map(|c| c as u8).collect();
    HeaderValue::from_bytes(&latin1).map_err(|e| ApiError::internal(format!("header: {e}")))
}

pub(crate) fn pdf_assets(st: &ApiState) -> Result<std::sync::Arc<crate::pdf::PdfAssets>, ApiError> {
    st.pdf.clone().ok_or_else(|| ApiError::internal("aset PDF tidak dimuat (kelompok notulen tidak aktif)"))
}

/// `GET /meetings/{id}/notulen.pdf`: akses seperti `get_meeting` (peserta), semua action item.
pub async fn meeting_pdf(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let mut errs = vec![];
    let id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    finish(errs)?;
    let id = id.expect("lolos validasi");
    let meeting = super::meetings::participant_meeting(st, id, u.id).await?;
    if !has_summary(st, id).await? || !meeting.notulen_visible(Some(u.id)) {
        return Err(not_found(NOT_AVAILABLE));
    }
    let (input, _) = notulen_send::build_input(&st.db, &st.cfg.org_name, id, None).await?.ok_or_else(|| not_found(NOT_AVAILABLE))?;
    let disposition = content_disposition(&meeting.title)?;
    let pdf = notulen_send::render_pdf(pdf_assets(st)?, input).await?;
    let len = pdf.len();
    let mut resp = Response::new(Body::from(pdf));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_DISPOSITION, disposition);
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/pdf"));
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::content_disposition;

    #[test]
    fn content_disposition_follows_starlette_latin1() {
        assert!(content_disposition("Rapat 日本").is_err());
        let v = content_disposition("Rapat/Q4: é").unwrap();
        assert_eq!(v.as_bytes(), b"attachment; filename=\"notulen-Rapat_Q4_ \xe9.pdf\"");
    }
}
