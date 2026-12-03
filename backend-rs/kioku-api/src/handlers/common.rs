//! Potongan yang dipakai semua handler.

use axum::body::Body;
use http::{header, HeaderMap, HeaderValue, Request, Response, StatusCode};
use kioku_common::pyjson::{dumps, PyStr, PyValue};

use crate::fastapi::body::{decode_json_body, BodyInput};
use crate::fastapi::error::json_response;
use crate::fastapi::validate::{body_object, Object};
use crate::fastapi::{ApiError, ErrorItem};

/// Header pertama, di-decode latin-1 seperti Starlette `request.headers.get`.
pub fn header_str(headers: &HeaderMap, name: header::HeaderName) -> Option<String> {
    headers.get(name).map(|v| v.as_bytes().iter().map(|&b| b as char).collect())
}

/// Baca body lalu decode seperti FastAPI (JSON rusak → 422/400 sebelum dependency).
pub async fn json_body(req: Request<Body>) -> Result<(http::request::Parts, BodyInput), ApiError> {
    let (parts, body) = req.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX).await.map_err(|e| ApiError::internal(e.to_string()))?;
    let ct = header_str(&parts.headers, header::CONTENT_TYPE);
    let input = decode_json_body(ct.as_deref(), &bytes)?;
    Ok((parts, input))
}

/// Objek body, atau 422 dengan satu error (body kosong / bukan objek).
pub fn object(b: &BodyInput) -> Result<&Object, ApiError> {
    body_object(b).map_err(|e| ApiError::Validation(vec![e]))
}

pub fn finish(errors: Vec<ErrorItem>) -> Result<(), ApiError> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(ApiError::Validation(errors))
    }
}

/// String Python yang dipakai ke DB/bcrypt: lone surrogate gagal di-encode UTF-8 → 500.
pub fn text(s: PyStr) -> Result<String, ApiError> {
    if s.lone_surrogate {
        return Err(ApiError::internal("string tidak bisa di-encode UTF-8"));
    }
    Ok(s.text)
}

pub fn s(v: impl Into<String>) -> PyValue {
    PyValue::Str(PyStr::new(v))
}

pub fn opt_s(v: Option<String>) -> PyValue {
    v.map(s).unwrap_or(PyValue::Null)
}

pub fn dict(items: Vec<(&str, PyValue)>) -> PyValue {
    PyValue::Dict(items.into_iter().map(|(k, v)| (PyStr::new(k), v)).collect())
}

/// `JSONResponse` dari nilai Python.
pub fn json(status: StatusCode, v: &PyValue) -> Result<Response<Body>, ApiError> {
    Ok(json_response(status, dumps(v).map_err(|_| ApiError::internal("respons tidak bisa di-render"))?))
}

pub fn detail_only(status: StatusCode, detail: &str) -> Result<Response<Body>, ApiError> {
    json(status, &dict(vec![("detail", s(detail))]))
}

/// 204 dari route FastAPI `status_code=204` yang mengembalikan `None`: body kosong,
/// `content-type: application/json`, tanpa content-length.
pub fn no_content() -> Response<Body> {
    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = StatusCode::NO_CONTENT;
    resp.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    resp
}

/// 204 dari `return Response(status_code=204)` eksplisit: tanpa content-type.
pub fn bare_no_content() -> Response<Body> {
    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = StatusCode::NO_CONTENT;
    resp
}

/// JSONB yang dibaca sebagai `::text` → nilai Python (`json.loads`, sama dengan driver psycopg).
pub fn jsonb(v: Option<String>) -> Result<PyValue, ApiError> {
    match v {
        None => Ok(PyValue::Null),
        Some(t) => kioku_common::pyjson::loads_str(&t).map_err(|_| ApiError::internal("jsonb tidak valid")),
    }
}

/// Datetime gaya serializer Pydantic (`…Z`), `null` bila kosong.
pub fn ts(dt: Option<chrono::DateTime<chrono::Utc>>) -> PyValue {
    dt.map(|d| s(kioku_common::pycompat::py_isoformat_utc(d))).unwrap_or(PyValue::Null)
}

pub fn int(n: i64) -> PyValue {
    PyValue::Int(n.to_string())
}

pub fn uuid_s(id: uuid::Uuid) -> PyValue {
    s(id.to_string())
}

pub fn opt_uuid(id: Option<uuid::Uuid>) -> PyValue {
    id.map(uuid_s).unwrap_or(PyValue::Null)
}

/// `date.isoformat()`.
pub fn opt_date(d: Option<chrono::NaiveDate>) -> PyValue {
    d.map(|d| s(d.format("%Y-%m-%d").to_string())).unwrap_or(PyValue::Null)
}
