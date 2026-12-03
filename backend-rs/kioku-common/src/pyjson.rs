//! `json.loads(bytes)` dan `json.dumps` persis seperti CPython 3.11 (`json` + `_json.c`).
//!
//! Dipakai untuk meniru FastAPI: body request di-decode dengan `json.loads` (pesan & posisi
//! error-nya masuk ke body 422), dan respons ditulis dengan `json.dumps(ensure_ascii=False,
//! allow_nan=False, separators=(",", ":"))`. serde_json tidak bisa dipakai di sini karena
//! menerima/menolak input yang berbeda, pesan error-nya lain, dan tidak membedakan `1` dari `1.0`.

/// String Python. Lone surrogate (bisa muncul dari `"\ud800"` atau UTF-8 `surrogatepass`)
/// disimpan sebagai U+FFFD dengan tanda, karena Rust `String` tidak bisa memuatnya; Python
/// sendiri gagal (500) begitu string seperti itu di-encode ke UTF-8 (DB, respons).
#[derive(Clone, Debug, PartialEq)]
pub struct PyStr {
    pub text: String,
    pub lone_surrogate: bool,
}

impl PyStr {
    pub fn new(text: impl Into<String>) -> Self {
        PyStr { text: text.into(), lone_surrogate: false }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PyValue {
    Null,
    Bool(bool),
    /// Digit desimal kanonik (`str(int)`), tanpa batas ukuran seperti int Python.
    Int(String),
    Float(f64),
    Str(PyStr),
    List(Vec<PyValue>),
    /// Urutan sisip dict Python; key dobel = nilai terakhir di posisi pertama.
    Dict(Vec<(PyStr, PyValue)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum LoadError {
    /// `json.JSONDecodeError(msg, doc, pos)`; `pos` = indeks karakter (bukan byte).
    Json { msg: String, pos: usize },
    /// Error lain yang di FastAPI berakhir 500 (UnicodeDecodeError, batas digit int, nesting).
    Fatal(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum DumpError {
    /// `ValueError("Out of range float values are not JSON compliant")`.
    NonFiniteFloat,
    /// `UnicodeEncodeError` saat hasil dumps di-encode ke UTF-8.
    LoneSurrogate,
}

/// Batas digit konversi str → int Python 3.11 (`sys.get_int_max_str_digits()`).
const INT_MAX_STR_DIGITS: usize = 4300;
/// Kedalaman nesting maksimum. Python berhenti dengan RecursionError di sekitar batas rekursi
/// interpreter (1000 dikurangi kedalaman stack saat itu); nilai persisnya tidak bisa ditiru, jadi
/// dipilih angka di bawahnya yang tetap jauh di atas JSON wajar.
const MAX_DEPTH: usize = 900;

pub fn loads(bytes: &[u8]) -> Result<PyValue, LoadError> {
    let s = decode(bytes)?;
    scan_document(&s)
}

/// `json.loads(str)`: tanpa deteksi encoding, dan BOM di awal ditolak.
pub fn loads_str(text: &str) -> Result<PyValue, LoadError> {
    if text.starts_with('\u{FEFF}') {
        return Err(json_err("Unexpected UTF-8 BOM (decode using utf-8-sig)", 0));
    }
    let s: Vec<u32> = text.chars().map(|c| c as u32).collect();
    scan_document(&s)
}

fn scan_document(s: &[u32]) -> Result<PyValue, LoadError> {
    let mut sc = Scanner { s, depth: 0 };
    let start = skip_ws(s, 0);
    let (value, end) = match sc.scan_once(start) {
        Ok(v) => v,
        Err(ScanErr::Stop(pos)) => return Err(json_err("Expecting value", pos)),
        Err(ScanErr::Load(e)) => return Err(e),
    };
    let end = skip_ws(s, end);
    if end != s.len() {
        return Err(json_err("Extra data", end));
    }
    Ok(value)
}

fn json_err(msg: &str, pos: usize) -> LoadError {
    LoadError::Json { msg: msg.to_string(), pos }
}

fn fatal(msg: &str) -> LoadError {
    LoadError::Fatal(msg.to_string())
}

// ---------------------------------------------------------------- decode bytes → code point

enum Enc {
    Utf8,
    Utf8Sig,
    Utf16Bom,
    Utf16Le,
    Utf16Be,
    Utf32Bom,
    Utf32Le,
    Utf32Be,
}

/// `json.detect_encoding`.
fn detect_encoding(b: &[u8]) -> Enc {
    if b.starts_with(&[0, 0, 0xFE, 0xFF]) || b.starts_with(&[0xFF, 0xFE, 0, 0]) {
        return Enc::Utf32Bom;
    }
    if b.starts_with(&[0xFE, 0xFF]) || b.starts_with(&[0xFF, 0xFE]) {
        return Enc::Utf16Bom;
    }
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Enc::Utf8Sig;
    }
    if b.len() >= 4 {
        if b[0] == 0 {
            return if b[1] != 0 { Enc::Utf16Be } else { Enc::Utf32Be };
        }
        if b[1] == 0 {
            return if b[2] != 0 || b[3] != 0 { Enc::Utf16Le } else { Enc::Utf32Le };
        }
    } else if b.len() == 2 {
        if b[0] == 0 {
            return Enc::Utf16Be;
        }
        if b[1] == 0 {
            return Enc::Utf16Le;
        }
    }
    Enc::Utf8
}

/// `bytes.decode(detect_encoding(b), "surrogatepass")`.
fn decode(b: &[u8]) -> Result<Vec<u32>, LoadError> {
    match detect_encoding(b) {
        Enc::Utf8 => utf8_surrogatepass(b),
        Enc::Utf8Sig => utf8_surrogatepass(&b[3..]),
        Enc::Utf16Bom => utf16(&b[2..], b[0] == 0xFE),
        Enc::Utf16Le => utf16(b, false),
        Enc::Utf16Be => utf16(b, true),
        Enc::Utf32Bom => utf32(&b[4..], b[0] == 0),
        Enc::Utf32Le => utf32(b, false),
        Enc::Utf32Be => utf32(b, true),
    }
}

fn utf8_surrogatepass(b: &[u8]) -> Result<Vec<u32>, LoadError> {
    let bad = || fatal("UnicodeDecodeError");
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c0 = b[i] as u32;
        let (len, min, init) = match c0 {
            0x00..=0x7F => (1, 0, c0),
            0xC2..=0xDF => (2, 0x80, c0 & 0x1F),
            0xE0..=0xEF => (3, 0x800, c0 & 0x0F),
            0xF0..=0xF4 => (4, 0x10000, c0 & 0x07),
            _ => return Err(bad()),
        };
        if i + len > b.len() {
            return Err(bad());
        }
        let mut cp = init;
        for k in 1..len {
            let c = b[i + k] as u32;
            if c & 0xC0 != 0x80 {
                return Err(bad());
            }
            cp = (cp << 6) | (c & 0x3F);
        }
        if cp < min || cp > 0x10FFFF {
            return Err(bad());
        }
        out.push(cp);
        i += len;
    }
    Ok(out)
}

fn utf16(b: &[u8], be: bool) -> Result<Vec<u32>, LoadError> {
    if b.len() % 2 != 0 {
        return Err(fatal("UnicodeDecodeError"));
    }
    let units: Vec<u32> = b
        .chunks(2)
        .map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) } as u32)
        .collect();
    let mut out = Vec::with_capacity(units.len());
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        if (0xD800..0xDC00).contains(&u) && i + 1 < units.len() && (0xDC00..0xE000).contains(&units[i + 1]) {
            out.push(0x10000 + ((u - 0xD800) << 10) + (units[i + 1] - 0xDC00));
            i += 2;
        } else {
            out.push(u);
            i += 1;
        }
    }
    Ok(out)
}

