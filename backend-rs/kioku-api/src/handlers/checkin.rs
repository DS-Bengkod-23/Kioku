//! Kelompok `checkin`: portal magic-link tanpa login (`routers/checkin.py` tanpa PDF dan tanpa
//! absensi organizer), logika `services/checkin.py`. Token undangan tidak pernah kedaluwarsa;
//! check-in baru dijaga `attendance_locked` dan akhir rapat (`scheduled_at + duration_minutes`) —
//! tidak ada batas awal. Rate limit per (endpoint, IP) `CHECKIN_RATE_LIMIT_PER_MINUTE`, dicek
//! setelah validasi (sama dengan slowapi di FastAPI).

use std::net::IpAddr;
use std::time::Instant;

use axum::body::Body;
use chrono::{DateTime, Utc};
use http::{Request, Response, StatusCode};
use kioku_common::pyjson::PyValue;
use sqlx::Row;
use uuid::Uuid;

use super::common::{dict, finish, json, json_body, opt_date, opt_s, s, ts, uuid_s};
use super::meeting_view::{self as view, load_meeting, MeetingRow, ParticipantRow};
use crate::fastapi::validate::{body_object, parse_enum, path_uuid, req as required, take};
use crate::fastapi::ApiError;
use crate::routes::Matched;
use crate::state::ApiState;

const AI_STATUS: &[&str] = &["open", "done"];
const ITEM_NOT_YOURS: &str = "Action item tidak ditemukan atau bukan milik Anda";

fn rate_limit(st: &ApiState, endpoint: &'static str, ip: IpAddr) -> Result<(), ApiError> {
    if st.checkin_limiter.hit(endpoint, ip, Instant::now()) {
        Ok(())
    } else {
        Err(ApiError::RateLimited(st.checkin_limiter.limit_text()))
    }
}

fn not_found(msg: &str) -> ApiError {
    ApiError::detail(StatusCode::NOT_FOUND, msg)
}

struct Resolved {
    invitation_id: Uuid,
    used_at: Option<DateTime<Utc>>,
    participant: ParticipantRow,
    meeting: MeetingRow,
}

/// `_resolve_token`: undangan → peserta → meeting, masing-masing 404 dengan pesannya sendiri.
async fn resolve(st: &ApiState, token: &str) -> Result<Resolved, ApiError> {
    let inv = sqlx::query("SELECT id, participant_id, used_at FROM invitations WHERE token = $1 LIMIT 1")
        .bind(token)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| not_found("Token tidak valid atau tidak ditemukan"))?;
    let participant_id: Uuid = inv.try_get("participant_id")?;
    let meeting_id: Option<Uuid> = sqlx::query("SELECT meeting_id FROM meeting_participants WHERE id = $1")
        .bind(participant_id)
        .fetch_optional(&st.db)
        .await?
        .map(|r| r.try_get("meeting_id"))
        .transpose()?;
    let meeting_id = meeting_id.ok_or_else(|| not_found("Participant tidak ditemukan"))?;
    let meeting = load_meeting(&st.db, meeting_id).await?.ok_or_else(|| not_found("Meeting tidak ditemukan"))?;
    let participant = view::load_participants(&st.db, meeting_id)
        .await?
        .into_iter()
        .find(|p| p.id == participant_id)
        .ok_or_else(|| not_found("Participant tidak ditemukan"))?;
    Ok(Resolved { invitation_id: inv.try_get("id")?, used_at: inv.try_get("used_at")?, participant, meeting })
}

fn item_json(id: Uuid, task: String, due: Option<chrono::NaiveDate>, status: String) -> PyValue {
    dict(vec![("id", s(id.to_string())), ("task", s(task)), ("due_date", opt_date(due)), ("status", s(status))])
}

pub async fn page(st: &ApiState, m: Matched, ip: IpAddr) -> Result<Response<Body>, ApiError> {
    rate_limit(st, "get_checkin_page", ip)?;
    let r = resolve(st, &m.params[0]).await?;
    let (p, mt) = (&r.participant, &r.meeting);
    let already = r.used_at.is_some() || p.attendance_status.as_deref() == Some("hadir");
    let processing = sqlx::query("SELECT processing_status::text AS ps FROM recordings WHERE meeting_id = $1")
        .bind(mt.id)
        .fetch_optional(&st.db)
        .await?
        .map(|row| row.try_get::<String, _>("ps"))
        .transpose()?;
    let visible = mt.notulen_visible(p.user_id);
    let items = view::load_action_items(&st.db, mt.id).await?;
    let latest = view::latest_published(&st.db, mt.id).await?;
    let (summary, mine) = if visible {
        let summary = sqlx::query("SELECT tldr, decisions::text AS d, topics::text AS t FROM summaries WHERE meeting_id = $1 LIMIT 1")
            .bind(mt.id)
            .fetch_optional(&st.db)
            .await?;
        let summary = match summary {
            Some(row) => {
                // `summary_obj.decisions or []`
                let list = |v: PyValue| if matches!(&v, PyValue::Null) || !kioku_common::pyjson::truthy(&v) { PyValue::List(vec![]) } else { v };
                dict(vec![
                    ("tldr", s(row.try_get::<String, _>("tldr")?)),
                    ("decisions", list(super::common::jsonb(row.try_get("d")?)?)),
                    ("topics", list(super::common::jsonb(row.try_get("t")?)?)),
                ])
            }
            None => PyValue::Null,
        };
        let mine = items
            .iter()
            .filter(|i| i.assignee_participant_id == Some(p.id))
            .map(|i| item_json(i.id, i.task.clone(), i.due_date, i.status.clone()))
            .collect();
        (summary, mine)
    } else {
        (PyValue::Null, vec![])
    };
    let expired = Utc::now() > mt.end();
    json(
        StatusCode::OK,
        &dict(vec![
            ("meeting_id", uuid_s(mt.id)),
            ("meeting_title", s(mt.title.clone())),
            ("scheduled_at", ts(Some(mt.scheduled_at))),
            ("location", opt_s(mt.location.clone())),
            ("participant_name", s(p.display_name())),
            ("already_checked_in", PyValue::Bool(already)),
            ("attendance_locked", PyValue::Bool(mt.attendance_locked || expired)),
            ("processing_status", opt_s(processing)),
            ("summary", summary),
            ("action_items", PyValue::List(mine)),
            ("notulen", view::notulen_meta(mt, latest, &items, !visible)),
        ]),
    )
}

