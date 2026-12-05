//! Tiruan persis perilaku Python 3.11 yang ikut menentukan hasil pipeline.
//!
//! Setiap fungsi di sini diuji terhadap `parity/oracle/oracle.json`, yang dihasilkan
//! oleh Python asli (`parity/oracle/gen_oracle.py`). Jangan "memperbaiki" perilakunya:
//! tujuannya sama dengan Python, termasuk keanehannya.

use chrono::{DateTime, NaiveDate, Timelike, Utc};
use std::collections::HashMap;

/// `round(x, 2)` Python: dibulatkan dari nilai biner yang TEPAT, setengah-ke-genap.
pub fn round2(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    // Ekspansi desimal TEPAT dari nilai biner (f64 punya paling banyak 1074 digit pecahan).
    let exact = format!("{:.1100}", x.abs());
    let (int_part, frac) = exact.split_once('.').expect("selalu ada titik desimal");
    let (keep, rest) = frac.split_at(2);
    let last_even = (keep.as_bytes()[1] - b'0') % 2 == 0;
    let round_up = match rest.as_bytes()[0] {
        b'6'..=b'9' => true,
        b'5' => rest[1..].bytes().any(|b| b != b'0') || !last_even,
        _ => false,
    };
    let mut digits: Vec<u8> = int_part.bytes().chain(keep.bytes()).map(|b| b - b'0').collect();
    if round_up {
        let mut i = digits.len();
        loop {
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
                if i == 0 {
                    digits.insert(0, 1);
                    break;
                }
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let n = digits.len();
    let as_str = |d: &[u8]| d.iter().map(|v| (v + b'0') as char).collect::<String>();
    let value: f64 = format!("{}.{}", as_str(&digits[..n - 2]), as_str(&digits[n - 2..])).parse().expect("desimal valid");
    if x.is_sign_negative() { -value } else { value }
}

/// `date.fromisoformat(s)` Python 3.11 (implementasi C): panjang 7, 8, atau 10 byte;
/// YYYY-MM-DD, YYYYMMDD, YYYY-Www[-D], YYYYWww[D]. `None` = ValueError.
pub fn fromisoformat(s: &str) -> Option<NaiveDate> {
    // Meniru parse_isoformat_date() di Modules/_datetimemodule.c: panjang dihitung dalam
    // byte UTF-8, digit hanya ASCII, dan sisa string SETELAH tanggal tidak diperiksa.
    let b = s.as_bytes();
    if !matches!(b.len(), 7 | 8 | 10) {
        return None;
    }
    let digits = |pos: usize, n: usize| -> Option<i32> {
        let chunk = b.get(pos..pos + n)?;
        chunk.iter().try_fold(0i32, |acc, c| c.is_ascii_digit().then(|| acc * 10 + i32::from(c - b'0')))
    };
    let year = digits(0, 4)?;
    let mut p = 4;
    let sep = b.get(p) == Some(&b'-');
    if sep {
        p += 1;
    }
    let date = if b.get(p) == Some(&b'W') {
        p += 1;
        let week = digits(p, 2)?;
        p += 2;
        let day = if p < b.len() {
            if sep {
                if b[p] != b'-' {
                    return None;
                }
                p += 1;
            }
            digits(p, 1)?
        } else {
            1
        };
        if !(1..=7).contains(&day) {
            return None;
        }
        let weekday = chrono::Weekday::try_from(u8::try_from(day - 1).ok()?).ok()?;
        NaiveDate::from_isoywd_opt(year, u32::try_from(week).ok()?, weekday)?
    } else {
        let month = digits(p, 2)?;
        p += 2;
        if sep {
            if b.get(p) != Some(&b'-') {
                return None;
            }
            p += 1;
        }
        let day = digits(p, 2)?;
        NaiveDate::from_ymd_opt(year, u32::try_from(month).ok()?, u32::try_from(day).ok()?)?
    };
    // MINYEAR..MAXYEAR datetime Python
    (1..=9999).contains(&chrono::Datelike::year(&date)).then_some(date)
}

/// Karakter yang `str.isspace()` Python anggap spasi (bidi WS/B/S atau kategori Zs).
fn py_isspace(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{d}'
            | '\u{1c}'..='\u{20}'
            | '\u{85}'
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

/// `str.strip()` Python tanpa argumen (himpunan spasi `str.isspace`, termasuk \x1c-\x1f).
pub fn py_strip(s: &str) -> &str {
    s.trim_matches(py_isspace)
}

/// `html.escape(s)` Python (quote=True): `&` dulu, lalu `<`, `>`, `"`, `'` → `&#x27;`.
pub fn py_html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(c),
        }
    }
    out
}

