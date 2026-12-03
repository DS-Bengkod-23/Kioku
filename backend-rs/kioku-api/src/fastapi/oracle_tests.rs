//! Test terhadap `parity/oracle/oracle.json`: rute mini di `gen_oracle.py::fastapi_validation_cases`
//! disusun ulang dari fungsi validasi Rust, lalu status + body + content-type harus sama persis.

use axum::body::Body;
use base64::Engine;
use http::{Response, StatusCode};
use http_body_util::BodyExt;
use kioku_common::pycompat::py_unquote;
use kioku_common::pyjson::{dumps, PyStr, PyValue};
use serde_json::Value;

use super::body::{content_maintype_subtype, decode_json_body};
use super::error::{json_response, ApiError};
use super::validate::{body_object, field_enum, field_opt_str, field_str, path_uuid, query_int, query_last, take};

fn oracle() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("oracle.json")).unwrap()
}

fn b64(v: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(v.as_str().unwrap()).unwrap()
}

fn s(v: &str) -> PyValue {
    PyValue::Str(PyStr::new(v))
}

fn ok_json(v: PyValue) -> Result<Response<Body>, ApiError> {
    Ok(json_response(StatusCode::OK, dumps(&v).map_err(|_| ApiError::internal("dumps"))?))
}

const ROLES: &[&str] = &["user", "admin", "superadmin"];
const PROFILE_FIELDS: &[&str] = &["name", "email", "job_title", "department", "bio"];

/// Satu request ke rute mini, urutan langkah sama dengan FastAPI.
fn route(method: &str, target: &str, ct: Option<&str>, body: &[u8]) -> Result<Response<Body>, ApiError> {
    let (raw_path, query) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };
    let path = py_unquote(raw_path);
    match (method, path.as_str()) {
        ("POST", "/login") => {
            let b = decode_json_body(ct, body)?;
            let obj = body_object(&b).map_err(|e| ApiError::Validation(vec![e]))?;
            let mut errs = vec![];
            take(&mut errs, field_str(obj, "email"));
            take(&mut errs, field_str(obj, "password"));
            if !errs.is_empty() {
                return Err(ApiError::Validation(errs));
            }
            ok_json(PyValue::Dict(vec![(PyStr::new("ok"), PyValue::Bool(true))]))
        }
        ("PATCH", "/me") => {
            let b = decode_json_body(ct, body)?;
            let obj = body_object(&b).map_err(|e| ApiError::Validation(vec![e]))?;
            let mut errs = vec![];
            let mut set = vec![];
            for f in PROFILE_FIELDS {
                if let Some(Some(v)) = take(&mut errs, field_opt_str(obj, f)) {
                    set.push((PyStr::new(*f), v.map(PyValue::Str).unwrap_or(PyValue::Null)));
                }
            }
            if !errs.is_empty() {
                return Err(ApiError::Validation(errs));
            }
            ok_json(PyValue::Dict(set))
        }
        ("PATCH", p) if p.starts_with("/users/") && p.ends_with("/role") => {
            let raw_id = &p["/users/".len()..p.len() - "/role".len()];
            let b = decode_json_body(ct, body)?;
            let mut errs = vec![];
            let id = take(&mut errs, path_uuid(raw_id, "user_id"));
            let role = match body_object(&b) {
                Ok(obj) => take(&mut errs, field_enum(obj, "role", ROLES)),
                Err(e) => {
                    errs.push(e);
                    None
                }
            };
            if !errs.is_empty() {
                return Err(ApiError::Validation(errs));
            }
            ok_json(PyValue::Dict(vec![
                (PyStr::new("user_id"), s(&id.unwrap().to_string())),
                (PyStr::new("role"), s(role.unwrap())),
            ]))
        }
        ("GET", "/audit") => {
            let mut errs = vec![];
            let limit = take(&mut errs, query_int(query_last(query, "limit").as_deref(), "limit", 50, 1, Some(200)));
            let offset = take(&mut errs, query_int(query_last(query, "offset").as_deref(), "offset", 0, 0, None));
            if !errs.is_empty() {
                return Err(ApiError::Validation(errs));
            }
            ok_json(PyValue::Dict(vec![
                (PyStr::new("limit"), PyValue::Int(limit.unwrap().to_string())),
                (PyStr::new("offset"), PyValue::Int(offset.unwrap().to_string())),
            ]))
        }
        _ => panic!("rute tidak dikenal {method} {path}"),
    }
}

