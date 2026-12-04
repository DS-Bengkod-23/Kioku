//! Kelompok `action_items`: `POST /meetings/{id}/action-items` (`routers/meetings.py`) dan
//! `routers/action_items.py`, logika `services/action_item.py`. Siapa boleh ubah apa:
//! status → organizer atau assignee saat ini; assignee, tenggat, teks, `dismiss_review` →
//! organizer saja; notulen draft tidak terlihat oleh non-organizer (404, bukan 403, supaya
//! keberadaan item draft tidak bocor). Edit isi (bukan toggle status) mencatat
//! `meetings.notulen_edited_at`.

use axum::body::Body;
use chrono::{NaiveDate, Utc};
use http::{Request, Response, StatusCode};
use kioku_common::pyjson::PyValue;
use sqlx::Row;
use uuid::Uuid;

use super::common::{bare_no_content, dict, finish, json, json_body, opt_date, s, text, ts, uuid_s};
use super::meeting_view::{load_action_item, load_meeting, ActionItemRow};
use crate::fastapi::auth::{bearer_user, now_secs, CurrentUser};
use crate::fastapi::validate::{
    body_object, opt, parse_bool, parse_date, parse_enum, parse_str, parse_uuid, path_uuid, query_last, query_opt, raw_field,
    req as required, take, value_error,
};
use crate::fastapi::ApiError;
use crate::routes::Matched;
use crate::state::ApiState;

const AI_STATUS: &[&str] = &["open", "done"];
const ORGANIZER_ONLY: &str = "Hanya organizer yang bisa mengedit notulen";

async fn user(st: &ApiState, headers: &http::HeaderMap) -> Result<CurrentUser, ApiError> {
    bearer_user(&st.db, &st.cfg.jwt_secret, headers, now_secs()).await
}

fn forbidden(msg: &str) -> ApiError {
    ApiError::detail(StatusCode::FORBIDDEN, msg)
}

fn not_found(msg: &str) -> ApiError {
    ApiError::detail(StatusCode::NOT_FOUND, msg)
}

async fn is_member(st: &ApiState, participant_id: Uuid, meeting_id: Uuid) -> Result<bool, ApiError> {
    Ok(sqlx::query("SELECT 1 FROM meeting_participants WHERE id = $1 AND meeting_id = $2")
        .bind(participant_id)
        .bind(meeting_id)
        .fetch_optional(&st.db)
        .await?
        .is_some())
}

async fn reloaded(st: &ApiState, id: Uuid, status: StatusCode) -> Result<Response<Body>, ApiError> {
    let item = load_action_item(&st.db, id).await?.ok_or_else(|| not_found("Action item not found"))?;
    json(status, &item.response_json())
}

pub async fn create(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let u = user(st, &parts.headers).await?;
    let mut errs = vec![];
    let meeting_id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    let (mut task, mut assignee, mut due) = (None, None, None);
    match body_object(&body) {
        Err(e) => errs.push(e),
        Ok(obj) => {
            task = take(&mut errs, required(obj, "task", parse_str));
            assignee = take(&mut errs, opt(obj, "assignee_participant_id", parse_uuid)).flatten().flatten();
            due = take(&mut errs, opt(obj, "due_date", parse_date)).flatten().flatten();
        }
    }
    finish(errs)?;
    let (meeting_id, task) = (meeting_id.unwrap(), text(task.unwrap())?);
    let meeting = load_meeting(&st.db, meeting_id).await?.ok_or_else(|| not_found("Meeting not found"))?;
    if meeting.organizer_id != u.id {
        return Err(forbidden("Hanya organizer yang bisa menambahkan action item"));
    }
    if let Some(a) = assignee {
        if !is_member(st, a, meeting_id).await? {
            return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Participant bukan anggota rapat ini"));
        }
    }
    let id = Uuid::new_v4();
    let mut tx = st.db.begin().await?;
    // `source` ditulis eksplisit: default DB-nya `ai`, default Python `manual`.
    sqlx::query(
        "INSERT INTO action_items (id, meeting_id, task, assignee_participant_id, due_date, status, source, \
         reminder_sent_at, ai_assignee_text, ai_due_date_text) VALUES ($1, $2, $3, $4, $5, 'open', 'manual', NULL, NULL, NULL)",
    )
    .bind(id)
    .bind(meeting_id)
    .bind(&task)
    .bind(assignee)
    .bind(due)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE meetings SET notulen_edited_at = $2 WHERE id = $1").bind(meeting_id).bind(Utc::now()).execute(&mut *tx).await?;
    tx.commit().await?;
    reloaded(st, id, StatusCode::CREATED).await
}