/// Kesalahan `str.format` yang mungkin muncul dari template prompt.
#[derive(Debug, PartialEq, Eq)]
pub enum FormatError {
    /// nama field tidak ada di kwargs (Python: KeyError)
    KeyError(String),
    /// field posisi `{}` (Python: IndexError)
    IndexError,
    /// kurung kurawal tunggal yang tidak berpasangan (Python: ValueError)
    ValueError,
}

/// `template.format(**kwargs)` Python, terbatas pada `{nama}`, `{{` dan `}}`
/// (template prompt Kioku tidak memakai format spec atau konversi).
pub fn py_format(template: &str, kwargs: &HashMap<&str, &str>) -> Result<String, FormatError> {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '{' => {
                let mut name = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some('{') | None => return Err(FormatError::ValueError),
                        Some(ch) => name.push(ch),
                    }
                }
                if name.is_empty() || name.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(FormatError::IndexError);
                }
                if name.contains(['!', ':', '.', '[']) {
                    // konversi/format spec/akses atribut: tidak dipakai template Kioku
                    return Err(FormatError::ValueError);
                }
                out.push_str(kwargs.get(name.as_str()).ok_or(FormatError::KeyError(name.clone()))?);
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '}' => return Err(FormatError::ValueError),
            other => out.push(other),
        }
    }
    Ok(out)
}

/// Isi file seperti `Path.read_text()` Python: akhir baris `\r\n` dan `\r` jadi `\n`.
pub fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// `urllib.parse.unquote` (dipakai uvicorn untuk path): urutan `%XX` di-decode sebagai UTF-8
/// dengan `errors="replace"`; `%` yang tidak diikuti dua digit hex dibiarkan.
pub fn py_unquote(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut pending: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                pending.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        if !pending.is_empty() {
            out.push_str(&String::from_utf8_lossy(&pending));
            pending.clear();
        }
        // salin satu karakter utuh (bisa multi-byte)
        let ch_len = s[i..].chars().next().map(char::len_utf8).unwrap_or(1);
        out.push_str(&s[i..i + ch_len]);
        i += ch_len;
    }
    out.push_str(&String::from_utf8_lossy(&pending));
    out
}

/// `urllib.parse.parse_qsl(qs, keep_blank_values=True)` (QueryParams Starlette): pisah di `&`,
/// lewati bagian kosong, `+` jadi spasi, lalu `unquote` nama & nilai.
pub fn parse_qsl(qs: &str) -> Vec<(String, String)> {
    qs.split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (k, v) = part.split_once('=').unwrap_or((part, ""));
            (py_unquote(&k.replace('+', " ")), py_unquote(&v.replace('+', " ")))
        })
        .collect()
}

/// `urllib.parse.quote(s, safe)`: UTF-8, byte di luar `A-Za-z0-9_.-~` dan `safe` jadi `%XX` (hex besar).
pub fn py_quote(s: &str, safe: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) || (b.is_ascii() && safe.as_bytes().contains(&b)) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `urllib.parse.urlencode(pairs)` (default `quote_via=quote_plus`, `safe=""`): spasi → `+`.
pub fn py_urlencode(pairs: &[(&str, &str)]) -> String {
    let plus = |s: &str| py_quote(s, " ").replace(' ', "+");
    pairs.iter().map(|(k, v)| format!("{}={}", plus(k), plus(v))).collect::<Vec<_>>().join("&")
}

