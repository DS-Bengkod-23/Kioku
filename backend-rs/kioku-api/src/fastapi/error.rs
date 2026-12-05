//! Respons error FastAPI/Starlette.

use axum::body::Body;
use http::{header, HeaderValue, Response, StatusCode};
use kioku_common::pyjson::{dumps, py_json_string, PyStr, PyValue};

/// Pesan handler `IntegrityError` global di `backend/app/main.py`.
pub const INTEGRITY_DETAIL: &str = "Data bertentangan dengan data lain yang sudah ada. Coba muat ulang halaman.";
/// Pesan FastAPI saat body tidak bisa dibaca (decode gagal, multipart rusak).
pub const BODY_PARSE_DETAIL: &str = "There was an error parsing the body";

#[derive(Clone, Debug, PartialEq)]
pub enum LocPart {
    Key(&'static str),
    Index(usize),
    /// Kunci dict dari input (mis. label speaker di `renames`).
    Text(PyStr),
}

/// Satu item `detail` 422 (`exc.errors(include_url=False)` Pydantic, lewat `jsonable_encoder`).
#[derive(Clone, Debug, PartialEq)]
pub struct ErrorItem {
    pub kind: &'static str,
    pub loc: Vec<LocPart>,
    pub msg: String,
    pub input: PyValue,
    pub ctx: Option<Vec<(&'static str, PyValue)>>,
}

impl ErrorItem {
    fn to_py(&self) -> PyValue {
        let loc = self
            .loc
            .iter()
            .map(|p| match p {
                LocPart::Key(k) => PyValue::Str(PyStr::new(*k)),
                LocPart::Index(i) => PyValue::Int(i.to_string()),
                LocPart::Text(k) => PyValue::Str(k.clone()),
            })
            .collect();
        let mut items = vec![
            (PyStr::new("type"), PyValue::Str(PyStr::new(self.kind))),
            (PyStr::new("loc"), PyValue::List(loc)),
            (PyStr::new("msg"), PyValue::Str(PyStr::new(self.msg.clone()))),
            (PyStr::new("input"), self.input.clone()),
        ];
        if let Some(ctx) = &self.ctx {
            let ctx = ctx.iter().map(|(k, v)| (PyStr::new(*k), v.clone())).collect();
            items.push((PyStr::new("ctx"), PyValue::Dict(ctx)));
        }
        PyValue::Dict(items)
    }
}

#[derive(Debug)]
pub enum ApiError {
    /// `HTTPException(status, detail)`; `bearer_challenge` = header `WWW-Authenticate: Bearer`.
    Detail { status: StatusCode, detail: String, bearer_challenge: bool },
    /// `DetailedHTTPException`: `{"detail": ..., **extra}` (field tambahan sejajar `detail`).
    DetailExtra { status: StatusCode, detail: String, extra: Vec<(&'static str, PyValue)> },
    /// `RequestValidationError` → 422.
    Validation(Vec<ErrorItem>),
    /// slowapi `_rate_limit_exceeded_handler`; isi = teks batas, mis. `10 per 1 minute`.
    RateLimited(String),
    /// `IntegrityError` → 409 (handler global).
    Integrity,
    /// Exception tak tertangani → 500 polos dari `ServerErrorMiddleware` (tanpa header CORS).
    Internal(anyhow::Error),
}

impl ApiError {
    pub fn detail(status: StatusCode, detail: impl Into<String>) -> Self {
        ApiError::Detail { status, detail: detail.into(), bearer_challenge: false }
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        ApiError::Internal(anyhow::anyhow!(msg.into()))
    }

    /// Respons + apakah middleware CORS ikut menambah header (500 dibuat di luar CORSMiddleware).
    pub fn into_response(self) -> (Response<Body>, bool) {
        match self {
            ApiError::Detail { status, detail, bearer_challenge } => {
                let mut resp = json_response(status, format!("{{\"detail\":{}}}", py_json_string(&detail)));
                if bearer_challenge {
                    resp.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
                }
                (resp, true)
            }
            ApiError::DetailExtra { status, detail, extra } => {
                let mut items = vec![(PyStr::new("detail"), PyValue::Str(PyStr::new(detail)))];
                items.extend(extra.into_iter().map(|(k, v)| (PyStr::new(k), v)));
                match dumps(&PyValue::Dict(items)) {
                    Ok(body) => (json_response(status, body), true),
                    Err(_) => internal_response(),
                }
            }
            ApiError::Validation(items) => {
                let detail = PyValue::Dict(vec![(
                    PyStr::new("detail"),
                    PyValue::List(items.iter().map(ErrorItem::to_py).collect()),
                )]);
                match dumps(&detail) {
                    Ok(body) => (json_response(StatusCode::UNPROCESSABLE_ENTITY, body), true),
                    // Starlette JSONResponse gagal me-render (NaN/inf/surrogate di `input`) → 500.
                    Err(_) => internal_response(),
                }
            }
            ApiError::RateLimited(limit) => {
                let body = format!("{{\"error\":{}}}", py_json_string(&format!("Rate limit exceeded: {limit}")));
                (json_response(StatusCode::TOO_MANY_REQUESTS, body), true)
            }
            ApiError::Integrity => (
                json_response(StatusCode::CONFLICT, format!("{{\"detail\":{}}}", py_json_string(INTEGRITY_DETAIL))),
                true,
            ),
            ApiError::Internal(_) => internal_response(),
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        // SQLSTATE kelas 23 = integrity constraint violation (unique, not null, FK, check),
        // yang di SQLAlchemy muncul sebagai IntegrityError.
        if let sqlx::Error::Database(db) = &e {
            if db.code().is_some_and(|c| c.starts_with("23")) {
                return ApiError::Integrity;
            }
        }
        ApiError::Internal(e.into())
    }
}

/// `JSONResponse` Starlette: body apa adanya, `content-type: application/json`, `content-length`.
pub fn json_response(status: StatusCode, body: String) -> Response<Body> {
    let len = body.len();
    let mut resp = Response::new(Body::from(body));
    *resp.status_mut() = status;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    resp
}

fn internal_response() -> (Response<Body>, bool) {
    let body = "Internal Server Error";
    let mut resp = Response::new(Body::from(body));
    *resp.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(body.len()));
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    (resp, false)
}
