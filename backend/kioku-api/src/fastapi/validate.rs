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

// ---------------------------------------------------------------------------------------------
// Tahap 4: tipe body/query baru. Semantik lax pydantic-core 2.46.4 (lihat `validators/datetime.rs`,
// `validators/date.rs`, `input/datetime.rs` di repo pydantic tag v2.13.4); parser tanggal/waktu memakai
// crate `speedate` versi yang sama dengan pydantic-core, jadi hasil parse & pesan error identik.
// Diuji terhadap `oracle.json` → `fastapi_validation_t4`.

use chrono::{DateTime as ChronoDateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use speedate::{
    Date as SDate, DateConfig, DateTime as SDateTime, DateTimeConfig, MicrosecondsPrecisionOverflowBehavior, TimeConfig,
};
use strum::EnumMessage;

/// Datetime hasil validasi Pydantic: waktu lokal + offset (`None` = naif, tanpa tzinfo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PyDateTime {
    pub local: NaiveDateTime,
    /// Offset UTC dalam detik.
    pub offset: Option<i32>,
}

impl PyDateTime {
    /// Instan UTC saat disimpan ke kolom `timestamptz`. Naif = UTC (zona sesi Postgres Kioku).
    pub fn utc(&self) -> ChronoDateTime<Utc> {
        (self.local - Duration::seconds(self.offset.unwrap_or(0) as i64)).and_utc()
    }

    /// `datetime.isoformat()` Python.
    pub fn isoformat(&self) -> String {
        let mut s = self.local.format("%Y-%m-%dT%H:%M:%S").to_string();
        let micros = self.local.and_utc().timestamp_subsec_micros();
        if micros != 0 {
            s.push_str(&format!(".{micros:06}"));
        }
        if let Some(off) = self.offset {
            let sign = if off < 0 { '-' } else { '+' };
            let a = off.unsigned_abs();
            s.push_str(&format!("{sign}{:02}:{:02}", a / 3600, a / 60 % 60));
            if a % 60 != 0 {
                s.push_str(&format!(":{:02}", a % 60));
            }
        }
        s
    }
}

/// Kegagalan validasi satu nilai, sebelum diberi `loc`.
#[derive(Clone, Debug)]
pub struct Fail {
    kind: &'static str,
    msg: String,
    ctx: Option<Vec<(&'static str, PyValue)>>,
    /// Untuk item list: indeks + nilai item (loc & input menunjuk item, bukan list).
    item: Option<(usize, PyValue)>,
}

impl Fail {
    fn new(kind: &'static str, msg: impl Into<String>) -> Self {
        Fail { kind, msg: msg.into(), ctx: None, item: None }
    }

    fn with_error(kind: &'static str, prefix: &str, error: &str) -> Self {
        Fail {
            kind,
            msg: format!("{prefix}, {error}"),
            ctx: Some(vec![("error", PyValue::Str(PyStr::new(error)))]),
            item: None,
        }
    }

    pub fn at(self, mut loc: Vec<LocPart>, input: &PyValue) -> ErrorItem {
        let input = match self.item {
            Some((i, v)) => {
                loc.push(LocPart::Index(i));
                v
            }
            None => input.clone(),
        };
        ErrorItem { kind: self.kind, loc, msg: self.msg, input, ctx: self.ctx }
    }
}

fn doc(e: &speedate::ParseError) -> &'static str {
    e.get_documentation().unwrap_or_default()
}

fn from_speedate(dt: &SDateTime) -> Option<PyDateTime> {
    let date = NaiveDate::from_ymd_opt(dt.date.year as i32, dt.date.month as u32, dt.date.day as u32)?;
    let local = date.and_hms_micro_opt(dt.time.hour as u32, dt.time.minute as u32, dt.time.second as u32, dt.time.microsecond)?;
    Some(PyDateTime { local, offset: dt.time.tz_offset })
}

fn sdate(d: &SDate) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(d.year as i32, d.month as u32, d.day as u32)
}

