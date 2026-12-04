//! Kelompok `meetings`: `routers/meetings.py` (tanpa PDF) + `routers/checkin.py` bagian absensi,
//! logika `services/meeting.py` dan `services/checkin.py` (`lock_attendance`,
//! `update_attendance_manual`). Urutan cek, pesan, dan efek DB sama persis dengan Python.

use axum::body::Body;
use base64::Engine;
use chrono::{Duration, NaiveDate, NaiveDateTime, Utc};
use http::{Request, Response, StatusCode};
use kioku_common::pyjson::{PyStr, PyValue};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::common::{dict, finish, int, json, json_body, no_content, object, s, text, uuid_s};
use super::meeting_view::{self as view, load_meeting, MeetingRow, MEETING_COLUMNS};
use crate::fastapi::auth::{bearer_user, now_secs, CurrentUser};
use crate::fastapi::validate::{
    body_object, check_ge, opt, parse_date, parse_datetime, parse_enum, parse_int, parse_literal, parse_str,
    parse_str_list, path_uuid, query_int, query_last, query_opt, req as required, take, with_default, PyDateTime,
};
use crate::fastapi::{ApiError, ErrorItem, LocPart};
use crate::routes::Matched;
use crate::state::ApiState;

const ATTENDANCE: &[&str] = &["pending", "hadir", "tidak_hadir"];
const RSVP: &[&str] = &["akan_hadir", "tidak_hadir"];
/// Kolom `Optional[str]` di `MeetingCreate`/`MeetingUpdate`, urutan skema.
const TEXT_FIELDS: &[&str] = &["location", "location_building", "location_room", "location_city", "description", "agenda_text"];

fn not_found(msg: &str) -> ApiError {
    ApiError::detail(StatusCode::NOT_FOUND, msg)
}

fn forbidden(msg: &str) -> ApiError {
    ApiError::detail(StatusCode::FORBIDDEN, msg)
}

async fn user(st: &ApiState, headers: &http::HeaderMap) -> Result<CurrentUser, ApiError> {
    bearer_user(&st.db, &st.cfg.jwt_secret, headers, now_secs()).await
}

fn opt_text(v: Option<PyStr>) -> Result<Option<String>, ApiError> {
    v.map(text).transpose()
}

/// `secrets.token_urlsafe(32)`.
pub fn token_urlsafe() -> Result<String, ApiError> {
    let mut buf = [0u8; 32];
    getrandom::getrandom(&mut buf).map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf))
}

/// `MeetingDetail` untuk viewer (`_detail_for`).
async fn detail(st: &ApiState, m: MeetingRow, viewer: Uuid, status: StatusCode) -> Result<Response<Body>, ApiError> {
    let full = view::load_full(&st.db, m).await?;
    json(status, &view::detail_json(&full, viewer)?)
}

// ---- undangan --------------------------------------------------------------------------------

/// Peserta baru yang perlu undangan (sudah tersimpan di transaksi).
struct NewGuest {
    participant_id: Uuid,
    email: String,
    /// `p.user.name if p.user else p.email`
    name: String,
}

