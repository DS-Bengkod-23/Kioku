//! `await request.form()` Starlette 0.46 (python-multipart) untuk parameter `File(...)` FastAPI.
//! File di-spool ke file sementara (tidak dimuat ke RAM, seperti `SpooledTemporaryFile`), field
//! teks dibatasi 1024 KB. Error parser yang dilaporkan Starlette (`MultiPartException`) jadi 400
//! dengan pesannya sendiri; error lain jadi 400 "There was an error parsing the body".

use axum::body::Body;
use futures_util::StreamExt;
use http::{header, HeaderMap, StatusCode};
use kioku_common::pycompat::parse_qsl;
use tokio::io::AsyncWriteExt;

use super::error::{ApiError, BODY_PARSE_DETAIL};

/// Batas Starlette `Request.form()`: `max_files`, `max_fields`, `max_part_size`.
const MAX_FILES: usize = 1000;
const MAX_FIELDS: usize = 1000;
const MAX_PART_SIZE: usize = 1024 * 1024;

pub enum FormValue {
    File { filename: String, path: tempfile::TempPath, size: u64 },
    Text(String),
}

pub struct FormData(pub Vec<(String, FormValue)>);

impl FormData {
    /// `form.get(name)`: nilai terakhir dengan nama itu.
    pub fn get(&self, name: &str) -> Option<&FormValue> {
        self.0.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v)
    }
}

fn starlette_error(msg: impl Into<String>) -> ApiError {
    ApiError::detail(StatusCode::BAD_REQUEST, msg)
}

fn parse_error() -> ApiError {
    ApiError::detail(StatusCode::BAD_REQUEST, BODY_PARSE_DETAIL)
}

/// `_user_safe_decode`: UTF-8, kalau gagal latin-1.
fn safe_decode(b: &[u8]) -> String {
    String::from_utf8(b.to_vec()).unwrap_or_else(|_| b.iter().map(|&c| c as char).collect())
}

/// `multipart.parse_options_header` (python-multipart): tanpa `;` → nilai di-lowercase; dengan
/// parameter → `email.message.Message.get_params()`: nilai utama apa adanya, nama parameter
/// di-lowercase, nilai di-unquote, parameter RFC 2231 (`filename*=UTF-8''...`) di-decode dan
/// diletakkan setelah parameter biasa (jadi menang atas `filename=` biasa).
fn parse_options_header(value: &str) -> (String, Vec<(String, String)>) {
    if !value.contains(';') {
        return (value.to_lowercase().trim().to_string(), vec![]);
    }
    let mut plist = parse_param_list(value).into_iter();
    let ctype = plist.next().unwrap_or_default();
    let mut regular = Vec::new();
    let mut rfc2231: Vec<(String, Vec<(Option<u32>, String, bool)>)> = Vec::new();
    for p in plist {
        let (name, val) = match p.split_once('=') {
            Some((k, v)) => (k.trim().to_string(), v.trim().to_string()),
            None => (p.trim().to_string(), String::new()),
        };
        let encoded = name.ends_with('*');
        let val = unquote(&val);
        match rfc2231_name(&name) {
            Some((base, num)) => match rfc2231.iter_mut().find(|(b, _)| *b == base) {
                Some((_, segs)) => segs.push((num, val, encoded)),
                None => rfc2231.push((base, vec![(num, val, encoded)])),
            },
            None => regular.push((name, val)),
        }
    }
    let mut opts = regular;
    for (base, mut segs) in rfc2231 {
        segs.sort_by_key(|(n, _, _)| *n);
        let extended = segs.iter().any(|(_, _, e)| *e);
        let joined: String = segs.iter().map(|(_, v, e)| if *e { percent_decode_latin1(v) } else { v.clone() }).collect();
        let value = if extended {
            let parts: Vec<&str> = joined.splitn(3, '\'').collect();
            if parts.len() == 3 { parts[2].to_string() } else { joined }
        } else {
            joined
        };
        opts.push((base, value));
    }
    for (k, v) in opts.iter_mut() {
        if k == "filename" && (v.get(1..3) == Some(":\\") || v.starts_with("\\\\")) {
            *v = v.rsplit('\\').next().unwrap_or("").to_string();
        }
    }
    (ctype, opts)
}