/// Sumber angka JSON: `PyValue::Int` (teks digit) → i64 bila muat, selain itu float (seperti `extract::<i64>()`
/// gagal lalu `extract::<f64>()` di pydantic-core).
enum Num {
    Int(i64),
    Float(f64),
}

fn number(v: &PyValue) -> Option<Num> {
    match v {
        PyValue::Int(t) => Some(t.parse::<i64>().map(Num::Int).unwrap_or_else(|_| Num::Float(t.parse::<f64>().unwrap_or(f64::INFINITY)))),
        PyValue::Float(f) => Some(Num::Float(*f)),
        _ => None,
    }
}

const DT_PARSING: &str = "Input should be a valid datetime";
fn datetime_type() -> Fail {
    Fail::new("datetime_type", DT_PARSING)
}

/// `validate_datetime` (input_python.rs) tanpa fallback tanggal: `Err(true)` = error parsing (boleh
/// di-fallback), `Err(false)` = error tipe.
fn validate_datetime_raw(v: &PyValue, overflow: MicrosecondsPrecisionOverflowBehavior) -> Result<PyDateTime, (Fail, bool)> {
    let cfg = DateTimeConfig {
        time_config: TimeConfig { microseconds_precision_overflow_behavior: overflow, unix_timestamp_offset: Some(0) },
        timestamp_unit: Default::default(),
    };
    let num_cfg = DateTimeConfig {
        time_config: TimeConfig { unix_timestamp_offset: Some(0), ..Default::default() },
        timestamp_unit: Default::default(),
    };
    let parsed = match v {
        PyValue::Str(s) => SDateTime::parse_bytes_with_config(s.text.as_bytes(), &cfg),
        PyValue::Bool(_) => return Err((datetime_type(), false)),
        _ => match number(v) {
            Some(Num::Int(i)) => SDateTime::from_timestamp_with_config(i, 0, &num_cfg),
            Some(Num::Float(f)) if f.is_nan() => {
                return Err((Fail::with_error("datetime_parsing", DT_PARSING, "NaN values not permitted"), true))
            }
            Some(Num::Float(f)) => SDateTime::from_float_with_config(f, &num_cfg),
            None => return Err((datetime_type(), false)),
        },
    };
    match parsed {
        Ok(dt) => from_speedate(&dt).ok_or_else(|| (Fail::with_error("datetime_parsing", DT_PARSING, "invalid datetime"), true)),
        Err(e) => Err((Fail::with_error("datetime_parsing", DT_PARSING, doc(&e)), true)),
    }
}

/// `validate_date` (input_python.rs): hanya str yang di-parse; selain itu error tipe.
fn validate_date_raw(v: &PyValue) -> Result<NaiveDate, (Fail, bool)> {
    let date_type = || Fail::new("date_type", "Input should be a valid date");
    let PyValue::Str(s) = v else { return Err((date_type(), false)) };
    match SDate::parse_bytes_with_config(s.text.as_bytes(), &DateConfig::default()) {
        Ok(d) => sdate(&d).ok_or_else(|| (date_type(), false)),
        Err(e) => Err((Fail::with_error("date_parsing", "Input should be a valid date in the format YYYY-MM-DD", doc(&e)), true)),
    }
}

/// Field/parameter `datetime` (lax): gagal parse → coba sebagai tanggal (jam 00:00, naif).
pub fn parse_datetime(v: &PyValue) -> Result<PyDateTime, Fail> {
    let (err, _) = match validate_datetime_raw(v, MicrosecondsPrecisionOverflowBehavior::Truncate) {
        Ok(dt) => return Ok(dt),
        Err(e) => e,
    };
    match validate_date_raw(v) {
        Ok(d) => Ok(PyDateTime { local: d.and_hms_opt(0, 0, 0).unwrap(), offset: None }),
        Err((mut f, true)) => {
            f.kind = "datetime_from_date_parsing";
            f.msg = f.msg.replacen("Input should be a valid date in the format YYYY-MM-DD", "Input should be a valid datetime or date", 1);
            Err(f)
        }
        Err((_, false)) => Err(err),
    }
}

