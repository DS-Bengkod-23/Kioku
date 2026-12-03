//! Kelompok `admin`: `routers/admin.py` + `services/admin.py` (urutan cek dan aturan sama persis).

use axum::body::Body;
use chrono::{DateTime, Utc};
use http::{header, HeaderValue, Request, Response, StatusCode};
use kioku_common::pycompat::py_isoformat_utc;
use kioku_common::pyjson::{loads_str, PyValue};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::common::{detail_only, dict, finish, json, json_body, opt_s, s, text};
use crate::fastapi::auth::{bearer_user, now_secs, require_admin, require_superadmin, CurrentUser, Role, USER_COLUMNS};
use crate::fastapi::validate::{field_enum, field_str, path_uuid, query_int, query_last, take};
use crate::fastapi::ApiError;
use crate::routes::Matched;
use crate::security::jwt::password_reset_token;
use crate::state::ApiState;

const ROLES: &[&str] = &["user", "admin", "superadmin"];
const LAST_SUPERADMIN: &str = "Tidak boleh menyisakan sistem tanpa superadmin aktif";

async fn admin(st: &ApiState, headers: &http::HeaderMap) -> Result<CurrentUser, ApiError> {
    let u = bearer_user(&st.db, &st.cfg.jwt_secret, headers, now_secs()).await?;
    require_admin(&u)?;
    Ok(u)
}

async fn superadmin(st: &ApiState, headers: &http::HeaderMap) -> Result<CurrentUser, ApiError> {
    let u = bearer_user(&st.db, &st.cfg.jwt_secret, headers, now_secs()).await?;
    require_superadmin(&u)?;
    Ok(u)
}

fn ts(dt: Option<DateTime<Utc>>) -> PyValue {
    dt.map(|d| s(py_isoformat_utc(d))).unwrap_or(PyValue::Null)
}

/// `UserAdminResponse`.
fn user_admin_json(u: &CurrentUser) -> Result<PyValue, ApiError> {
    Ok(dict(vec![
        ("id", s(u.id.to_string())),
        ("name", s(u.name.clone())),
        ("email", s(u.email.clone())),
        ("role", s(u.role.as_str())),
        ("suspended_at", ts(u.suspended_at)),
        ("created_at", s(py_isoformat_utc(u.created_at.ok_or_else(|| ApiError::internal("created_at kosong"))?))),
    ]))
}

async fn user_or_404(st: &ApiState, id: Uuid) -> Result<CurrentUser, ApiError> {
    let row = sqlx::query(&format!("SELECT {USER_COLUMNS} FROM users WHERE id = $1")).bind(id).fetch_optional(&st.db).await?;
    match row {
        Some(r) => CurrentUser::from_row(&r),
        None => Err(ApiError::detail(StatusCode::NOT_FOUND, "User tidak ditemukan")),
    }
}

/// `_assert_actor_can_target`: admin hanya boleh menyentuh user biasa (termasuk tidak dirinya sendiri).
fn assert_can_target(actor: &CurrentUser, target: &CurrentUser) -> Result<(), ApiError> {
    if actor.role == Role::Admin && matches!(target.role, Role::Admin | Role::Superadmin) {
        return Err(ApiError::detail(StatusCode::FORBIDDEN, "Admin tidak dapat menargetkan akun admin/superadmin lain"));
    }
    Ok(())
}

/// Jumlah superadmin aktif, dengan barisnya dikunci (`FOR UPDATE`) di transaksi yang sama dengan
/// perubahan: dua demote/suspend bersamaan atas dua superadmin terakhir tidak bisa sama-sama lolos.
async fn active_superadmins_locked(tx: &mut Transaction<'_, Postgres>) -> Result<usize, ApiError> {
    Ok(sqlx::query("SELECT id FROM users WHERE role = 'superadmin' AND suspended_at IS NULL FOR UPDATE")
        .fetch_all(&mut **tx)
        .await?
        .len())
}

async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    action: &str,
    target_type: &str,
    target: Uuid,
    reason: Option<&str>,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO audit_logs (id, actor_id, action, target_type, target_id, reason, created_at) \
         VALUES ($1, $2, $3::auditaction, $4, $5, $6, $7)",
    )
    .bind(Uuid::new_v4())
    .bind(actor)
    .bind(action)
    .bind(target_type)
    .bind(target)
    .bind(reason)
    .bind(Utc::now())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn one_uuid(m: &Matched, name: &'static str) -> Result<Uuid, ApiError> {
    path_uuid(&m.params[0], name).map_err(|e| ApiError::Validation(vec![e]))
}

