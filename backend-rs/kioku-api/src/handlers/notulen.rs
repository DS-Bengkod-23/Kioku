//! Kelompok `notulen` (`routers/notulen.py`, logika `services/notulen.py`): edit ringkasan dan
//! ganti nama speaker. Hanya organizer; tidak menyaring `deleted_at` (sama seperti
//! `get_organizer_meeting` Python). Edit ringkasan mencatat `meetings.notulen_edited_at`;
//! ganti nama speaker tidak (nama speaker tidak masuk email/PDF notulen).

use axum::body::Body;
use chrono::Utc;
use http::{Request, Response, StatusCode};
use kioku_common::pycompat::py_strip;
use kioku_common::pyjson::{dumps, PyStr, PyValue};
use sqlx::Row;
use uuid::Uuid;

use super::common::{dict, finish, json, json_body, jsonb, s, text, uuid_s};
use super::meeting_view::{load_meeting, MeetingRow};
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