/// Field/parameter `date` (lax): gagal parse → coba sebagai datetime yang jamnya tepat nol.
pub fn parse_date(v: &PyValue) -> Result<NaiveDate, Fail> {
    let (err, _) = match validate_date_raw(v) {
        Ok(d) => return Ok(d),
        Err(e) => e,
    };
    match validate_datetime_raw(v, MicrosecondsPrecisionOverflowBehavior::Truncate) {
        Ok(dt) if dt.local.time() == chrono::NaiveTime::MIN => Ok(dt.local.date()),
        Ok(_) => Err(Fail::new("date_from_datetime_inexact", "Datetimes provided to dates should have zero time - e.g. be exact dates")),
        Err((mut f, true)) => {
            f.kind = "date_from_datetime_parsing";
            f.msg = f.msg.replacen(DT_PARSING, "Input should be a valid date or datetime", 1);
            Err(f)
        }
        Err((_, false)) => Err(err),
    }
}

/// `int` lax untuk input JSON (bool → 0/1, float bulat → int, string angka).
pub fn parse_int(v: &PyValue) -> Result<i64, Fail> {
    let int_type = || Fail::new("int_type", "Input should be a valid integer");
    match v {
        PyValue::Bool(b) => Ok(*b as i64),
        PyValue::Int(t) => Ok(t.parse::<i128>().map(|x| x.clamp(i64::MIN as i128, i64::MAX as i128) as i64).unwrap_or(i64::MAX)),
        PyValue::Float(f) if !f.is_finite() => Err(Fail::new("finite_number", "Input should be a finite number")),
        PyValue::Float(f) if f.fract() != 0.0 => {
            Err(Fail::new("int_from_float", "Input should be a valid integer, got a number with a fractional part"))
        }
        PyValue::Float(f) => Ok(*f as i64),
        PyValue::Str(s) => {
            let t = s.text.trim();
            if t.len() > INT_MAX_STR_LEN {
                return Err(Fail::new("int_parsing_size", "Unable to parse input string as an integer, exceeded maximum size"));
            }
            parse_int_text(t)
                .or_else(|| strip_decimal_zeros(t).and_then(parse_int_text))
                .map(|x| x.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
                .ok_or_else(|| Fail::new("int_parsing", "Input should be a valid integer, unable to parse string as an integer"))
        }
        _ => Err(int_type()),
    }
}

/// Batas `Field(ge=...)`, dicek setelah tipe valid.
pub fn check_ge(n: i64, ge: i64) -> Result<i64, Fail> {
    if n < ge {
        let mut f = Fail::new("greater_than_equal", format!("Input should be greater than or equal to {ge}"));
        f.ctx = Some(vec![("ge", PyValue::Int(ge.to_string()))]);
        return Err(f);
    }
    Ok(n)
}

/// `bool` lax.
pub fn parse_bool(v: &PyValue) -> Result<bool, Fail> {
    let parsing = || Fail::new("bool_parsing", "Input should be a valid boolean, unable to interpret input");
    match v {
        PyValue::Bool(b) => Ok(*b),
        PyValue::Int(t) => match t.as_str() {
            "0" => Ok(false),
            "1" => Ok(true),
            _ => Err(parsing()),
        },
        PyValue::Float(f) if *f == 0.0 => Ok(false),
        PyValue::Float(f) if *f == 1.0 => Ok(true),
        PyValue::Float(_) => Err(parsing()),
        PyValue::Str(s) => match s.text.to_lowercase().as_str() {
            "0" | "off" | "f" | "false" | "n" | "no" => Ok(false),
            "1" | "on" | "t" | "true" | "y" | "yes" => Ok(true),
            _ => Err(parsing()),
        },
        _ => Err(Fail::new("bool_type", "Input should be a valid boolean")),
    }
}

/// `str`.
pub fn parse_str(v: &PyValue) -> Result<PyStr, Fail> {
    match v {
        PyValue::Str(s) => Ok(s.clone()),
        _ => Err(Fail::new("string_type", "Input should be a valid string")),
    }
}

/// `List[str]`: hanya list JSON; item salah tipe dilaporkan per indeks.
pub fn parse_str_list(v: &PyValue) -> Result<Vec<PyStr>, Fail> {
    let PyValue::List(items) = v else { return Err(Fail::new("list_type", "Input should be a valid list")) };
    items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            parse_str(it).map_err(|mut f| {
                f.item = Some((i, it.clone()));
                f
            })
        })
        .collect()
}