/// Datetime ber-timezone UTC seperti serializer JSON Pydantic 2: `2026-12-03T04:05:12.858123Z`,
/// bagian mikrodetik hanya muncul kalau bukan 0 (selalu 6 digit).
pub fn py_isoformat_utc(dt: DateTime<Utc>) -> String {
    let micros = dt.nanosecond() / 1000 % 1_000_000;
    let base = dt.format("%Y-%m-%dT%H:%M:%S");
    if micros == 0 { format!("{base}Z") } else { format!("{base}.{micros:06}Z") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn oracle() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        serde_json::from_str(&std::fs::read_to_string(path).expect("oracle.json")).unwrap()
    }

    fn cases(key: &str) -> Vec<Value> {
        oracle()[key].as_array().unwrap().clone()
    }

    #[test]
    fn quote_and_urlencode_match_python() {
        // literal dari Python 3.11 (`quote(..., safe=":/%#?=@[]!$&'()*+,;")`, `urlencode`)
        let safe = ":/%#?=@[]!$&'()*+,;";
        assert_eq!(
            py_quote("http://x.test/profile?calendar=error é 日 %41 ~\"<>{}|^`", safe),
            "http://x.test/profile?calendar=error%20%C3%A9%20%E6%97%A5%20%41%20~%22%3C%3E%7B%7D%7C%5E%60"
        );
        assert_eq!(py_urlencode(&[("a b", "c&d=e+f/é~"), ("x", "")]), "a+b=c%26d%3De%2Bf%2F%C3%A9~&x=");
    }

    #[test]
    fn round2_matches_python() {
        for c in cases("round2") {
            let x: f64 = c[0].as_str().unwrap().parse().unwrap();
            let want: f64 = c[1].as_str().unwrap().parse().unwrap();
            assert_eq!(round2(x).to_bits(), want.to_bits(), "round({x:?}, 2)");
        }
    }

    #[test]
    fn fromisoformat_matches_python() {
        for c in cases("fromisoformat") {
            let s = c[0].as_str().unwrap();
            let want = c[1].as_str().map(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap());
            assert_eq!(fromisoformat(s), want, "date.fromisoformat({s:?})");
        }
    }

    #[test]
    fn strip_matches_python() {
        for c in cases("strip") {
            let s = c[0].as_str().unwrap();
            assert_eq!(py_strip(s), c[1].as_str().unwrap(), "{s:?}.strip()");
        }
    }

    #[test]
    fn format_matches_python() {
        let o = oracle();
        let kw: HashMap<&str, &str> = o["format_kwargs"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str().unwrap()))
            .collect();
        for c in o["format"].as_array().unwrap() {
            let t = c[0].as_str().unwrap();
            let got = py_format(t, &kw);
            match &c[1] {
                Value::String(want) => assert_eq!(got.as_deref(), Ok(want.as_str()), "{t:?}.format()"),
                Value::Object(e) => {
                    let kind = match got {
                        Err(FormatError::KeyError(_)) => "KeyError",
                        Err(FormatError::IndexError) => "IndexError",
                        Err(FormatError::ValueError) => "ValueError",
                        Ok(ref s) => panic!("{t:?}.format() should fail, got {s:?}"),
                    };
                    assert_eq!(kind, e["error"].as_str().unwrap(), "{t:?}.format()");
                }
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn unquote_matches_python() {
        for c in oracle()["url"]["unquote"].as_array().unwrap() {
            assert_eq!(py_unquote(c[0].as_str().unwrap()), c[1].as_str().unwrap(), "unquote({})", c[0]);
        }
    }

    #[test]
    fn parse_qsl_matches_python() {
        for c in oracle()["url"]["parse_qsl"].as_array().unwrap() {
            let want: Vec<(String, String)> = c[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_str().unwrap().to_string()))
                .collect();
            assert_eq!(parse_qsl(c[0].as_str().unwrap()), want, "parse_qsl({})", c[0]);
        }
    }

    #[test]
    fn isoformat_matches_pydantic() {
        use chrono::TimeZone;
        for c in cases("isoformat") {
            let p: Vec<u32> = c[0].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u32).collect();
            let dt = Utc.with_ymd_and_hms(p[0] as i32, p[1], p[2], p[3], p[4], p[5]).unwrap()
                + chrono::Duration::microseconds(p[6] as i64);
            assert_eq!(py_isoformat_utc(dt), c[1].as_str().unwrap());
        }
    }

    #[test]
    fn newlines_match_python_read_text() {
        for c in cases("read_text_newlines") {
            assert_eq!(normalize_newlines(c[0].as_str().unwrap()), c[1].as_str().unwrap());
        }
    }
}

/// `str.isalnum()` untuk satu karakter: kategori umum huruf (L*) atau angka (Nd/Nl/No). Beda dari
/// `char::is_alphanumeric` Rust, yang ikut menghitung tanda gabung (properti Alphabetic, mis. tanda
/// vokal Devanagari) — Python tidak.
pub fn py_isalnum(c: char) -> bool {
    use unicode_general_category::{get_general_category, GeneralCategory as G};
    matches!(
        get_general_category(c),
        G::UppercaseLetter
            | G::LowercaseLetter
            | G::TitlecaseLetter
            | G::ModifierLetter
            | G::OtherLetter
            | G::DecimalNumber
            | G::LetterNumber
            | G::OtherNumber
    )
}

#[cfg(test)]
mod isalnum_tests {
    use super::py_isalnum;

    #[test]
    fn letters_digits_only() {
        for c in ['a', 'Z', 'é', '日', '٣', '²', 'Ⅻ'] {
            assert!(py_isalnum(c), "{c}");
        }
        for c in [' ', '_', '-', '/', ':', '\u{94d}', '\u{93f}'] {
            assert!(!py_isalnum(c), "{c:?}");
        }
    }
}