#[tokio::test]
async fn validate_matches_fastapi_oracle() {
    for c in oracle()["fastapi_validation"].as_array().unwrap() {
        let method = c["method"].as_str().unwrap();
        let target = c["path"].as_str().unwrap();
        let ct = c["content_type"].as_str();
        let resp = match route(method, target, ct, &b64(&c["body"])) {
            Ok(r) => r,
            Err(e) => e.into_response().0,
        };
        let status = resp.status().as_u16();
        let ctype = resp.headers().get("content-type").map(|v| v.to_str().unwrap().to_string());
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let want = b64(&c["response"]);
        assert_eq!(
            (status, String::from_utf8_lossy(&body).into_owned(), ctype.as_deref()),
            (c["status"].as_u64().unwrap() as u16, String::from_utf8_lossy(&want).into_owned(), c["response_type"].as_str()),
            "{method} {target} ct={ct:?} body={:?}",
            String::from_utf8_lossy(&b64(&c["body"])),
        );
    }
}

#[test]
fn content_type_matches_email_message() {
    for c in oracle()["content_type"].as_array().unwrap() {
        let h = c[0].as_str().unwrap();
        let got = content_maintype_subtype(Some(h));
        assert_eq!((got.0.as_str(), got.1.as_str()), (c[1].as_str().unwrap(), c[2].as_str().unwrap()), "{h:?}");
    }
}

#[tokio::test]
async fn error_body_shape() {
    let resp = route("POST", "/login", Some("application/json"), br#"{"email":"a@b.c"}"#).unwrap_err().into_response().0;
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        &body[..],
        br#"{"detail":[{"type":"missing","loc":["body","password"],"msg":"Field required","input":{"email":"a@b.c"}}]}"#
    );
}

#[test]
fn internal_error_has_no_cors() {
    let (resp, cors) = ApiError::internal("boom").into_response();
    assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(resp.headers()["content-type"], "text/plain; charset=utf-8");
    assert!(!cors);
    let (_, cors) = ApiError::Integrity.into_response();
    assert!(cors);
}

// ---- Tahap 4: `fastapi_validation_t4` (skema meeting / action item / check-in asli) ----

use super::validate::{
    check_ge, opt, parse_bool, parse_date, parse_datetime, parse_enum, parse_int, parse_literal, parse_str, parse_str_list,
    parse_uuid, query_opt, raw_field, req, value_error, with_default,
};

const ATTENDANCE: &[&str] = &["pending", "hadir", "tidak_hadir"];
const AI_STATUS: &[&str] = &["open", "done"];
const RSVP: &[&str] = &["akan_hadir", "tidak_hadir"];
const MEETING_UPDATE_FIELDS: &[&str] =
    &["title", "location", "location_building", "location_room", "location_city", "description", "agenda_text"];

fn k(name: &str) -> PyStr {
    PyStr::new(name)
}

fn opt_py<T>(v: Option<T>, f: impl Fn(T) -> PyValue) -> PyValue {
    v.map(f).unwrap_or(PyValue::Null)
}

fn strs(v: Vec<PyStr>) -> PyValue {
    PyValue::List(v.into_iter().map(PyValue::Str).collect())
}

fn done(errs: Vec<super::error::ErrorItem>, out: Vec<(PyStr, PyValue)>) -> Result<Response<Body>, ApiError> {
    if !errs.is_empty() {
        return Err(ApiError::Validation(errs));
    }
    ok_json(PyValue::Dict(out))
}