/// `UUID` di body.
pub fn parse_uuid(v: &PyValue) -> Result<Uuid, Fail> {
    let PyValue::Str(s) = v else {
        return Err(Fail::new("uuid_type", "UUID input should be a string, bytes or UUID object"));
    };
    Uuid::parse_str(&s.text).map_err(|_| Fail::with_error("uuid_parsing", "Input should be a valid UUID", &pydantic_uuid_error(&s.text)))
}

fn expected_list(allowed: &[&str]) -> String {
    let quoted: Vec<String> = allowed.iter().map(|a| format!("'{a}'")).collect();
    match quoted.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

fn choice(v: &PyValue, allowed: &[&'static str], kind: &'static str) -> Result<&'static str, Fail> {
    if let PyValue::Str(s) = v {
        if let Some(hit) = allowed.iter().find(|a| !s.lone_surrogate && **a == s.text) {
            return Ok(hit);
        }
    }
    let expected = expected_list(allowed);
    let mut f = Fail::new(kind, format!("Input should be {expected}"));
    f.ctx = Some(vec![("expected", PyValue::Str(PyStr::new(expected)))]);
    Err(f)
}

/// Enum string (`str, enum.Enum`).
pub fn parse_enum(v: &PyValue, allowed: &[&'static str]) -> Result<&'static str, Fail> {
    choice(v, allowed, "enum")
}

/// `Literal[...]` string.
pub fn parse_literal(v: &PyValue, allowed: &[&'static str]) -> Result<&'static str, Fail> {
    choice(v, allowed, "literal_error")
}

fn body_loc(name: &'static str) -> Vec<LocPart> {
    vec![LocPart::Key("body"), LocPart::Key(name)]
}

/// Field wajib dengan validator `parse` (null diteruskan ke `parse` → error tipe).
pub fn req<T>(obj: &Object, name: &'static str, parse: impl Fn(&PyValue) -> Result<T, Fail>) -> Result<T, ErrorItem> {
    let v = get(obj, name).ok_or_else(|| missing(obj, name))?;
    parse(v).map_err(|f| f.at(body_loc(name), v))
}

/// Field wajib dengan default (mis. `duration_minutes: int = 60`): tidak dikirim → `default`.
pub fn with_default<T>(obj: &Object, name: &'static str, default: T, parse: impl Fn(&PyValue) -> Result<T, Fail>) -> Result<T, ErrorItem> {
    match get(obj, name) {
        None => Ok(default),
        Some(v) => parse(v).map_err(|f| f.at(body_loc(name), v)),
    }
}

/// Field `Optional[T] = None`. `Ok(None)` = tidak dikirim, `Ok(Some(None))` = `null`.
pub fn opt<T>(obj: &Object, name: &'static str, parse: impl Fn(&PyValue) -> Result<T, Fail>) -> Result<Option<Option<T>>, ErrorItem> {
    match get(obj, name) {
        None => Ok(None),
        Some(PyValue::Null) => Ok(Some(None)),
        Some(v) => parse(v).map(|x| Some(Some(x))).map_err(|f| f.at(body_loc(name), v)),
    }
}

/// Parameter query opsional dengan validator (nilai query selalu string; kosong tetap divalidasi).
pub fn query_opt<T>(raw: Option<&str>, name: &'static str, parse: impl Fn(&PyValue) -> Result<T, Fail>) -> Result<Option<T>, ErrorItem> {
    let Some(raw) = raw else { return Ok(None) };
    let v = PyValue::Str(PyStr::new(raw));
    parse(&v).map(Some).map_err(|f| f.at(vec![LocPart::Key("query"), LocPart::Key(name)], &v))
}

/// `field_validator` yang melempar `ValueError(msg)`: Pydantic melapor `value_error`, ctx `{"error": {}}`
/// (exception di-`jsonable_encoder` jadi objek kosong).
pub fn value_error(name: &'static str, input: &PyValue, msg: &str) -> ErrorItem {
    ErrorItem {
        kind: "value_error",
        loc: body_loc(name),
        msg: format!("Value error, {msg}"),
        input: input.clone(),
        ctx: Some(vec![("error", PyValue::Dict(vec![]))]),
    }
}

/// Nilai mentah field (untuk validator tambahan setelah tipe lolos).
pub fn raw_field<'a>(obj: &'a Object, name: &str) -> Option<&'a PyValue> {
    get(obj, name)
}

fn str_item(loc: Vec<LocPart>, v: &PyValue) -> Result<PyStr, ErrorItem> {
    match v {
        PyValue::Str(s) => Ok(s.clone()),
        other => Err(ErrorItem { kind: "string_type", loc, msg: "Input should be a valid string".into(), input: other.clone(), ctx: None }),
    }
}

/// Field `Optional[list[str]] = None`. Beda dengan `parse_str_list`: SEMUA item yang bukan str
/// dilaporkan, seperti pydantic-core (validator list mengumpulkan error per item).
pub fn opt_str_list_all(obj: &Object, name: &'static str) -> Result<Option<Option<Vec<PyStr>>>, Vec<ErrorItem>> {
    let v = match get(obj, name) {
        None => return Ok(None),
        Some(PyValue::Null) => return Ok(Some(None)),
        Some(v) => v,
    };
    let PyValue::List(items) = v else {
        return Err(vec![Fail::new("list_type", "Input should be a valid list").at(body_loc(name), v)]);
    };
    let (ok, errs): (Vec<_>, Vec<_>) = items
        .iter()
        .enumerate()
        .map(|(i, it)| str_item(vec![LocPart::Key("body"), LocPart::Key(name), LocPart::Index(i)], it))
        .partition(Result::is_ok);
    if errs.is_empty() {
        Ok(Some(Some(ok.into_iter().map(Result::unwrap).collect())))
    } else {
        Err(errs.into_iter().map(|e| e.unwrap_err()).collect())
    }
}

/// Field wajib `dict[str, str] = Field(min_length=1)`. Kunci JSON selalu str; nilai yang bukan str
/// dilaporkan semua (loc = kuncinya); panjang dicek setelah item valid ("after validation").
pub fn req_str_dict_nonempty(obj: &Object, name: &'static str) -> Result<Vec<(PyStr, PyStr)>, Vec<ErrorItem>> {
    let v = get(obj, name).ok_or_else(|| vec![missing(obj, name)])?;
    let PyValue::Dict(items) = v else {
        return Err(vec![Fail::new("dict_type", "Input should be a valid dictionary").at(body_loc(name), v)]);
    };
    let mut out = Vec::with_capacity(items.len());
    let mut errs = Vec::new();
    for (k, val) in items {
        match str_item(vec![LocPart::Key("body"), LocPart::Key(name), LocPart::Text(k.clone())], val) {
            Ok(s) => out.push((k.clone(), s)),
            Err(e) => errs.push(e),
        }
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    if out.is_empty() {
        let mut f = Fail::new("too_short", "Dictionary should have at least 1 item after validation, not 0");
        f.ctx = Some(vec![
            ("field_type", PyValue::Str(PyStr::new("Dictionary"))),
            ("min_length", PyValue::Int("1".into())),
            ("actual_length", PyValue::Int("0".into())),
        ]);
        return Err(vec![f.at(body_loc(name), v)]);
    }
    Ok(out)
}