/// `email.message._parseparam`: pisah di `;` di luar tanda kutip; nama parameter di-lowercase.
fn parse_param_list(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    loop {
        let mut end = None;
        let mut search_from = 0;
        while let Some(off) = rest[search_from..].find(';') {
            let e = search_from + off;
            let before = &rest[..e];
            if (before.matches('"').count() - before.matches("\\\"").count()) % 2 == 1 {
                search_from = e + 1;
                continue;
            }
            end = Some(e);
            break;
        }
        let f = &rest[..end.unwrap_or(rest.len())];
        let item = match f.find('=') {
            Some(i) => format!("{}={}", f[..i].trim().to_lowercase(), f[i + 1..].trim()),
            None => f.to_string(),
        };
        out.push(item.trim().to_string());
        match end {
            Some(e) => rest = &rest[e + 1..],
            None => break,
        }
    }
    out
}

/// `rfc2231_continuation`: `nama*`, `nama*0`, `nama*0*` → (nama, nomor).
fn rfc2231_name(name: &str) -> Option<(String, Option<u32>)> {
    let (base, tail) = name.split_once('*')?;
    if base.is_empty() || !base.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let digits = tail.strip_suffix('*').unwrap_or(tail);
    if digits.is_empty() {
        return tail.is_empty().then(|| (base.to_string(), None));
    }
    digits.parse().ok().map(|n| (base.to_string(), Some(n)))
}