/// `create_invitations` + `send_invitation_email` per peserta (gagal kirim ditelan → log `failed`).
/// `scheduled_local` = nilai `meeting.scheduled_at` yang dipegang Python saat itu (lihat `Mailer`).
async fn invite(
    st: &ApiState,
    tx: &mut Transaction<'_, Postgres>,
    meeting_id: Uuid,
    guests: &[NewGuest],
    title: &str,
    scheduled_local: NaiveDateTime,
    location: &str,
) -> Result<(), ApiError> {
    if guests.is_empty() {
        return Ok(());
    }
    let mailer = st.mailer.as_ref().ok_or_else(|| ApiError::internal("SMTP belum dikonfigurasi"))?;
    let expires_at = Utc::now() + Duration::hours(st.cfg.checkin_token_expire_hours);
    let mut tokens = Vec::with_capacity(guests.len());
    for g in guests {
        let token = token_urlsafe()?;
        sqlx::query("INSERT INTO invitations (id, participant_id, token, expires_at, used_at) VALUES ($1, $2, $3, $4, NULL)")
            .bind(Uuid::new_v4())
            .bind(g.participant_id)
            .bind(&token)
            .bind(expires_at)
            .execute(&mut **tx)
            .await?;
        tokens.push(token);
    }
    for (g, token) in guests.iter().zip(&tokens) {
        let status = match mailer.send_invitation(&g.email, &g.name, title, scheduled_local, location, token).await {
            Ok(()) => "sent",
            Err(e) => {
                tracing::error!("Failed to send invitation email to {}: {e:#}", g.email);
                "failed"
            }
        };
        sqlx::query(
            "INSERT INTO email_logs (id, recipient, type, meeting_id, sent_at, status) \
             VALUES ($1, $2, 'invitation', $3, $4, $5::emailstatus)",
        )
        .bind(Uuid::new_v4())
        .bind(&g.email)
        .bind(meeting_id)
        .bind(Utc::now())
        .bind(status)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Tambah peserta `peserta` (akun dicari dengan email persis; hanya akun yang emailnya sudah
/// terverifikasi, dan yang belum punya baris di rapat ini, yang ditautkan — `_guest_user_id`).
async fn add_guest(tx: &mut Transaction<'_, Postgres>, meeting_id: Uuid, email: &str) -> Result<NewGuest, ApiError> {
    let u = sqlx::query(
        "SELECT u.id, u.name FROM users u WHERE u.email = $1 AND u.email_verified_at IS NOT NULL          AND NOT EXISTS (SELECT 1 FROM meeting_participants x WHERE x.meeting_id = $2 AND x.user_id = u.id) LIMIT 1",
    )
    .bind(email)
    .bind(meeting_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (user_id, name) = match &u {
        Some(r) => (Some(r.try_get::<Uuid, _>("id")?), r.try_get::<String, _>("name")?),
        None => (None, email.to_string()),
    };
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO meeting_participants (id, meeting_id, user_id, email, role, rsvp_status, rsvp_reason) \
         VALUES ($1, $2, $3, $4, 'peserta', 'pending', NULL)",
    )
    .bind(id)
    .bind(meeting_id)
    .bind(user_id)
    .bind(email)
    .execute(&mut **tx)
    .await?;
    Ok(NewGuest { participant_id: id, email: email.to_string(), name })
}

// ---- create ----------------------------------------------------------------------------------

pub async fn create(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let u = user(st, &parts.headers).await?;
    let obj = object(&body)?;
    let mut errs = vec![];
    let title = take(&mut errs, required(obj, "title", parse_str));
    let at = take(&mut errs, required(obj, "scheduled_at", parse_datetime));
    let texts: Vec<_> = TEXT_FIELDS.iter().map(|f| take(&mut errs, opt(obj, f, parse_str))).collect();
    let emails = take(&mut errs, required(obj, "participant_emails", parse_str_list));
    let duration = take(&mut errs, with_default(obj, "duration_minutes", 60, |v| parse_int(v).and_then(|n| check_ge(n, 1))));
    finish(errs)?;
    let (title, at, emails, duration) = (text(title.unwrap())?, at.unwrap(), emails.unwrap(), duration.unwrap());
    let texts: Vec<Option<String>> = texts.into_iter().map(|t| opt_text(t.unwrap().flatten())).collect::<Result<_, _>>()?;
    let duration = i32::try_from(duration).map_err(|_| ApiError::internal("duration_minutes di luar jangkauan integer"))?;

    let mut tx = st.db.begin().await?;
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO meetings (id, organizer_id, title, scheduled_at, location, location_building, location_room, \
         location_city, description, agenda_text, status, created_at, attendance_locked, duration_minutes) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'scheduled', $11, false, $12)",
    )
    .bind(id)
    .bind(u.id)
    .bind(&title)
    .bind(at.utc())
    .bind(&texts[0])
    .bind(&texts[1])
    .bind(&texts[2])
    .bind(&texts[3])
    .bind(&texts[4])
    .bind(&texts[5])
    .bind(Utc::now())
    .bind(duration)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO meeting_participants (id, meeting_id, user_id, email, role, rsvp_status, rsvp_reason) \
         VALUES ($1, $2, $3, $4, 'organizer', 'pending', NULL)",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(u.id)
    .bind(&u.email)
    .execute(&mut *tx)
    .await?;
    let mut seen = std::collections::HashSet::new();
    let mut guests = vec![];
    for e in emails {
        let e = text(e)?;
        if !seen.insert(e.clone()) || e == u.email {
            continue;
        }
        guests.push(add_guest(&mut tx, id, &e).await?);
    }
    tx.commit().await?;

    // Python: undangan dibuat & dikirim setelah commit pertama, lalu commit kedua.
    let m = load_meeting(&st.db, id).await?.ok_or_else(|| ApiError::internal("meeting hilang setelah dibuat"))?;
    let mut tx = st.db.begin().await?;
    invite(st, &mut tx, id, &guests, &m.title, m.scheduled_at.naive_utc(), m.location.as_deref().unwrap_or("")).await?;
    tx.commit().await?;
    super::calendar_hooks::after_upsert(st, id);
    detail(st, m, u.id, StatusCode::CREATED).await
}

// ---- list & search ---------------------------------------------------------------------------

/// Filter tanggal: `scheduled_at >= date_from`, `scheduled_at < date_to + 1 hari`.
fn date_bounds(from: Option<NaiveDate>, to: Option<NaiveDate>) -> Result<(Option<NaiveDate>, Option<NaiveDate>), ApiError> {
    let to = match to {
        Some(d) => Some(d.succ_opt().ok_or_else(|| ApiError::internal("date value out of range"))?),
        None => None,
    };
    Ok((from, to))
}

async fn page_response(
    st: &ApiState,
    where_sql: &str,
    // $1 = user, $2 = teks (status / pola ILIKE), $3/$4 = batas tanggal
    binds: (Uuid, Option<String>, Option<NaiveDate>, Option<NaiveDate>),
    page: i64,
    limit: i64,
) -> Result<Response<Body>, ApiError> {
    let (uid, txt, from, to) = binds;
    let total_sql = format!("SELECT count(*) AS n FROM (SELECT DISTINCT m.id FROM {where_sql}) x");
    let total: i64 =
        sqlx::query(&total_sql).bind(uid).bind(&txt).bind(from).bind(to).fetch_one(&st.db).await?.try_get("n")?;
    let offset = (page - 1).saturating_mul(limit);
    let list_sql =
        format!("SELECT DISTINCT {MEETING_COLUMNS} FROM {where_sql} ORDER BY m.scheduled_at DESC OFFSET {offset} LIMIT {limit}");
    let rows = sqlx::query(&list_sql).bind(uid).bind(&txt).bind(from).bind(to).fetch_all(&st.db).await?;
    let meetings = rows.iter().map(MeetingRow::from_row).collect::<Result<Vec<_>, _>>()?;
    let items = view::list_items(&st.db, &meetings).await?;
    json(
        StatusCode::OK,
        &dict(vec![("items", PyValue::List(items)), ("total", int(total)), ("page", int(page)), ("limit", int(limit))]),
    )
}

pub async fn list(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let q = req.uri().query();
    let mut errs = vec![];
    let page = take(&mut errs, query_int(query_last(q, "page").as_deref(), "page", 1, 1, None));
    let limit = take(&mut errs, query_int(query_last(q, "limit").as_deref(), "limit", 10, 1, Some(100)));
    let status = query_last(q, "status");
    let from = take(&mut errs, query_opt(query_last(q, "date_from").as_deref(), "date_from", parse_date));
    let to = take(&mut errs, query_opt(query_last(q, "date_to").as_deref(), "date_to", parse_date));
    finish(errs)?;
    let (from, to) = date_bounds(from.unwrap(), to.unwrap())?;
    // Python: `if status:` — string kosong berarti tanpa filter; nilai asing → error enum Postgres (500).
    let status = status.filter(|s| !s.is_empty());
    let where_sql = "meetings m JOIN meeting_participants p ON p.meeting_id = m.id WHERE p.user_id = $1          AND ($2::text IS NULL OR m.status = $2::text::meetingstatus)          AND ($3::date IS NULL OR m.scheduled_at >= $3::date) AND ($4::date IS NULL OR m.scheduled_at < $4::date)";
    page_response(st, where_sql, (u.id, status, from, to), page.unwrap(), limit.unwrap()).await
}

pub async fn search(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let q = req.uri().query();
    let mut errs = vec![];
    let term = match query_last(q, "q") {
        Some(t) => Some(t),
        None => {
            errs.push(ErrorItem {
                kind: "missing",
                loc: vec![LocPart::Key("query"), LocPart::Key("q")],
                msg: "Field required".into(),
                input: PyValue::Null,
                ctx: None,
            });
            None
        }
    };
    let page = take(&mut errs, query_int(query_last(q, "page").as_deref(), "page", 1, 1, None));
    let limit = take(&mut errs, query_int(query_last(q, "limit").as_deref(), "limit", 10, 1, Some(100)));
    let from = take(&mut errs, query_opt(query_last(q, "date_from").as_deref(), "date_from", parse_date));
    let to = take(&mut errs, query_opt(query_last(q, "date_to").as_deref(), "date_to", parse_date));
    finish(errs)?;
    let (from, to) = date_bounds(from.unwrap(), to.unwrap())?;
    // ILIKE tanpa escape, sama dengan Python (`%`/`_` dari pengguna tetap wildcard).
    let pattern = format!("%{}%", term.unwrap());
    let where_sql = "meetings m JOIN meeting_participants p ON p.meeting_id = m.id \
         LEFT JOIN summaries su ON su.meeting_id = m.id LEFT JOIN action_items ai ON ai.meeting_id = m.id \
         WHERE p.user_id = $1 AND (m.title ILIKE $2 \
           OR ((m.notulen_status = 'published' OR m.organizer_id = $1) AND su.tldr ILIKE $2) \
           OR ((m.notulen_status = 'published' OR m.organizer_id = $1) AND ai.task ILIKE $2)) \
         AND ($3::date IS NULL OR m.scheduled_at >= $3::date) AND ($4::date IS NULL OR m.scheduled_at < $4::date)";
    page_response(st, where_sql, (u.id, Some(pattern), from, to), page.unwrap(), limit.unwrap()).await
}

// ---- detail / update / delete ----------------------------------------------------------------

fn uuid_param(m: &Matched, i: usize, name: &'static str, errs: &mut Vec<ErrorItem>) -> Option<Uuid> {
    take(errs, path_uuid(&m.params[i], name))
}

/// `get_meeting`: 404 kalau tidak ada, 403 kalau viewer bukan peserta.
async fn participant_meeting(st: &ApiState, id: Uuid, viewer: Uuid) -> Result<MeetingRow, ApiError> {
    let m = load_meeting(&st.db, id).await?.ok_or_else(|| not_found("Meeting not found"))?;
    let member = sqlx::query("SELECT 1 FROM meeting_participants WHERE meeting_id = $1 AND user_id = $2 LIMIT 1")
        .bind(id)
        .bind(viewer)
        .fetch_optional(&st.db)
        .await?;
    if member.is_none() {
        return Err(forbidden("Not authorized to access this meeting"));
    }
    Ok(m)
}

pub async fn get(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let mut errs = vec![];
    let id = uuid_param(&m, 0, "meeting_id", &mut errs);
    finish(errs)?;
    let meeting = participant_meeting(st, id.unwrap(), u.id).await?;
    if meeting.deleted_at.is_some() {
        return json(StatusCode::OK, &view::deleted_notice(meeting.id));
    }
    detail(st, meeting, u.id, StatusCode::OK).await
}

/// `UPDATE` satu kolom teks (nama kolom dari daftar tetap, bukan dari request).
fn update_sql(col: &str) -> &'static str {
    match col {
        "title" => "UPDATE meetings SET title = $2 WHERE id = $1",
        "location" => "UPDATE meetings SET location = $2 WHERE id = $1",
        "location_building" => "UPDATE meetings SET location_building = $2 WHERE id = $1",
        "location_room" => "UPDATE meetings SET location_room = $2 WHERE id = $1",
        "location_city" => "UPDATE meetings SET location_city = $2 WHERE id = $1",
        "description" => "UPDATE meetings SET description = $2 WHERE id = $1",
        _ => "UPDATE meetings SET agenda_text = $2 WHERE id = $1",
    }
}