pub async fn confirm(st: &ApiState, m: Matched, ip: IpAddr) -> Result<Response<Body>, ApiError> {
    rate_limit(st, "confirm_checkin", ip)?;
    let r = resolve(st, &m.params[0]).await?;
    let ok = || {
        json(
            StatusCode::OK,
            &dict(vec![
                ("message", s("Kehadiran berhasil dikonfirmasi")),
                ("participant_name", s(r.participant.display_name())),
                ("meeting_title", s(r.meeting.title.clone())),
            ]),
        )
    };
    // Idempoten dulu: check-in yang sudah sukses tetap sukses walau rapat kemudian terkunci.
    if r.used_at.is_some() {
        return ok();
    }
    if r.meeting.attendance_locked {
        return Err(ApiError::detail(StatusCode::FORBIDDEN, "Absensi sudah ditutup untuk rapat ini"));
    }
    if Utc::now() > r.meeting.end() {
        return Err(ApiError::detail(StatusCode::FORBIDDEN, "Waktu absensi sudah berakhir"));
    }
    let now = Utc::now();
    let mut tx = st.db.begin().await?;
    sqlx::query("UPDATE invitations SET used_at = $2 WHERE id = $1").bind(r.invitation_id).bind(now).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO attendances (id, participant_id, status, checked_in_at, method) VALUES ($1, $2, 'hadir', $3, 'link') \
         ON CONFLICT (participant_id) DO UPDATE SET status = 'hadir', method = 'link', checked_in_at = EXCLUDED.checked_in_at",
    )
    .bind(Uuid::new_v4())
    .bind(r.participant.id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    ok()
}

pub async fn action_item(st: &ApiState, m: Matched, req: Request<Body>, ip: IpAddr) -> Result<Response<Body>, ApiError> {
    let (_parts, body) = json_body(req).await?;
    let mut errs = vec![];
    let item_id = take(&mut errs, path_uuid(&m.params[1], "action_item_id"));
    let status = match body_object(&body) {
        Err(e) => {
            errs.push(e);
            None
        }
        Ok(obj) => take(&mut errs, required(obj, "status", |v| parse_enum(v, AI_STATUS))),
    };
    finish(errs)?;
    rate_limit(st, "update_checkin_action_item", ip)?;
    let (item_id, status) = (item_id.unwrap(), status.unwrap());
    let r = resolve(st, &m.params[0]).await?;
    // Pesan sama dengan "bukan milik Anda" supaya keberadaan item draft tidak bocor.
    if !r.meeting.notulen_visible(r.participant.user_id) {
        return Err(not_found(ITEM_NOT_YOURS));
    }
    let row = sqlx::query(
        "UPDATE action_items SET status = $4::actionitemstatus WHERE id = $1 AND meeting_id = $2 AND assignee_participant_id = $3 \
         RETURNING id, task, due_date",
    )
    .bind(item_id)
    .bind(r.meeting.id)
    .bind(r.participant.id)
    .bind(status)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| not_found(ITEM_NOT_YOURS))?;
    json(StatusCode::OK, &item_json(row.try_get("id")?, row.try_get("task")?, row.try_get("due_date")?, status.to_string()))
}

/// `GET /check-in/{token}/notulen.pdf`: PDF dengan action item milik peserta ini saja.
/// `StreamingResponse` Python: tanpa `content-length`, nama file tetap `notulen.pdf`.
pub async fn notulen_pdf(st: &ApiState, m: Matched, ip: IpAddr) -> Result<Response<Body>, ApiError> {
    rate_limit(st, "download_checkin_notulen_pdf", ip)?;
    let r = resolve(st, &m.params[0]).await?;
    let has_summary = sqlx::query("SELECT 1 FROM summaries WHERE meeting_id = $1").bind(r.meeting.id).fetch_optional(&st.db).await?.is_some();
    if !has_summary || !r.meeting.notulen_visible(r.participant.user_id) {
        return Err(not_found("Notulen belum tersedia"));
    }
    let (input, _) = super::notulen_send::build_input(&st.db, &st.cfg.org_name, r.meeting.id, Some(r.participant.id))
        .await?
        .ok_or_else(|| not_found("Notulen belum tersedia"))?;
    let pdf = super::notulen_send::render_pdf(super::notulen::pdf_assets(st)?, input).await?;
    let chunk: Result<bytes::Bytes, std::io::Error> = Ok(bytes::Bytes::from(pdf));
    let mut resp = Response::new(Body::from_stream(futures_util::stream::iter([chunk])));
    let h = resp.headers_mut();
    h.insert(http::header::CONTENT_DISPOSITION, http::HeaderValue::from_static("attachment; filename=notulen.pdf"));
    h.insert(http::header::CONTENT_TYPE, http::HeaderValue::from_static("application/pdf"));
    Ok(resp)
}
