//! Membaca body JSON seperti `fastapi.routing.get_request_handler`.

use http::StatusCode;
use kioku_common::pycompat::py_strip;
use kioku_common::pyjson::{loads, LoadError, PyValue};

use super::error::{ApiError, ErrorItem, LocPart, BODY_PARSE_DETAIL};

#[derive(Clone, Debug, PartialEq)]
pub enum BodyInput {
    /// Body kosong (FastAPI tidak mem-parse; dianggap `None`).
    Absent,
    Json(PyValue),
    /// Content-type bukan JSON: Pydantic menerima `bytes` mentah.
    Raw(Vec<u8>),
}

/// `email.message.Message.get_content_type()` dipecah jadi (maintype, subtype).
pub fn content_maintype_subtype(ct: Option<&str>) -> (String, String) {
    let Some(value) = ct else { return ("text".into(), "plain".into()) };
    let main = py_strip(value.split(';').next().unwrap_or("")).to_lowercase();
    if main.matches('/').count() != 1 {
        return ("text".into(), "plain".into());
    }
    let (a, b) = main.split_once('/').unwrap();
    (a.to_string(), b.to_string())
}

/// Body JSON: header content-type tidak ada/kosong → parse JSON; `application/json` atau
/// `application/*+json` → parse JSON; selain itu body mentah. Error decode JSON jadi 422
/// `json_invalid`; body yang sama sekali tidak bisa di-decode jadi 400.
pub fn decode_json_body(ct: Option<&str>, bytes: &[u8]) -> Result<BodyInput, ApiError> {
    if bytes.is_empty() {
        return Ok(BodyInput::Absent);
    }
    let is_json = match ct {
        None | Some("") => true,
        Some(_) => {
            let (main, sub) = content_maintype_subtype(ct);
            main == "application" && (sub == "json" || sub.ends_with("+json"))
        }
    };
    if !is_json {
        return Ok(BodyInput::Raw(bytes.to_vec()));
    }
    match loads(bytes) {
        Ok(v) => Ok(BodyInput::Json(v)),
        Err(LoadError::Json { msg, pos }) => Err(ApiError::Validation(vec![ErrorItem {
            kind: "json_invalid",
            loc: vec![LocPart::Key("body"), LocPart::Index(pos)],
            msg: "JSON decode error".into(),
            input: PyValue::Dict(vec![]),
            ctx: Some(vec![("error", PyValue::Str(kioku_common::pyjson::PyStr::new(msg)))]),
        }])),
        Err(LoadError::Fatal(_)) => Err(ApiError::detail(StatusCode::BAD_REQUEST, BODY_PARSE_DETAIL)),
    }
}