/// Perubahan yang dikumpulkan lalu ditulis sekali di akhir (Python men-set atribut lalu commit:
/// error DB seperti NOT NULL baru muncul setelah semua cek izin lolos).
#[derive(Default)]
struct Changes {
    status: Option<Option<&'static str>>,
    assignee: Option<Option<Uuid>>,
    due: Option<Option<NaiveDate>>,
    task: Option<String>,
    clear_ai_assignee: bool,
    clear_ai_due: bool,
    edited: bool,
}

pub async fn update(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let u = user(st, &parts.headers).await?;
    let mut errs = vec![];
    let id = take(&mut errs, path_uuid(&m.params[0], "action_item_id"));
    let (mut status, mut assignee, mut due, mut task, mut dismiss) = (None, None, None, None, None);
    match body_object(&body) {
        Err(e) => errs.push(e),
        Ok(obj) => {
            status = take(&mut errs, opt(obj, "status", |v| parse_enum(v, AI_STATUS))).flatten();
            assignee = take(&mut errs, opt(obj, "assignee_participant_id", parse_uuid)).flatten();
            due = take(&mut errs, opt(obj, "due_date", parse_date)).flatten();
            task = match take(&mut errs, opt(obj, "task", parse_str)).flatten() {
                // `_strip_task`: strip; kosong → ValueError
                Some(Some(t)) => {
                    let stripped = kioku_common::pycompat::py_strip(&t.text).to_string();
                    if stripped.is_empty() {
                        errs.push(value_error("task", raw_field(obj, "task").unwrap(), "Teks tugas tidak boleh kosong"));
                        None
                    } else {
                        Some(Some(kioku_common::pyjson::PyStr { text: stripped, lone_surrogate: t.lone_surrogate }))
                    }
                }
                other => other,
            };
            dismiss = take(&mut errs, opt(obj, "dismiss_review", parse_bool)).flatten();
        }
    }
    finish(errs)?;
    let id = id.unwrap();
    let item = load_action_item(&st.db, id).await?.ok_or_else(|| not_found("Action item not found"))?;
    let meeting = load_meeting(&st.db, item.meeting_id).await?.ok_or_else(|| not_found("Meeting not found"))?;
    let is_organizer = meeting.organizer_id == u.id;
    if !meeting.notulen_visible(Some(u.id)) {
        return Err(not_found("Action item not found"));
    }
    let mut ch = Changes::default();
    if let Some(v) = status {
        let is_assignee = current_assignee_user(st, &item).await? == Some(u.id);
        if !(is_organizer || is_assignee) {
            return Err(forbidden("Not authorized to update this action item"));
        }
        ch.status = Some(v);
    }
    if let Some(v) = assignee {
        if !is_organizer {
            return Err(forbidden("Hanya organizer yang bisa assign action item"));
        }
        if let Some(p) = v {
            if !is_member(st, p, meeting.id).await? {
                return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Participant bukan anggota rapat ini"));
            }
            ch.clear_ai_assignee = true;
        }
        ch.assignee = Some(v);
        ch.edited = true;
    }
    if let Some(v) = due {
        if !is_organizer {
            return Err(forbidden("Hanya organizer yang bisa ubah due date"));
        }
        ch.clear_ai_due |= v.is_some();
        ch.due = Some(v);
        ch.edited = true;
    }
    if let Some(Some(t)) = task {
        if !is_organizer {
            return Err(forbidden(ORGANIZER_ONLY));
        }
        ch.task = Some(text(t)?);
        ch.edited = true;
    }
    if dismiss == Some(Some(true)) {
        if !is_organizer {
            return Err(forbidden(ORGANIZER_ONLY));
        }
        ch.clear_ai_assignee = true;
        ch.clear_ai_due = true;
        ch.edited = true;
    }

    let mut tx = st.db.begin().await?;
    sqlx::query(
        "UPDATE action_items SET \
           status = CASE WHEN $2 THEN $3::text::actionitemstatus ELSE status END, \
           assignee_participant_id = CASE WHEN $4 THEN $5 ELSE assignee_participant_id END, \
           due_date = CASE WHEN $6 THEN $7 ELSE due_date END, \
           task = COALESCE($8, task), \
           ai_assignee_text = CASE WHEN $9 THEN NULL ELSE ai_assignee_text END, \
           ai_due_date_text = CASE WHEN $10 THEN NULL ELSE ai_due_date_text END \
         WHERE id = $1",
    )
    .bind(id)
    .bind(ch.status.is_some())
    .bind(ch.status.flatten())
    .bind(ch.assignee.is_some())
    .bind(ch.assignee.flatten())
    .bind(ch.due.is_some())
    .bind(ch.due.flatten())
    .bind(ch.task)
    .bind(ch.clear_ai_assignee)
    .bind(ch.clear_ai_due)
    .execute(&mut *tx)
    .await?;
    // Toggle status sengaja tidak dihitung sebagai edit isi notulen.
    if ch.edited {
        sqlx::query("UPDATE meetings SET notulen_edited_at = $2 WHERE id = $1").bind(meeting.id).bind(Utc::now()).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    reloaded(st, id, StatusCode::OK).await
}

/// `action_item.assignee_participant.user_id`.
async fn current_assignee_user(st: &ApiState, item: &ActionItemRow) -> Result<Option<Uuid>, ApiError> {
    let Some(pid) = item.assignee_participant_id else { return Ok(None) };
    Ok(sqlx::query("SELECT user_id FROM meeting_participants WHERE id = $1")
        .bind(pid)
        .fetch_optional(&st.db)
        .await?
        .map(|r| r.try_get::<Option<Uuid>, _>("user_id"))
        .transpose()?
        .flatten())
}

pub async fn delete(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let id = path_uuid(&m.params[0], "action_item_id").map_err(|e| ApiError::Validation(vec![e]))?;
    let item = load_action_item(&st.db, id).await?.ok_or_else(|| not_found("Action item not found"))?;
    let meeting = load_meeting(&st.db, item.meeting_id).await?.ok_or_else(|| not_found("Action item not found"))?;
    if !meeting.notulen_visible(Some(u.id)) {
        return Err(not_found("Action item not found"));
    }
    if meeting.organizer_id != u.id {
        return Err(forbidden(ORGANIZER_ONLY));
    }
    let mut tx = st.db.begin().await?;
    sqlx::query("DELETE FROM action_items WHERE id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query("UPDATE meetings SET notulen_edited_at = $2 WHERE id = $1").bind(meeting.id).bind(Utc::now()).execute(&mut *tx).await?;
    tx.commit().await?;
    // `return Response(status_code=204)` eksplisit: tanpa content-type.
    Ok(bare_no_content())
}

pub async fn mine(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let status = query_opt(query_last(req.uri().query(), "status").as_deref(), "status", |v| parse_enum(v, AI_STATUS))
        .map_err(|e| ApiError::Validation(vec![e]))?;
    let rows = sqlx::query(
        "SELECT ai.id, ai.task, ai.due_date, ai.status::text AS status, m.id AS m_id, m.title, m.scheduled_at \
         FROM action_items ai JOIN meeting_participants p ON p.id = ai.assignee_participant_id \
         JOIN meetings m ON m.id = ai.meeting_id \
         WHERE p.user_id = $1 AND m.notulen_status = 'published' AND ($2::text IS NULL OR ai.status = $2::text::actionitemstatus) \
         ORDER BY ai.ctid",
    )
    .bind(u.id)
    .bind(status)
    .fetch_all(&st.db)
    .await?;
    let items = rows
        .iter()
        .map(|r| {
            Ok(dict(vec![
                ("id", uuid_s(r.try_get("id")?)),
                ("task", s(r.try_get::<String, _>("task")?)),
                ("due_date", opt_date(r.try_get("due_date")?)),
                ("status", s(r.try_get::<String, _>("status")?)),
                (
                    "meeting",
                    dict(vec![
                        ("id", uuid_s(r.try_get("m_id")?)),
                        ("title", s(r.try_get::<String, _>("title")?)),
                        ("scheduled_at", ts(Some(r.try_get("scheduled_at")?))),
                    ]),
                ),
            ]))
        })
        .collect::<Result<Vec<PyValue>, ApiError>>()?;
    json(StatusCode::OK, &dict(vec![("items", PyValue::List(items))]))
}