pub async fn list_users(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    admin(st, req.headers()).await?;
    let rows = sqlx::query(&format!("SELECT {USER_COLUMNS} FROM users ORDER BY created_at")).fetch_all(&st.db).await?;
    let users = rows.iter().map(|r| CurrentUser::from_row(r).and_then(|u| user_admin_json(&u))).collect::<Result<Vec<_>, _>>()?;
    json(StatusCode::OK, &PyValue::List(users))
}

pub async fn suspend(st: &ApiState, m: Matched, req: Request<Body>, on: bool) -> Result<Response<Body>, ApiError> {
    let actor = admin(st, req.headers()).await?;
    let id = one_uuid(&m, "user_id")?;
    let target = user_or_404(st, id).await?;
    assert_can_target(&actor, &target)?;
    if target.suspended_at.is_some() == on {
        return json(StatusCode::OK, &user_admin_json(&target)?); // sudah begitu — no-op tanpa audit
    }
    let mut tx = st.db.begin().await?;
    if on && target.role == Role::Superadmin && active_superadmins_locked(&mut tx).await? <= 1 {
        return Err(ApiError::detail(StatusCode::FORBIDDEN, LAST_SUPERADMIN));
    }
    let value: Option<DateTime<Utc>> = on.then(Utc::now);
    sqlx::query("UPDATE users SET suspended_at = $1 WHERE id = $2").bind(value).bind(id).execute(&mut *tx).await?;
    audit(&mut tx, actor.id, if on { "suspend_user" } else { "unsuspend_user" }, "user", id, None).await?;
    tx.commit().await?;
    json(StatusCode::OK, &user_admin_json(&user_or_404(st, id).await?)?)
}

pub async fn role(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let actor = superadmin(st, &parts.headers).await?;
    let mut errs = vec![];
    let id = take(&mut errs, path_uuid(&m.params[0], "user_id"));
    let new_role = match crate::fastapi::validate::body_object(&body) {
        Ok(obj) => take(&mut errs, field_enum(obj, "role", ROLES)),
        Err(e) => {
            errs.push(e);
            None
        }
    };
    finish(errs)?;
    let (id, new_role) = (id.unwrap(), Role::parse(new_role.unwrap()).unwrap());
    let target = user_or_404(st, id).await?;
    let old = target.role;
    if old == new_role {
        return json(StatusCode::OK, &user_admin_json(&target)?);
    }
    let mut tx = st.db.begin().await?;
    if old == Role::Superadmin && active_superadmins_locked(&mut tx).await? <= 1 {
        return Err(ApiError::detail(StatusCode::FORBIDDEN, LAST_SUPERADMIN));
    }
    let action = if new_role.rank() > old.rank() { "promote_user" } else { "demote_user" };
    let reason = format!("role changed from {} to {}", old.as_str(), new_role.as_str());
    sqlx::query("UPDATE users SET role = $1::userrole WHERE id = $2").bind(new_role.as_str()).bind(id).execute(&mut *tx).await?;
    audit(&mut tx, actor.id, action, "user", id, Some(&reason)).await?;
    tx.commit().await?;
    json(StatusCode::OK, &user_admin_json(&user_or_404(st, id).await?)?)
}

pub async fn reset_password(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let actor = superadmin(st, req.headers()).await?;
    let id = one_uuid(&m, "user_id")?;
    let target = user_or_404(st, id).await?;
    let Some(current_hash) = target.password_hash.as_deref() else {
        return Err(ApiError::detail(
            StatusCode::BAD_REQUEST,
            "User ini tidak punya password lokal (akun Google SSO) \u{2014} tidak ada yang bisa direset",
        ));
    };
    let token = password_reset_token(id, current_hash, &st.cfg.jwt_secret, st.cfg.password_reset_expire_minutes, now_secs());
    let mailer = st.mailer.as_ref().ok_or_else(|| ApiError::internal("mailer tidak dikonfigurasi (kelompok admin)"))?;
    mailer.send_password_reset(&target.email, &target.name, &token).await?;
    let mut tx = st.db.begin().await?;
    audit(&mut tx, actor.id, "reset_password", "user", id, None).await?;
    tx.commit().await?;
    detail_only(StatusCode::ACCEPTED, "Email reset password telah dikirim")
}