fn utf32(b: &[u8], be: bool) -> Result<Vec<u32>, LoadError> {
    if b.len() % 4 != 0 {
        return Err(fatal("UnicodeDecodeError"));
    }
    b.chunks(4)
        .map(|c| {
            let v = if be { u32::from_be_bytes([c[0], c[1], c[2], c[3]]) } else { u32::from_le_bytes([c[0], c[1], c[2], c[3]]) };
            if v > 0x10FFFF { Err(fatal("UnicodeDecodeError")) } else { Ok(v) }
        })
        .collect()
}

// ---------------------------------------------------------------- scanner (_json.c)

enum ScanErr {
    /// `StopIteration(idx)` → di level atas jadi "Expecting value" di posisi ini.
    Stop(usize),
    Load(LoadError),
}

impl From<LoadError> for ScanErr {
    fn from(e: LoadError) -> Self {
        ScanErr::Load(e)
    }
}

fn is_ws(c: u32) -> bool {
    matches!(c, 0x20 | 0x09 | 0x0A | 0x0D)
}

fn skip_ws(s: &[u32], mut i: usize) -> usize {
    while i < s.len() && is_ws(s[i]) {
        i += 1;
    }
    i
}

fn is_digit(c: u32) -> bool {
    (b'0' as u32..=b'9' as u32).contains(&c)
}

