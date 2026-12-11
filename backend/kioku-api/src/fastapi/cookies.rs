//! `request.cookies` Starlette 0.46: header `Cookie` pertama (latin-1) → `cookie_parser` →
//! `http.cookies._unquote` (CPython 3.11). Nama yang sama muncul dua kali: yang terakhir menang.

use http::{header, HeaderMap};
use kioku_common::pycompat::py_strip;

/// `http.cookies._unquote`: hanya nilai yang diapit kutip ganda yang di-decode; `\ooo` (oktal,
/// digit pertama 0–3) → karakter itu, `\x` → `x` (selain baris baru, seperti regex `.`).
fn unquote(val: &str) -> String {
    let chars: Vec<char> = val.chars().collect();
    if chars.len() < 2 || chars[0] != '"' || chars[chars.len() - 1] != '"' {
        return val.to_string();
    }
    let inner = &chars[1..chars.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut i = 0;
    while i < inner.len() {
        if inner[i] == '\\' && i + 1 < inner.len() {
            let oct = |c: char| c.to_digit(8);
            if let (Some(a), Some(b), Some(c)) = (
                inner.get(i + 1).copied().filter(|c| ('0'..='3').contains(c)).and_then(oct),
                inner.get(i + 2).copied().and_then(oct),
                inner.get(i + 3).copied().and_then(oct),
            ) {
                out.push(char::from_u32(a * 64 + b * 8 + c).expect("≤ 0o377"));
                i += 4;
                continue;
            }
            if inner[i + 1] != '\n' {
                out.push(inner[i + 1]);
                i += 2;
                continue;
            }
        }
        out.push(inner[i]);
        i += 1;
    }
    out
}

/// `cookie_parser(cookie_string)`.
pub fn parse(cookie_string: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for chunk in cookie_string.split(';') {
        let (key, val) = chunk.split_once('=').unwrap_or(("", chunk));
        let (key, val) = (py_strip(key), py_strip(val));
        if !key.is_empty() || !val.is_empty() {
            let val = unquote(val);
            match out.iter_mut().find(|(k, _)| k == key) {
                Some(slot) => slot.1 = val,
                None => out.push((key.to_string(), val)),
            }
        }
    }
    out
}

/// `request.cookies.get(name)`.
pub fn get(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw: String = headers.get(header::COOKIE)?.as_bytes().iter().map(|&b| b as char).collect();
    if raw.is_empty() {
        return None;
    }
    parse(&raw).into_iter().find(|(k, _)| k == name).map(|(_, v)| v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(h: &str) -> Vec<(String, String)> {
        parse(h)
    }

    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    /// Literal dari Starlette 0.46.2 + Python 3.11.
    #[test]
    fn matches_starlette_cookie_parser() {
        assert_eq!(d("access_token=abc"), pairs(&[("access_token", "abc")]));
        assert_eq!(d(r#" a=1; access_token="x\073y\"z" ; b"#), pairs(&[("a", "1"), ("access_token", "x;y\"z"), ("", "b")]));
        assert_eq!(d("access_token=1; access_token=2"), pairs(&[("access_token", "2")]));
        assert_eq!(d("=v; k"), pairs(&[("", "k")]));
        assert_eq!(d(r#"access_token="""#), pairs(&[("access_token", "")]));
        assert_eq!(d(r#"access_token="a"#), pairs(&[("access_token", "\"a")]));
        assert_eq!(d("x=\u{a0}v\u{a0}"), pairs(&[("x", "v")]));
        assert_eq!(d(r#"access_token="\477\q\\""#), pairs(&[("access_token", "477q\\")]));
        assert_eq!(d(r#"access_token="\0123""#), pairs(&[("access_token", "\n3")]));
    }
}