/// JSONB → nilai Python (lewat `json.loads`, sama dengan driver psycopg).
fn jsonb(v: Option<String>) -> Result<PyValue, ApiError> {
    match v {
        None => Ok(PyValue::Null),
        Some(t) => loads_str(&t).map_err(|_| ApiError::internal("jsonb tidak valid")),
    }
}

pub async fn access_request(st: &ApiState, m: Matched, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let (parts, body) = json_body(req).await?;
    let actor = admin(st, &parts.headers).await?;
    let mut errs = vec![];
    let id = take(&mut errs, path_uuid(&m.params[0], "meeting_id"));
    let reason = match crate::fastapi::validate::body_object(&body) {
        Ok(obj) => take(&mut errs, field_str(obj, "reason")),
        Err(e) => {
            errs.push(e);
            None
        }
    };
    finish(errs)?;
    let (id, reason) = (id.unwrap(), text(reason.unwrap())?);
    let found = sqlx::query("SELECT 1 FROM meetings WHERE id = $1").bind(id).fetch_optional(&st.db).await?;
    if found.is_none() {
        return Err(ApiError::detail(StatusCode::NOT_FOUND, "Meeting tidak ditemukan"));
    }
    let tr = sqlx::query("SELECT segments::text AS segments FROM transcripts WHERE meeting_id = $1 LIMIT 1")
        .bind(id)
        .fetch_optional(&st.db)
        .await?;
    let sm = sqlx::query(
        "SELECT tldr, decisions::text AS decisions, topics::text AS topics FROM summaries WHERE meeting_id = $1 LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?;
    let mut tx = st.db.begin().await?;
    audit(&mut tx, actor.id, "request_meeting_access", "meeting", id, Some(&reason)).await?;
    tx.commit().await?;
    let segments = match &tr {
        Some(r) => jsonb(r.try_get("segments")?)?,
        None => PyValue::Null,
    };
    let (tldr, decisions, topics) = match &sm {
        Some(r) => (opt_s(r.try_get("tldr")?), jsonb(r.try_get("decisions")?)?, jsonb(r.try_get("topics")?)?),
        None => (PyValue::Null, PyValue::Null, PyValue::Null),
    };
    json(
        StatusCode::OK,
        &dict(vec![
            ("meeting_id", s(id.to_string())),
            ("transcript_segments", segments),
            ("summary_tldr", tldr),
            ("summary_decisions", decisions),
            ("summary_topics", topics),
        ]),
    )
}

/// 204 FastAPI: body kosong, `content-type: application/json`, tanpa content-length.
fn no_content() -> Response<Body> {
    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = StatusCode::NO_CONTENT;
    resp.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    resp
}

pub async fn soft_delete(st: &ApiState, m: Matched, req: Request<Body>, meeting: bool) -> Result<Response<Body>, ApiError> {
    let actor = admin(st, req.headers()).await?;
    let (table, param, not_found, action, target_type) = if meeting {
        ("meetings", "meeting_id", "Meeting tidak ditemukan", "delete_meeting", "meeting")
    } else {
        ("recordings", "recording_id", "Recording tidak ditemukan", "delete_recording", "recording")
    };
    let id = one_uuid(&m, param)?;
    let row = sqlx::query(&format!("SELECT deleted_at FROM {table} WHERE id = $1")).bind(id).fetch_optional(&st.db).await?;
    let Some(row) = row else { return Err(ApiError::detail(StatusCode::NOT_FOUND, not_found)) };
    let deleted: Option<DateTime<Utc>> = row.try_get("deleted_at")?;
    if deleted.is_none() {
        let mut tx = st.db.begin().await?;
        sqlx::query(&format!("UPDATE {table} SET deleted_at = $1, deleted_by_admin_id = $2 WHERE id = $3"))
            .bind(Utc::now())
            .bind(actor.id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        audit(&mut tx, actor.id, action, target_type, id, None).await?;
        tx.commit().await?;
    }
    Ok(no_content())
}

pub async fn audit_logs(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    let actor = admin(st, req.headers()).await?;
    let query = req.uri().query();
    let mut errs = vec![];
    let limit = take(&mut errs, query_int(query_last(query, "limit").as_deref(), "limit", 50, 1, Some(200)));
    let offset = take(&mut errs, query_int(query_last(query, "offset").as_deref(), "offset", 0, 0, None));
    finish(errs)?;
    let only_own = actor.role == Role::Admin;
    let rows = sqlx::query(
        "SELECT l.id, l.actor_id, u.name AS actor_name, u.email AS actor_email, l.action::text AS action, \
                l.target_type, l.target_id, l.reason, l.created_at \
         FROM audit_logs l LEFT JOIN users u ON u.id = l.actor_id \
         WHERE ($1 = false OR l.actor_id = $2) ORDER BY l.created_at DESC OFFSET $3 LIMIT $4",
    )
    .bind(only_own)
    .bind(actor.id)
    .bind(offset.unwrap())
    .bind(limit.unwrap())
    .fetch_all(&st.db)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        let actor_id: Option<Uuid> = r.try_get("actor_id")?;
        let target_id: Uuid = r.try_get("target_id")?;
        out.push(dict(vec![
            ("id", s(r.try_get::<Uuid, _>("id")?.to_string())),
            ("actor_id", actor_id.map(|a| s(a.to_string())).unwrap_or(PyValue::Null)),
            ("actor_name", opt_s(r.try_get("actor_name")?)),
            ("actor_email", opt_s(r.try_get("actor_email")?)),
            ("action", s(r.try_get::<String, _>("action")?)),
            ("target_type", s(r.try_get::<String, _>("target_type")?)),
            ("target_id", s(target_id.to_string())),
            ("reason", opt_s(r.try_get("reason")?)),
            ("created_at", s(py_isoformat_utc(r.try_get("created_at")?))),
        ]));
    }
    json(StatusCode::OK, &PyValue::List(out))
}

pub async fn list_meetings(st: &ApiState, req: Request<Body>) -> Result<Response<Body>, ApiError> {
    admin(st, req.headers()).await?;
    let meetings = sqlx::query(
        "SELECT m.id, m.title, m.scheduled_at, m.status::text AS status, o.name AS organizer_name, o.email AS organizer_email, \
                (SELECT count(*) FROM action_items a WHERE a.meeting_id = m.id AND a.status = 'open') AS open_count, \
                (SELECT count(*) FROM action_items a WHERE a.meeting_id = m.id AND a.status = 'done') AS done_count \
         FROM meetings m JOIN users o ON o.id = m.organizer_id ORDER BY m.scheduled_at DESC, m.id",
    )
    .fetch_all(&st.db)
    .await?;
    let participants = sqlx::query(
        "SELECT p.meeting_id, COALESCE(u.name, p.email) AS name, p.email, p.role::text AS role, a.status::text AS attendance \
         FROM meeting_participants p LEFT JOIN users u ON u.id = p.user_id LEFT JOIN attendances a ON a.participant_id = p.id \
         ORDER BY p.meeting_id, p.email, p.id",
    )
    .fetch_all(&st.db)
    .await?;
    // Peserta dikelompokkan per meeting sekali jalan (bukan dipindai ulang untuk tiap meeting).
    let mut by_meeting: std::collections::HashMap<Uuid, Vec<PyValue>> = std::collections::HashMap::new();
    for p in &participants {
        by_meeting.entry(p.try_get("meeting_id")?).or_default().push(dict(vec![
            ("name", s(p.try_get::<String, _>("name")?)),
            ("email", s(p.try_get::<String, _>("email")?)),
            ("role", s(p.try_get::<String, _>("role")?)),
            ("attendance_status", opt_s(p.try_get("attendance")?)),
        ]));
    }
    let mut out = Vec::with_capacity(meetings.len());
    for m in &meetings {
        let id: Uuid = m.try_get("id")?;
        let ps = by_meeting.remove(&id).unwrap_or_default();
        out.push(dict(vec![
            ("id", s(id.to_string())),
            ("title", s(m.try_get::<String, _>("title")?)),
            ("scheduled_at", s(py_isoformat_utc(m.try_get("scheduled_at")?))),
            ("status", s(m.try_get::<String, _>("status")?)),
            ("organizer_name", s(m.try_get::<String, _>("organizer_name")?)),
            ("organizer_email", s(m.try_get::<String, _>("organizer_email")?)),
            ("participants", PyValue::List(ps)),
            (
                "action_items",
                dict(vec![
                    ("open", PyValue::Int(m.try_get::<i64, _>("open_count")?.to_string())),
                    ("done", PyValue::Int(m.try_get::<i64, _>("done_count")?.to_string())),
                ]),
            ),
        ]));
    }
    json(StatusCode::OK, &PyValue::List(out))
}