/// `urllib.parse.unquote(s, encoding="latin-1")`: tiap `%XX` jadi satu karakter U+00XX.
fn percent_decode_latin1(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = ((b[i + 1] as char).to_digit(16), (b[i + 2] as char).to_digit(16)) {
                out.push(char::from_u32(h * 16 + l).unwrap());
                i += 3;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// `email.utils.unquote`.
fn unquote(v: &str) -> String {
    if v.len() > 1 && v.starts_with('"') && v.ends_with('"') {
        return v[1..v.len() - 1].replace("\\\\", "\\").replace("\\\"", "\"");
    }
    if v.len() > 1 && v.starts_with('<') && v.ends_with('>') {
        return v[1..v.len() - 1].to_string();
    }
    v.to_string()
}

fn option<'a>(opts: &'a [(String, String)], name: &str) -> Option<&'a str> {
    opts.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

/// Baca form. Content-type selain multipart/urlencoded → form kosong (seperti Starlette).
pub async fn read_form(headers: &HeaderMap, body: Body) -> Result<FormData, ApiError> {
    let ct: String = headers.get(header::CONTENT_TYPE).map(|v| v.as_bytes().iter().map(|&b| b as char).collect()).unwrap_or_default();
    let (ctype, opts) = if ct.is_empty() { (String::new(), vec![]) } else { parse_options_header(&ct) };
    match ctype.as_str() {
        "multipart/form-data" => {
            let boundary = option(&opts, "boundary").ok_or_else(|| starlette_error("Missing boundary in multipart."))?;
            multipart(body, boundary.to_string()).await
        }
        "application/x-www-form-urlencoded" => {
            let bytes = axum::body::to_bytes(body, usize::MAX).await.map_err(|_| parse_error())?;
            let text = safe_decode(&bytes);
            Ok(FormData(parse_qsl(&text).into_iter().map(|(k, v)| (k, FormValue::Text(v))).collect()))
        }
        _ => Ok(FormData(vec![])),
    }
}

/// python-multipart tidak menganggap stream yang berhenti di tengah sebagai error: bagian yang
/// belum selesai dibuang begitu saja, bagian yang sudah lengkap tetap dipakai.
fn incomplete(e: &multer::Error) -> bool {
    matches!(e, multer::Error::IncompleteStream | multer::Error::IncompleteFieldData { .. } | multer::Error::IncompleteHeaders)
}

async fn multipart(body: Body, boundary: String) -> Result<FormData, ApiError> {
    let mut stream = body.into_data_stream();
    // python-multipart menolak apa pun sebelum boundary pertama (preamble), multer tidak.
    // Boundary pertama harus diikuti CRLF ("Did not find CR/LF at end of boundary"), atau `--`
    // (boundary penutup langsung = form kosong).
    let base = format!("--{boundary}").into_bytes();
    let need = base.len() + 2;
    let mut head: Vec<u8> = Vec::new();
    while head.len() < need {
        match stream.next().await {
            Some(Ok(chunk)) => head.extend_from_slice(&chunk),
            Some(Err(_)) => return Err(parse_error()),
            None => break,
        }
    }
    let n = head.len().min(base.len());
    if head[..n] != base[..n] {
        return Err(parse_error());
    }
    if head.len() < need {
        return Ok(FormData(vec![])); // berhenti sebelum boundary pertama selesai
    }
    match &head[base.len()..need] {
        b"\r\n" => {}
        b"--" => return Ok(FormData(vec![])),
        _ => return Err(parse_error()),
    }
    let first = futures_util::stream::once(async move { Ok::<_, std::io::Error>(bytes::Bytes::from(head)) });
    let rest = stream.map(|r| r.map_err(|e| std::io::Error::other(e.to_string())));
    let mut mp = multer::Multipart::new(first.chain(rest), boundary);
    let (mut files, mut fields) = (0usize, 0usize);
    let mut out = Vec::new();
    loop {
        let mut field = match mp.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) if incomplete(&e) => break,
            Err(_) => return Err(parse_error()),
        };
        let disposition: String = field
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .map(|v| v.as_bytes().iter().map(|&b| b as char).collect())
            .unwrap_or_default();
        let (_, opts) = if disposition.is_empty() { (String::new(), vec![]) } else { parse_options_header(&disposition) };
        let name = option(&opts, "name")
            .map(|n| safe_decode(&n.chars().map(|c| c as u8).collect::<Vec<_>>()))
            .ok_or_else(|| starlette_error("The Content-Disposition header field \"name\" must be provided."))?;
        if let Some(filename) = option(&opts, "filename") {
            files += 1;
            if files > MAX_FILES {
                return Err(starlette_error(format!("Too many files. Maximum number of files is {MAX_FILES}.")));
            }
            let filename = safe_decode(&filename.chars().map(|c| c as u8).collect::<Vec<_>>());
            let tmp = tempfile::NamedTempFile::new().map_err(|e| ApiError::internal(e.to_string()))?;
            let (std_file, path) = tmp.into_parts();
            let mut f = tokio::fs::File::from_std(std_file);
            let mut size = 0u64;
            loop {
                match field.chunk().await {
                    Ok(Some(chunk)) => {
                        size += chunk.len() as u64;
                        f.write_all(&chunk).await.map_err(|e| ApiError::internal(e.to_string()))?;
                    }
                    Ok(None) => break,
                    Err(e) if incomplete(&e) => return Ok(FormData(out)),
                    Err(_) => return Err(parse_error()),
                }
            }
            f.flush().await.map_err(|e| ApiError::internal(e.to_string()))?;
            out.push((name, FormValue::File { filename, path, size }));
        } else {
            fields += 1;
            if fields > MAX_FIELDS {
                return Err(starlette_error(format!("Too many fields. Maximum number of fields is {MAX_FIELDS}.")));
            }
            let mut data = Vec::new();
            loop {
                match field.chunk().await {
                    Ok(Some(chunk)) => {
                        if data.len() + chunk.len() > MAX_PART_SIZE {
                            return Err(starlette_error(format!("Part exceeded maximum size of {}KB.", MAX_PART_SIZE / 1024)));
                        }
                        data.extend_from_slice(&chunk);
                    }
                    Ok(None) => break,
                    Err(e) if incomplete(&e) => return Ok(FormData(out)),
                    Err(_) => return Err(parse_error()),
                }
            }
            out.push((name, FormValue::Text(safe_decode(&data))));
        }
    }
    Ok(FormData(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_header_like_python_multipart() {
        assert_eq!(parse_options_header("Multipart/Form-Data").0, "multipart/form-data");
        let (ct, o) = parse_options_header(r#"multipart/form-data; boundary="a;b""#);
        assert_eq!((ct.as_str(), option(&o, "boundary")), ("multipart/form-data", Some("a;b")));
        let (_, o) = parse_options_header(r#"form-data; name="file"; filename="C:\\x\\a.png""#);
        assert_eq!(option(&o, "filename"), Some("a.png"));
        let (_, o) = parse_options_header("multipart/form-data; Boundary=xYz");
        assert_eq!(option(&o, "boundary"), Some("xYz"));
        let (_, o) = parse_options_header("form-data; name=\"file\"; filename=\"x.png\"; filename*=UTF-8''f%C3%B6.png");
        let f = option(&o, "filename").unwrap();
        assert_eq!(safe_decode(&f.chars().map(|c| c as u8).collect::<Vec<_>>()), "f\u{f6}.png");
    }
}
