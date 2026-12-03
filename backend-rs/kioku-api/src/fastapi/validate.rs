//! Validasi gaya Pydantic 2.13.4 (mode lax, input Python) untuk tipe yang dipakai endpoint Rust:
//! `str`, `Optional[str]`, enum string, `UUID` di path, `int` di query dengan `ge`/`le`.
//! Pesan, `type`, `loc`, `input`, `ctx` mengikuti `parity/oracle/oracle.json` (`fastapi_validation`).

use kioku_common::pyjson::{PyStr, PyValue};
use uuid::Uuid;

use super::body::BodyInput;
use super::error::{ErrorItem, LocPart};

pub type Object = [(PyStr, PyValue)];

/// Kumpulkan error tanpa berhenti di yang pertama (Pydantic melaporkan semua field).
pub fn take<T>(errors: &mut Vec<ErrorItem>, r: Result<T, ErrorItem>) -> Option<T> {
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            errors.push(e);
            None
        }
    }
}

fn get<'a>(obj: &'a Object, name: &str) -> Option<&'a PyValue> {
    obj.iter().find(|(k, _)| !k.lone_surrogate && k.text == name).map(|(_, v)| v)
}

/// Body model: harus objek JSON. Kosong/`null` → `missing`, selain objek → `model_attributes_type`.
pub fn body_object(b: &BodyInput) -> Result<&Object, ErrorItem> {
    let item = |kind: &'static str, msg: &str, input: PyValue| ErrorItem {
        kind,
        loc: vec![LocPart::Key("body")],
        msg: msg.into(),
        input,
        ctx: None,
    };
    match b {
        BodyInput::Json(PyValue::Dict(items)) => Ok(items),
        BodyInput::Absent | BodyInput::Json(PyValue::Null) => Err(item("missing", "Field required", PyValue::Null)),
        BodyInput::Json(other) => Err(item(
            "model_attributes_type",
            "Input should be a valid dictionary or object to extract fields from",
            other.clone(),
        )),
        // jsonable_encoder(bytes) = bytes.decode() → UTF-8 tidak sah meledak saat render (500).
        BodyInput::Raw(bytes) => {
            let text = String::from_utf8(bytes.clone());
            let input = match text {
                Ok(t) => PyStr::new(t),
                Err(e) => PyStr { text: String::from_utf8_lossy(e.as_bytes()).into_owned(), lone_surrogate: true },
            };
            Err(item(
                "model_attributes_type",
                "Input should be a valid dictionary or object to extract fields from",
                PyValue::Str(input),
            ))
        }
    }
}

fn missing(obj: &Object, name: &'static str) -> ErrorItem {
    ErrorItem {
        kind: "missing",
        loc: vec![LocPart::Key("body"), LocPart::Key(name)],
        msg: "Field required".into(),
        input: PyValue::Dict(obj.to_vec()),
        ctx: None,
    }
}

fn string_type(name: &'static str, v: &PyValue) -> ErrorItem {
    ErrorItem {
        kind: "string_type",
        loc: vec![LocPart::Key("body"), LocPart::Key(name)],
        msg: "Input should be a valid string".into(),
        input: v.clone(),
        ctx: None,
    }
}

/// Field `str` wajib.
pub fn field_str(obj: &Object, name: &'static str) -> Result<PyStr, ErrorItem> {
    match get(obj, name) {
        None => Err(missing(obj, name)),
        Some(PyValue::Str(s)) => Ok(s.clone()),
        Some(v) => Err(string_type(name, v)),
    }
}

/// Field `Optional[str] = None`. `Ok(None)` = tidak dikirim (`exclude_unset`), `Ok(Some(None))` = `null`.
pub fn field_opt_str(obj: &Object, name: &'static str) -> Result<Option<Option<PyStr>>, ErrorItem> {
    match get(obj, name) {
        None => Ok(None),
        Some(PyValue::Null) => Ok(Some(None)),
        Some(PyValue::Str(s)) => Ok(Some(Some(s.clone()))),
        Some(v) => Err(string_type(name, v)),
    }
}

/// Field enum string (mis. `UserRole`), nilai harus persis salah satu `allowed`.
pub fn field_enum(obj: &Object, name: &'static str, allowed: &[&'static str]) -> Result<&'static str, ErrorItem> {
    let v = get(obj, name).ok_or_else(|| missing(obj, name))?;
    if let PyValue::Str(s) = v {
        if let Some(hit) = allowed.iter().find(|a| !s.lone_surrogate && **a == s.text) {
            return Ok(hit);
        }
    }
    let quoted: Vec<String> = allowed.iter().map(|a| format!("'{a}'")).collect();
    let expected = match quoted.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    };
    Err(ErrorItem {
        kind: "enum",
        loc: vec![LocPart::Key("body"), LocPart::Key(name)],
        msg: format!("Input should be {expected}"),
        input: v.clone(),
        ctx: Some(vec![("expected", PyValue::Str(PyStr::new(expected)))]),
    })
}