fn hex_val(c: u32) -> Option<u32> {
    char::from_u32(c).and_then(|ch| ch.to_digit(16))
}

struct Scanner<'a> {
    s: &'a [u32],
    depth: usize,
}

impl Scanner<'_> {
    fn at(&self, i: usize) -> u32 {
        self.s[i]
    }

    fn matches_word(&self, idx: usize, word: &str) -> bool {
        let w: Vec<u32> = word.chars().map(|c| c as u32).collect();
        // _json.c: `idx + len(word) - 1 < length` lalu bandingkan karakter per karakter.
        idx + w.len() <= self.s.len() && self.s[idx..idx + w.len()] == w[..]
    }

    fn scan_once(&mut self, idx: usize) -> Result<(PyValue, usize), ScanErr> {
        if idx >= self.s.len() {
            return Err(ScanErr::Stop(idx));
        }
        let c = self.at(idx);
        match char::from_u32(c) {
            Some('"') => {
                let (st, end) = self.scanstring(idx + 1)?;
                return Ok((PyValue::Str(st), end));
            }
            Some('{') => return self.nested(idx, true),
            Some('[') => return self.nested(idx, false),
            Some('n') if self.matches_word(idx, "null") => return Ok((PyValue::Null, idx + 4)),
            Some('t') if self.matches_word(idx, "true") => return Ok((PyValue::Bool(true), idx + 4)),
            Some('f') if self.matches_word(idx, "false") => return Ok((PyValue::Bool(false), idx + 5)),
            Some('N') if self.matches_word(idx, "NaN") => return Ok((PyValue::Float(f64::NAN), idx + 3)),
            Some('I') if self.matches_word(idx, "Infinity") => return Ok((PyValue::Float(f64::INFINITY), idx + 8)),
            Some('-') if self.matches_word(idx, "-Infinity") => {
                return Ok((PyValue::Float(f64::NEG_INFINITY), idx + 9))
            }
            _ => {}
        }
        self.match_number(idx)
    }

    fn nested(&mut self, idx: usize, object: bool) -> Result<(PyValue, usize), ScanErr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(fatal("RecursionError").into());
        }
        // Stack thread (tokio: 2 MiB) tidak cukup untuk ratusan level rekursi di build debug.
        let r = stacker::maybe_grow(64 * 1024, 1024 * 1024, || {
            if object { self.parse_object(idx + 1) } else { self.parse_array(idx + 1) }
        });
        self.depth -= 1;
        r
    }

    fn match_number(&self, start: usize) -> Result<(PyValue, usize), ScanErr> {
        let s = self.s;
        let end_idx = s.len() - 1;
        let mut idx = start;
        if s[idx] == '-' as u32 {
            idx += 1;
            if idx > end_idx {
                return Err(ScanErr::Stop(start));
            }
        }
        let c = s[idx];
        if ('1' as u32..='9' as u32).contains(&c) {
            idx += 1;
            while idx <= end_idx && is_digit(s[idx]) {
                idx += 1;
            }
        } else if c == '0' as u32 {
            idx += 1;
        } else {
            return Err(ScanErr::Stop(start));
        }
        let mut is_float = false;
        if idx < end_idx && s[idx] == '.' as u32 && is_digit(s[idx + 1]) {
            is_float = true;
            idx += 2;
            while idx <= end_idx && is_digit(s[idx]) {
                idx += 1;
            }
        }
        if idx < end_idx && (s[idx] == 'e' as u32 || s[idx] == 'E' as u32) {
            let e_start = idx;
            idx += 1;
            if idx < end_idx && (s[idx] == '-' as u32 || s[idx] == '+' as u32) {
                idx += 1;
            }
            while idx <= end_idx && is_digit(s[idx]) {
                idx += 1;
            }
            if is_digit(s[idx - 1]) {
                is_float = true;
            } else {
                idx = e_start;
            }
        }
        let text: String = s[start..idx].iter().map(|&c| char::from_u32(c).unwrap()).collect();
        if is_float {
            let f: f64 = text.parse().map_err(|_| ScanErr::Load(fatal("ValueError")))?;
            return Ok((PyValue::Float(f), idx));
        }
        let (neg, digits) = match text.strip_prefix('-') {
            Some(d) => (true, d),
            None => (false, text.as_str()),
        };
        if digits.len() > INT_MAX_STR_DIGITS {
            return Err(fatal("ValueError").into());
        }
        let canon = if digits == "0" || !neg { digits.to_string() } else { format!("-{digits}") };
        Ok((PyValue::Int(canon), idx))
    }

    /// `scanstring_unicode(pystr, end, strict=True)`; `end` = indeks setelah tanda kutip pembuka.
    fn scanstring(&self, mut end: usize) -> Result<(PyStr, usize), LoadError> {
        let s = self.s;
        let len = s.len();
        let begin = end - 1;
        let mut out: Vec<u32> = Vec::new();
        loop {
            let mut next = end;
            let mut c = 0u32;
            while next < len {
                c = s[next];
                if c == '"' as u32 || c == '\\' as u32 {
                    break;
                }
                if c <= 0x1F {
                    return Err(json_err("Invalid control character at", next));
                }
                next += 1;
            }
            if next >= len || (c != '"' as u32 && c != '\\' as u32) {
                return Err(json_err("Unterminated string starting at", begin));
            }
            out.extend_from_slice(&s[end..next]);
            if c == '"' as u32 {
                return Ok((to_pystr(&out), next + 1));
            }
            // backslash
            next += 1;
            if next == len {
                return Err(json_err("Unterminated string starting at", begin));
            }
            let e = s[next];
            let ch;
            if e != 'u' as u32 {
                end = next + 1;
                ch = match char::from_u32(e) {
                    Some('"') => '"' as u32,
                    Some('\\') => '\\' as u32,
                    Some('/') => '/' as u32,
                    Some('b') => 0x08,
                    Some('f') => 0x0C,
                    Some('n') => 0x0A,
                    Some('r') => 0x0D,
                    Some('t') => 0x09,
                    _ => return Err(json_err("Invalid \\escape", end - 2)),
                };
            } else {
                next += 1;
                end = next + 4;
                if end >= len {
                    return Err(json_err("Invalid \\uXXXX escape", next - 1));
                }
                let mut cp = 0u32;
                while next < end {
                    let d = hex_val(s[next]).ok_or_else(|| json_err("Invalid \\uXXXX escape", end - 5))?;
                    cp = (cp << 4) | d;
                    next += 1;
                }
                if (0xD800..0xDC00).contains(&cp)
                    && end + 6 < len
                    && s[next] == '\\' as u32
                    && s[next + 1] == 'u' as u32
                {
                    next += 2;
                    end += 6;
                    let mut c2 = 0u32;
                    while next < end {
                        let d = hex_val(s[next]).ok_or_else(|| json_err("Invalid \\uXXXX escape", end - 5))?;
                        c2 = (c2 << 4) | d;
                        next += 1;
                    }
                    if (0xDC00..0xE000).contains(&c2) {
                        cp = 0x10000 + ((cp - 0xD800) << 10) + (c2 - 0xDC00);
                    } else {
                        end -= 6;
                    }
                }
                ch = cp;
            }
            out.push(ch);
        }
    }

    fn parse_object(&mut self, mut idx: usize) -> Result<(PyValue, usize), ScanErr> {
        let s = self.s;
        let len = s.len();
        let mut items: Vec<(PyStr, PyValue)> = Vec::new();
        idx = skip_ws(s, idx);
        if idx >= len || s[idx] != '}' as u32 {
            loop {
                if idx >= len || s[idx] != '"' as u32 {
                    return Err(json_err("Expecting property name enclosed in double quotes", idx).into());
                }
                let (key, next) = self.scanstring(idx + 1)?;
                idx = skip_ws(s, next);
                if idx >= len || s[idx] != ':' as u32 {
                    return Err(json_err("Expecting ':' delimiter", idx).into());
                }
                idx = skip_ws(s, idx + 1);
                let (val, next) = self.scan_once(idx)?;
                match items.iter_mut().find(|(k, _)| *k == key) {
                    Some(slot) => slot.1 = val,
                    None => items.push((key, val)),
                }
                idx = skip_ws(s, next);
                if idx < len && s[idx] == '}' as u32 {
                    break;
                }
                if idx >= len || s[idx] != ',' as u32 {
                    return Err(json_err("Expecting ',' delimiter", idx).into());
                }
                idx = skip_ws(s, idx + 1);
            }
        }
        Ok((PyValue::Dict(items), idx + 1))
    }

    fn parse_array(&mut self, mut idx: usize) -> Result<(PyValue, usize), ScanErr> {
        let s = self.s;
        let len = s.len();
        let mut items = Vec::new();
        idx = skip_ws(s, idx);
        if idx >= len || s[idx] != ']' as u32 {
            loop {
                let (val, next) = self.scan_once(idx)?;
                items.push(val);
                idx = skip_ws(s, next);
                if idx < len && s[idx] == ']' as u32 {
                    break;
                }
                if idx >= len || s[idx] != ',' as u32 {
                    return Err(json_err("Expecting ',' delimiter", idx).into());
                }
                idx = skip_ws(s, idx + 1);
            }
        }
        Ok((PyValue::List(items), idx + 1))
    }
}