/// Nilai field `MeetingUpdate` yang dikirim (`exclude_unset`), urutan skema.
enum Set {
    Text(&'static str, Option<String>),
    At(Option<PyDateTime>),
    Duration(Option<i64>),
}

pub async fn update(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let u = user(st, &parts.headers).await?;
    let mut errs = vec![];
    let id = uuid_param(&m, 0, "meeting_id", &mut errs);
    let mut sets = vec![];
    let mut emails = None;
    match body_object(&body) {
        Err(e) => errs.push(e),
        Ok(obj) => {
            if let Some(Some(v)) = take(&mut errs, opt(obj, "title", parse_str)) {
                sets.push(Set::Text("title", opt_text(v)?));
            }
            if let Some(Some(v)) = take(&mut errs, opt(obj, "scheduled_at", parse_datetime)) {
                sets.push(Set::At(v));
            }
            for f in TEXT_FIELDS {
                if let Some(Some(v)) = take(&mut errs, opt(obj, f, parse_str)) {
                    sets.push(Set::Text(f, opt_text(v)?));
                }
            }
            if let Some(Some(v)) = take(&mut errs, opt(obj, "duration_minutes", |v| parse_int(v).and_then(|n| check_ge(n, 1)))) {
                sets.push(Set::Duration(v));
            }
            emails = take(&mut errs, opt(obj, "participant_emails", parse_str_list)).flatten().flatten();
        }
    }
    finish(errs)?;
    let id = id.unwrap();
    let meeting = load_meeting(&st.db, id).await?.ok_or_else(|| not_found("Meeting not found"))?;
    if meeting.organizer_id != u.id {
        return Err(forbidden("Only organizer can update meeting"));
    }

    let mut tx = st.db.begin().await?;
    // Nilai yang "dipegang" objek Python setelah setattr (dipakai email undangan).
    let (mut title, mut location, mut at_local) = (meeting.title.clone(), meeting.location.clone(), meeting.scheduled_at.naive_utc());
    for set in &sets {
        let q = match set {
            Set::Text(col, v) => {
                if *col == "title" {
                    title = v.clone().unwrap_or_default();
                }
                if *col == "location" {
                    location = v.clone();
                }
                sqlx::query(update_sql(col)).bind(id).bind(v.clone())
            }
            Set::At(v) => {
                if let Some(dt) = v {
                    at_local = dt.local;
                }
                sqlx::query("UPDATE meetings SET scheduled_at = $2 WHERE id = $1").bind(id).bind(v.map(|d| d.utc()))
            }
            Set::Duration(v) => {
                let v = v.map(i32::try_from).transpose().map_err(|_| ApiError::internal("duration_minutes di luar jangkauan integer"))?;
                sqlx::query("UPDATE meetings SET duration_minutes = $2 WHERE id = $1").bind(id).bind(v)
            }
        };
        q.execute(&mut *tx).await?;
    }

    let mut removed_events = vec![];
    if let Some(list) = emails {
        let list: Vec<String> = list.into_iter().map(text).collect::<Result<_, _>>()?;
        let organizer_email = u.email.clone();
        let existing = sqlx::query("SELECT id, email FROM meeting_participants WHERE meeting_id = $1 AND role = 'peserta' ORDER BY ctid")
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
        // dict {email: participant}: email dobel → baris terakhir.
        let mut by_email: Vec<(String, Uuid)> = vec![];
        for r in &existing {
            let (pid, email): (Uuid, String) = (r.try_get("id")?, r.try_get("email")?);
            match by_email.iter_mut().find(|(e, _)| *e == email) {
                Some(slot) => slot.1 = pid,
                None => by_email.push((email, pid)),
            }
        }
        let wanted: Vec<&String> = {
            let mut seen = std::collections::HashSet::new();
            list.iter().filter(|e| **e != organizer_email && seen.insert(e.as_str())).collect()
        };
        let removed: Vec<Uuid> = by_email.iter().filter(|(e, _)| !wanted.contains(&e)).map(|(_, p)| *p).collect();
        if !removed.is_empty() {
            removed_events = super::calendar_hooks::snapshot_events(&mut tx, &removed, st).await?;
            sqlx::query("DELETE FROM meeting_participants WHERE id = ANY($1)").bind(&removed).execute(&mut *tx).await?;
        }
        let mut guests = vec![];
        for e in wanted {
            if by_email.iter().all(|(x, _)| x != e) {
                guests.push(add_guest(&mut tx, id, e).await?);
            }
        }
        invite(st, &mut tx, id, &guests, &title, at_local, location.as_deref().unwrap_or("")).await?;
    }
    tx.commit().await?;
    super::calendar_hooks::after_delete(st, id, removed_events);
    super::calendar_hooks::after_upsert(st, id);
    let fresh = load_meeting(&st.db, id).await?.ok_or_else(|| not_found("Meeting not found"))?;
    detail(st, fresh, u.id, StatusCode::OK).await
}

pub async fn delete(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let mut errs = vec![];
    let id = uuid_param(&m, 0, "meeting_id", &mut errs);
    finish(errs)?;
    let id = id.unwrap();
    let meeting = load_meeting(&st.db, id).await?.ok_or_else(|| not_found("Meeting not found"))?;
    if meeting.organizer_id != u.id {
        return Err(forbidden("Only organizer can delete meeting"));
    }
    let mut tx = st.db.begin().await?;
    let all: Vec<Uuid> = sqlx::query("SELECT id FROM meeting_participants WHERE meeting_id = $1")
        .bind(id)
        .fetch_all(&mut *tx)
        .await?
        .iter()
        .map(|r| r.try_get("id"))
        .collect::<Result<_, _>>()?;
    let events = super::calendar_hooks::snapshot_events(&mut tx, &all, st).await?;
    sqlx::query("DELETE FROM meetings WHERE id = $1").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    super::calendar_hooks::after_delete(st, id, events);
    Ok(no_content())
}

// ---- complete / rsvp / absensi ---------------------------------------------------------------

/// Peserta (bukan organizer) yang absensinya `pending` atau belum ada → `tidak_hadir`.
async fn close_attendance(tx: &mut Transaction<'_, Postgres>, meeting_id: Uuid) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE attendances a SET status = 'tidak_hadir' FROM meeting_participants p \
         WHERE a.participant_id = p.id AND p.meeting_id = $1 AND p.role = 'peserta' AND a.status = 'pending'",
    )
    .bind(meeting_id)
    .execute(&mut **tx)
    .await?;
    let missing = sqlx::query(
        "SELECT p.id FROM meeting_participants p LEFT JOIN attendances a ON a.participant_id = p.id \
         WHERE p.meeting_id = $1 AND p.role = 'peserta' AND a.id IS NULL ORDER BY p.ctid",
    )
    .bind(meeting_id)
    .fetch_all(&mut **tx)
    .await?;
    for r in missing {
        sqlx::query(
            "INSERT INTO attendances (id, participant_id, status, checked_in_at, method) VALUES ($1, $2, 'tidak_hadir', NULL, 'manual')",
        )
        .bind(Uuid::new_v4())
        .bind(r.try_get::<Uuid, _>("id")?)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub async fn complete(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let mut errs = vec![];
    let id = uuid_param(&m, 0, "meeting_id", &mut errs);
    finish(errs)?;
    let id = id.unwrap();
    let meeting = load_meeting(&st.db, id).await?.ok_or_else(|| not_found("Meeting tidak ditemukan"))?;
    if meeting.organizer_id != u.id {
        return Err(forbidden("Hanya organizer yang bisa menyelesaikan rapat"));
    }
    if meeting.status == "completed" {
        return Err(ApiError::detail(StatusCode::BAD_REQUEST, "Rapat sudah selesai"));
    }
    let mut tx = st.db.begin().await?;
    sqlx::query("UPDATE meetings SET status = 'completed', attendance_locked = true WHERE id = $1").bind(id).execute(&mut *tx).await?;
    close_attendance(&mut tx, id).await?;
    tx.commit().await?;
    let fresh = load_meeting(&st.db, id).await?.ok_or_else(|| not_found("Meeting tidak ditemukan"))?;
    detail(st, fresh, u.id, StatusCode::OK).await
}

pub async fn rsvp(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let u = user(st, &parts.headers).await?;
    let mut errs = vec![];
    let id = uuid_param(&m, 0, "meeting_id", &mut errs);
    let (mut response, mut reason) = (None, None);
    match body_object(&body) {
        Err(e) => errs.push(e),
        Ok(obj) => {
            response = take(&mut errs, required(obj, "response", |v| parse_literal(v, RSVP)));
            reason = take(&mut errs, opt(obj, "reason", parse_str));
        }
    }
    finish(errs)?;
    let (id, response) = (id.unwrap(), response.unwrap());
    let reason = opt_text(reason.flatten().flatten())?;
    let p = sqlx::query("SELECT id FROM meeting_participants WHERE meeting_id = $1 AND user_id = $2 ORDER BY ctid LIMIT 1")
        .bind(id)
        .bind(u.id)
        .fetch_optional(&st.db)
        .await?;
    let Some(p) = p else {
        if load_meeting(&st.db, id).await?.is_none() {
            return Err(not_found("Meeting not found"));
        }
        return Err(forbidden("Not authorized to access this meeting"));
    };
    let reason = if response == "tidak_hadir" { reason } else { None };
    sqlx::query("UPDATE meeting_participants SET rsvp_status = $2::rsvpstatus, rsvp_reason = $3 WHERE id = $1")
        .bind(p.try_get::<Uuid, _>("id")?)
        .bind(response)
        .bind(reason)
        .execute(&st.db)
        .await?;
    let meeting = participant_meeting(st, id, u.id).await?;
    detail(st, meeting, u.id, StatusCode::OK).await
}

pub async fn lock(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let u = user(st, req.headers()).await?;
    let mut errs = vec![];
    let id = uuid_param(&m, 0, "meeting_id", &mut errs);
    finish(errs)?;
    let id = id.unwrap();
    let meeting = load_meeting(&st.db, id).await?.ok_or_else(|| not_found("Meeting tidak ditemukan"))?;
    if meeting.organizer_id != u.id {
        return Err(forbidden("Hanya organizer yang bisa mengunci presensi"));
    }
    let mut tx = st.db.begin().await?;
    sqlx::query("UPDATE meetings SET attendance_locked = true WHERE id = $1").bind(id).execute(&mut *tx).await?;
    close_attendance(&mut tx, id).await?;
    tx.commit().await?;
    json(StatusCode::OK, &dict(vec![("attendance_locked", PyValue::Bool(true))]))
}

pub async fn attendance(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let u = user(st, &parts.headers).await?;
    let mut errs = vec![];
    let meeting_id = uuid_param(&m, 0, "meeting_id", &mut errs);
    let participant_id = uuid_param(&m, 1, "participant_id", &mut errs);
    let status = match body_object(&body) {
        Err(e) => {
            errs.push(e);
            None
        }
        Ok(obj) => take(&mut errs, required(obj, "status", |v| parse_enum(v, ATTENDANCE))),
    };
    finish(errs)?;
    let (meeting_id, participant_id, status) = (meeting_id.unwrap(), participant_id.unwrap(), status.unwrap());
    let meeting = load_meeting(&st.db, meeting_id).await?.ok_or_else(|| not_found("Meeting tidak ditemukan"))?;
    if meeting.organizer_id != u.id {
        return Err(forbidden("Hanya organizer yang bisa update kehadiran"));
    }
    let p = view::load_participants(&st.db, meeting_id)
        .await?
        .into_iter()
        .find(|p| p.id == participant_id)
        .ok_or_else(|| not_found("Participant tidak ada di meeting ini"))?;
    let checked_in_at = (status == "hadir").then(Utc::now);
    sqlx::query(
        "INSERT INTO attendances (id, participant_id, status, checked_in_at, method) \
         VALUES ($1, $2, $3::attendancestatus, $4, 'manual') \
         ON CONFLICT (participant_id) DO UPDATE SET status = EXCLUDED.status, method = 'manual', checked_in_at = EXCLUDED.checked_in_at",
    )
    .bind(Uuid::new_v4())
    .bind(p.id)
    .bind(status)
    .bind(checked_in_at)
    .execute(&st.db)
    .await?;
    json(
        StatusCode::OK,
        &dict(vec![
            ("participant_id", uuid_s(p.id)),
            ("name", s(p.display_name())),
            ("status", s(status)),
            ("method", s("manual")),
        ]),
    )
}