fn route_t4(method: &str, target: &str, body: &[u8]) -> Result<Response<Body>, ApiError> {
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };
    let ct = Some("application/json");
    let mut errs = vec![];
    let mut out = vec![];
    if method == "GET" {
        let q = |n: &str| query_last(query, n);
        if path == "/meetings" {
            let page = take(&mut errs, query_int(q("page").as_deref(), "page", 1, 1, None));
            let limit = take(&mut errs, query_int(q("limit").as_deref(), "limit", 10, 1, Some(100)));
            let status = q("status");
            let from = take(&mut errs, query_opt(q("date_from").as_deref(), "date_from", parse_date));
            let to = take(&mut errs, query_opt(q("date_to").as_deref(), "date_to", parse_date));
            if errs.is_empty() {
                out = vec![
                    (k("page"), PyValue::Int(page.unwrap().to_string())),
                    (k("limit"), PyValue::Int(limit.unwrap().to_string())),
                    (k("status"), opt_py(status, |s| s_(&s))),
                    (k("date_from"), opt_py(from.unwrap(), |d| s_(&d.to_string()))),
                    (k("date_to"), opt_py(to.unwrap(), |d| s_(&d.to_string()))),
                ];
            }
        } else {
            let st = take(&mut errs, query_opt(q("status").as_deref(), "status", |v| parse_enum(v, AI_STATUS)));
            if errs.is_empty() {
                out = vec![(k("status"), opt_py(st.unwrap(), s_))];
            }
        }
        return done(errs, out);
    }
    let b = decode_json_body(ct, body)?;
    let obj = body_object(&b).map_err(|e| ApiError::Validation(vec![e]))?;
    match (method, path) {
        ("POST", "/meetings") => {
            let title = take(&mut errs, req(obj, "title", parse_str));
            let at = take(&mut errs, req(obj, "scheduled_at", parse_datetime));
            let emails = take(&mut errs, req(obj, "participant_emails", parse_str_list));
            let dur = take(&mut errs, with_default(obj, "duration_minutes", 60, |v| parse_int(v).and_then(|n| check_ge(n, 1))));
            if errs.is_empty() {
                out = vec![
                    (k("title"), PyValue::Str(title.unwrap())),
                    (k("scheduled_at"), s_(&at.unwrap().isoformat())),
                    (k("duration_minutes"), PyValue::Int(dur.unwrap().to_string())),
                    (k("participant_emails"), strs(emails.unwrap())),
                ];
            }
        }
        ("PATCH", "/meetings") => {
            // urutan field = urutan skema MeetingUpdate
            for name in ["title", "scheduled_at", "location", "location_building", "location_room", "location_city",
                         "description", "agenda_text", "duration_minutes", "participant_emails"] {
                let name: &'static str = name;
                let val = match name {
                    "scheduled_at" => take(&mut errs, opt(obj, name, parse_datetime)).map(|o| o.map(|x| x.map(|d| s_(&d.isoformat())))),
                    "duration_minutes" => take(&mut errs, opt(obj, name, |v| parse_int(v).and_then(|n| check_ge(n, 1))))
                        .map(|o| o.map(|x| x.map(|n| PyValue::Int(n.to_string())))),
                    "participant_emails" => take(&mut errs, opt(obj, name, parse_str_list)).map(|o| o.map(|x| x.map(strs))),
                    _ => {
                        debug_assert!(MEETING_UPDATE_FIELDS.contains(&name));
                        take(&mut errs, opt(obj, name, parse_str)).map(|o| o.map(|x| x.map(PyValue::Str)))
                    }
                };
                if let Some(Some(v)) = val {
                    out.push((k(name), v.unwrap_or(PyValue::Null)));
                }
            }
        }
        ("PATCH", "/rsvp") => {
            let r = take(&mut errs, req(obj, "response", |v| parse_literal(v, RSVP)));
            let reason = take(&mut errs, opt(obj, "reason", parse_str));
            if errs.is_empty() {
                out = vec![(k("response"), s_(r.unwrap())), (k("reason"), opt_py(reason.unwrap().flatten(), PyValue::Str))];
            }
        }
        ("PATCH", "/attendance") => {
            let st = take(&mut errs, req(obj, "status", |v| parse_enum(v, ATTENDANCE)));
            if errs.is_empty() {
                out = vec![(k("status"), s_(st.unwrap()))];
            }
        }
        ("PATCH", "/checkin-ai") => {
            let st = take(&mut errs, req(obj, "status", |v| parse_enum(v, AI_STATUS)));
            if errs.is_empty() {
                out = vec![(k("status"), s_(st.unwrap()))];
            }
        }
        ("POST", "/action-items") => {
            let task = take(&mut errs, req(obj, "task", parse_str));
            let a = take(&mut errs, opt(obj, "assignee_participant_id", parse_uuid));
            let d = take(&mut errs, opt(obj, "due_date", parse_date));
            if errs.is_empty() {
                out = vec![
                    (k("task"), PyValue::Str(task.unwrap())),
                    (k("assignee_participant_id"), opt_py(a.unwrap().flatten(), |u| s_(&u.to_string()))),
                    (k("due_date"), opt_py(d.unwrap().flatten(), |d| s_(&d.to_string()))),
                ];
            }
        }
        ("PATCH", "/action-items") => {
            let st = take(&mut errs, opt(obj, "status", |v| parse_enum(v, AI_STATUS)));
            let a = take(&mut errs, opt(obj, "assignee_participant_id", parse_uuid));
            let d = take(&mut errs, opt(obj, "due_date", parse_date));
            let task = take(&mut errs, opt(obj, "task", parse_str));
            let task = match task {
                Some(Some(Some(t))) => {
                    let stripped = kioku_common::pycompat::py_strip(&t.text).to_string();
                    if stripped.is_empty() {
                        errs.push(value_error("task", raw_field(obj, "task").unwrap(), "Teks tugas tidak boleh kosong"));
                        None
                    } else {
                        Some(Some(Some(PyStr::new(stripped))))
                    }
                }
                other => other,
            };
            let dr = take(&mut errs, opt(obj, "dismiss_review", parse_bool));
            if errs.is_empty() {
                if let Some(v) = st.unwrap() {
                    out.push((k("status"), opt_py(v, s_)));
                }
                if let Some(v) = a.unwrap() {
                    out.push((k("assignee_participant_id"), opt_py(v, |u| s_(&u.to_string()))));
                }
                if let Some(v) = d.unwrap() {
                    out.push((k("due_date"), opt_py(v, |d| s_(&d.to_string()))));
                }
                if let Some(v) = task.unwrap() {
                    out.push((k("task"), opt_py(v, PyValue::Str)));
                }
                if let Some(v) = dr.unwrap() {
                    out.push((k("dismiss_review"), opt_py(v, PyValue::Bool)));
                }
            }
        }
        _ => panic!("rute tidak dikenal {method} {path}"),
    }
    done(errs, out)
}

fn s_(v: &str) -> PyValue {
    s(v)
}

#[tokio::test]
async fn validate_new_types_match_pydantic_oracle() {
    for c in oracle()["fastapi_validation_t4"].as_array().unwrap() {
        let method = c["method"].as_str().unwrap();
        let target = c["path"].as_str().unwrap();
        let resp = match route_t4(method, target, &b64(&c["body"])) {
            Ok(r) => r,
            Err(e) => e.into_response().0,
        };
        let status = resp.status().as_u16();
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            (status, String::from_utf8_lossy(&body).into_owned()),
            (c["status"].as_u64().unwrap() as u16, String::from_utf8_lossy(&b64(&c["response"])).into_owned()),
            "{method} {target} body={}",
            String::from_utf8_lossy(&b64(&c["body"])),
        );
    }
}