fn to_pystr(cps: &[u32]) -> PyStr {
    let mut lone = false;
    let text = cps
        .iter()
        .map(|&c| {
            char::from_u32(c).unwrap_or_else(|| {
                lone = true;
                '\u{FFFD}'
            })
        })
        .collect();
    PyStr { text, lone_surrogate: lone }
}

// ---------------------------------------------------------------- dumps

/// `json.dumps(v, ensure_ascii=False, allow_nan=False, separators=(",", ":"))` lalu `.encode("utf-8")`.
pub fn dumps(v: &PyValue) -> Result<String, DumpError> {
    let mut out = String::new();
    dump_into(v, &mut out)?;
    Ok(out)
}

fn dump_into(v: &PyValue, out: &mut String) -> Result<(), DumpError> {
    match v {
        PyValue::Null => out.push_str("null"),
        PyValue::Bool(true) => out.push_str("true"),
        PyValue::Bool(false) => out.push_str("false"),
        PyValue::Int(d) => out.push_str(d),
        PyValue::Float(f) => {
            if !f.is_finite() {
                return Err(DumpError::NonFiniteFloat);
            }
            out.push_str(&float_repr(*f));
        }
        PyValue::Str(s) => dump_str(s, out)?,
        PyValue::List(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                dump_into(item, out)?;
            }
            out.push(']');
        }
        PyValue::Dict(items) => {
            out.push('{');
            for (i, (k, item)) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                dump_str(k, out)?;
                out.push(':');
                dump_into(item, out)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

fn dump_str(s: &PyStr, out: &mut String) -> Result<(), DumpError> {
    if s.lone_surrogate {
        return Err(DumpError::LoneSurrogate);
    }
    out.push_str(&py_json_string(&s.text));
    Ok(())
}

/// String JSON gaya `json.encoder.py_encode_basestring` (ensure_ascii=False).
pub fn py_json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `float.__repr__` Python: digit terpendek yang round-trip; notasi ilmiah kalau eksponen
/// desimal < -4 atau >= 16, mantisa minimal 2 digit eksponen (`1e-05`, `1e+16`).
pub fn float_repr(f: f64) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let sign = if f.is_sign_negative() { "-" } else { "" };
    if f == 0.0 {
        return format!("{sign}0.0");
    }
    let sci = format!("{:e}", f.abs());
    let (mant, exp) = sci.split_once('e').unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let decpt = exp.parse::<i32>().unwrap() + 1;
    let n = digits.len() as i32;
    if decpt <= -4 || decpt > 16 {
        let m = if n == 1 { digits.clone() } else { format!("{}.{}", &digits[..1], &digits[1..]) };
        let e = decpt - 1;
        format!("{sign}{m}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
    } else if decpt <= 0 {
        format!("{sign}0.{}{digits}", "0".repeat((-decpt) as usize))
    } else if decpt >= n {
        format!("{sign}{digits}{}.0", "0".repeat((decpt - n) as usize))
    } else {
        format!("{sign}{}.{}", &digits[..decpt as usize], &digits[decpt as usize..])
    }
}

/// Truthiness Python (`bool(v)`).
pub fn truthy(v: &PyValue) -> bool {
    match v {
        PyValue::Null => false,
        PyValue::Bool(b) => *b,
        PyValue::Int(d) => d != "0",
        PyValue::Float(f) => *f != 0.0,
        PyValue::Str(s) => !s.text.is_empty(),
        PyValue::List(items) => !items.is_empty(),
        PyValue::Dict(items) => !items.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use serde_json::{json, Value};

    fn oracle() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        serde_json::from_str(&std::fs::read_to_string(path).expect("oracle.json")).unwrap()
    }

    fn canon(v: &PyValue) -> Value {
        let s = |s: &PyStr| json!({"str": s.text, "sur": s.lone_surrogate});
        match v {
            PyValue::Null => Value::Null,
            PyValue::Bool(b) => json!(b),
            PyValue::Int(d) => json!({ "int": d }),
            PyValue::Float(f) => json!({ "float": float_repr(*f) }),
            PyValue::Str(x) => s(x),
            PyValue::List(items) => Value::Array(items.iter().map(canon).collect()),
            PyValue::Dict(items) => json!({"dict": items.iter().map(|(k, x)| json!([s(k), canon(x)])).collect::<Vec<_>>()}),
        }
    }

    fn input(c: &Value) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD.decode(c["in"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn loads_matches_python_oracle() {
        for c in oracle()["json_loads"].as_array().unwrap() {
            let doc = input(c);
            let shown = String::from_utf8_lossy(&doc[..doc.len().min(60)]).into_owned();
            match loads(&doc) {
                Ok(v) => assert_eq!(canon(&v), c["value"], "loads({shown:?})"),
                Err(LoadError::Json { msg, pos }) => {
                    assert_eq!(json!({"error": msg, "pos": pos}), json!({"error": c["error"], "pos": c["pos"]}), "loads({shown:?})")
                }
                Err(LoadError::Fatal(_)) => assert!(c.get("fatal").is_some(), "loads({shown:?}) fatal, python: {c}"),
            }
        }
    }

    #[test]
    fn dumps_roundtrip_matches_python() {
        for c in oracle()["json_loads"].as_array().unwrap() {
            if c.get("value").is_none() {
                continue;
            }
            let v = loads(&input(c)).unwrap();
            assert_eq!(dumps(&v).ok(), c["dumps"].as_str().map(str::to_string), "dumps({})", c["in"]);
        }
    }

    #[test]
    fn float_repr_matches_python() {
        for c in oracle()["float_repr"].as_array().unwrap() {
            let s = c.as_str().unwrap();
            assert_eq!(float_repr(s.parse().unwrap()), s);
        }
    }

    #[test]
    fn truthy_follows_python() {
        assert!(!truthy(&PyValue::Str(PyStr::new(""))));
        assert!(truthy(&PyValue::Str(PyStr::new("false"))));
        assert!(!truthy(&PyValue::Int("0".into())));
        assert!(truthy(&PyValue::Float(f64::NAN)));
        assert!(!truthy(&PyValue::Float(-0.0)));
    }
}