/// Pesan error crate `uuid` versi yang dipakai pydantic-core 2.13 (`InvalidUuid::into_err`).
/// Versi crate di workspace ini memformat pesan berbeda, jadi klasifikasinya ditiru di sini.
fn pydantic_uuid_error(input: &str) -> String {
    let (uuid_str, offset, simple) = if input.len() >= 2 && input.starts_with('{') && input.ends_with('}') {
        (&input[1..input.len() - 1], 1, false)
    } else if let Some(rest) = input.strip_prefix("urn:uuid:") {
        (rest, "urn:uuid:".len(), false)
    } else {
        (input, 0, true)
    };
    let mut hyphens = 0usize;
    let mut bounds = [0usize; 4];
    for (index, ch) in uuid_str.char_indices() {
        if !ch.is_ascii() || (ch != '-' && !ch.is_ascii_hexdigit()) {
            return format!("invalid character: found `{ch}` at {}", index + offset + 1);
        }
        if ch == '-' {
            if hyphens < 4 {
                bounds[hyphens] = index;
            }
            hyphens += 1;
        }
    }
    if hyphens == 0 && simple {
        return format!("invalid length: expected length 32 for simple format, found {}", input.len());
    }
    if hyphens != 4 {
        return format!("invalid group count: expected 5, found {}", hyphens + 1);
    }
    const STARTS: [usize; 5] = [0, 9, 14, 19, 24];
    const LENS: [usize; 5] = [8, 4, 4, 4, 12];
    for i in 0..4 {
        if bounds[i] != STARTS[i + 1] - 1 {
            return format!("invalid group length in group {i}: expected {}, found {}", LENS[i], bounds[i] - STARTS[i]);
        }
    }
    format!("invalid group length in group 4: expected 12, found {}", input.len() - STARTS[4])
}

/// Parameter path `uuid.UUID` (pydantic-core memakai crate `uuid` untuk parse).
pub fn path_uuid(raw: &str, name: &'static str) -> Result<Uuid, ErrorItem> {
    Uuid::parse_str(raw).map_err(|_| {
        let err = pydantic_uuid_error(raw);
        ErrorItem {
            kind: "uuid_parsing",
            loc: vec![LocPart::Key("path"), LocPart::Key(name)],
            msg: format!("Input should be a valid UUID, {err}"),
            input: PyValue::Str(PyStr::new(raw)),
            ctx: Some(vec![("error", PyValue::Str(PyStr::new(err)))]),
        }
    })
}

/// Batas panjang string → int pydantic-core (sama dengan batas digit Python).
const INT_MAX_STR_LEN: usize = 4300;

/// Angka bulat bertanda dari teks, gaya pydantic-core `str_as_int`. `i128` jenuh: nilai yang
/// lebih besar dari itu hanya dibandingkan dengan batas `ge`/`le` kecil, jadi cukup.
fn parse_int_text(s: &str) -> Option<i128> {
    let (neg, rest) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    if rest.is_empty() || rest.starts_with('_') || rest.ends_with('_') || rest.contains("__") {
        return None;
    }
    let mut v: i128 = 0;
    for b in rest.bytes() {
        match b {
            b'_' => continue,
            b'0'..=b'9' => v = v.saturating_mul(10).saturating_add((b - b'0') as i128),
            _ => return None,
        }
    }
    Some(if neg { -v } else { v })
}

/// `"5.00"` → `"5"`: bagian pecahan tidak kosong dan seluruhnya `0`.
fn strip_decimal_zeros(s: &str) -> Option<&str> {
    let (int_part, frac) = s.split_once('.')?;
    (!frac.is_empty() && frac.bytes().all(|b| b == b'0')).then_some(int_part)
}

fn query_err(kind: &'static str, name: &'static str, msg: String, raw: &str, ctx: Option<(&'static str, i64)>) -> ErrorItem {
    ErrorItem {
        kind,
        loc: vec![LocPart::Key("query"), LocPart::Key(name)],
        msg,
        input: PyValue::Str(PyStr::new(raw)),
        ctx: ctx.map(|(k, v)| vec![(k, PyValue::Int(v.to_string()))]),
    }
}

/// Parameter query `int = Query(default, ge=..., le=...)`. `raw` = nilai terakhir dengan nama itu.
pub fn query_int(raw: Option<&str>, name: &'static str, default: i64, ge: i64, le: Option<i64>) -> Result<i64, ErrorItem> {
    let Some(raw) = raw else { return Ok(default) };
    let s = raw.trim(); // pydantic-core memakai str::trim Rust (whitespace Unicode)
    if s.len() > INT_MAX_STR_LEN {
        return Err(query_err(
            "int_parsing_size",
            name,
            "Unable to parse input string as an integer, exceeded maximum size".into(),
            raw,
            None,
        ));
    }
    let v = parse_int_text(s).or_else(|| strip_decimal_zeros(s).and_then(parse_int_text)).ok_or_else(|| {
        query_err("int_parsing", name, "Input should be a valid integer, unable to parse string as an integer".into(), raw, None)
    })?;
    if v < ge as i128 {
        return Err(query_err(
            "greater_than_equal",
            name,
            format!("Input should be greater than or equal to {ge}"),
            raw,
            Some(("ge", ge)),
        ));
    }
    if let Some(le) = le {
        if v > le as i128 {
            return Err(query_err("less_than_equal", name, format!("Input should be less than or equal to {le}"), raw, Some(("le", le))));
        }
    }
    Ok(v as i64)
}

/// Nilai terakhir parameter query `name` (QueryParams Starlette: key dobel → yang terakhir).
pub fn query_last(query: Option<&str>, name: &str) -> Option<String> {
    kioku_common::pycompat::parse_qsl(query.unwrap_or("")).into_iter().filter(|(k, _)| k == name).last().map(|(_, v)| v)
}
