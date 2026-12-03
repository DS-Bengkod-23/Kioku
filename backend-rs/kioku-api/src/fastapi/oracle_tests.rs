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
