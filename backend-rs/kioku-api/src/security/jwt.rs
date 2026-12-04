//! JWT HS256 persis python-jose 3.5 (`jwt.encode` / `jwt.decode(..., algorithms=["HS256"])`).
//! Tidak memakai crate `jsonwebtoken`: urutan header, padding base64 yang longgar, dan aturan
//! klaim jose (`int()` pada exp/nbf/iat, `aud` ditolak tanpa audience, dsb.) harus sama.

use hmac::{Hmac, Mac};
use kioku_common::pycompat::py_strip;
use kioku_common::pyjson::{dumps, loads_str, PyStr, PyValue};
use sha2::Sha256;
use uuid::Uuid;

use super::b64::{padded_urlsafe_b64decode, urlsafe_b64encode_nopad};

pub type Claims = Vec<(PyStr, PyValue)>;

#[derive(Debug, PartialEq)]
pub enum JwtError {
    /// `JWTError` (termasuk `JWTClaimsError`) → 401/400 di pemanggil.
    Invalid,
    /// `ExpiredSignatureError` (subkelas JWTError; pemanggil memperlakukannya sama dengan Invalid).
    Expired,
    /// Exception lain (TypeError/OverflowError dari `int()`) → 500.
    Fatal,
}

/// Header jose: `json.dumps({"typ": "JWT", "alg": alg}, sort_keys=True)`.
const HEADER: &[u8] = br#"{"alg":"HS256","typ":"JWT"}"#;

fn hmac_sha256(secret: &str, msg: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC menerima kunci berapa pun panjangnya");
    mac.update(msg);
    mac.finalize().into_bytes().to_vec()
}

/// Klaim berurutan seperti dict Python yang di-encode jose. Nilai harus ASCII (jose memakai
/// `ensure_ascii=True`; klaim Kioku hanya UUID, purpose, dan angka).
pub fn encode_hs256(claims: &[(&str, PyValue)], secret: &str) -> String {
    let payload = PyValue::Dict(claims.iter().map(|(k, v)| (PyStr::new(*k), v.clone())).collect());
    let payload = dumps(&payload).expect("klaim JWT selalu bisa di-dump");
    let signing_input = format!("{}.{}", urlsafe_b64encode_nopad(HEADER), urlsafe_b64encode_nopad(payload.as_bytes()));
    let sig = hmac_sha256(secret, signing_input.as_bytes());
    format!("{signing_input}.{}", urlsafe_b64encode_nopad(&sig))
}

/// `create_access_token({"sub": str(user_id)})` di `services/auth.py`.
pub fn access_token(sub: Uuid, secret: &str, expire_minutes: i64, now: i64) -> String {
    encode_hs256(
        &[("sub", PyValue::Str(PyStr::new(sub.to_string()))), ("exp", PyValue::Int((now + expire_minutes * 60).to_string()))],
        secret,
    )
}

/// `password_fingerprint`: 16 hex pertama SHA-256 hash password. Token reset membawanya (klaim
/// `pwd`), jadi token gugur begitu password berganti — link reset benar-benar sekali pakai.
pub fn password_fingerprint(password_hash: &str) -> String {
    use sha2::Digest;
    let digest = Sha256::digest(password_hash.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// `create_password_reset_token(user_id, password_hash)` di `services/auth.py`.
pub fn password_reset_token(sub: Uuid, password_hash: &str, secret: &str, expire_minutes: i64, now: i64) -> String {
    encode_hs256(
        &[
            ("sub", PyValue::Str(PyStr::new(sub.to_string()))),
            ("purpose", PyValue::Str(PyStr::new("password_reset"))),
            ("pwd", PyValue::Str(PyStr::new(password_fingerprint(password_hash)))),
            ("exp", PyValue::Int((now + expire_minutes * 60).to_string())),
        ],
        secret,
    )
}

/// `create_email_verification_token(user_id, email, password_hash)` di `services/auth.py`: klaim
/// `email` = alamat yang dibuktikan, `pwd` = sidik jari hash password ("" kalau tanpa password).
pub fn email_verify_token(
    sub: Uuid,
    email: &str,
    password_hash: Option<&str>,
    secret: &str,
    expire_minutes: i64,
    now: i64,
) -> String {
    let pwd = password_hash.filter(|h| !h.is_empty()).map(password_fingerprint).unwrap_or_default();
    encode_hs256(
        &[
            ("sub", PyValue::Str(PyStr::new(sub.to_string()))),
            ("purpose", PyValue::Str(PyStr::new("email_verify"))),
            ("email", PyValue::Str(PyStr::new(email))),
            ("pwd", PyValue::Str(PyStr::new(pwd))),
            ("exp", PyValue::Int((now + expire_minutes * 60).to_string())),
        ],
        secret,
    )
}

/// `json.loads(bytes.decode("utf-8"))` dan harus objek.
fn json_object(raw: &[u8]) -> Option<Claims> {
    let text = std::str::from_utf8(raw).ok()?;
    match loads_str(text).ok()? {
        PyValue::Dict(items) => Some(items),
        _ => None,
    }
}

fn get<'a>(claims: &'a Claims, name: &str) -> Option<&'a PyValue> {
    claims.iter().find(|(k, _)| !k.lone_surrogate && k.text == name).map(|(_, v)| v)
}

enum IntErr {
    Value,
    Fatal,
}

/// `int(x)` Python untuk nilai klaim. Hasil jenuh di batas i128 (cukup untuk dibandingkan dengan waktu).
fn py_int(v: &PyValue) -> Result<i128, IntErr> {
    match v {
        PyValue::Bool(b) => Ok(*b as i128),
        PyValue::Int(d) => Ok(parse_digits(d).ok_or(IntErr::Value)?),
        PyValue::Float(f) if f.is_nan() => Err(IntErr::Value),
        PyValue::Float(f) if f.is_infinite() => Err(IntErr::Fatal), // OverflowError
        PyValue::Float(f) => Ok(f.trunc() as i128),
        PyValue::Str(s) => parse_digits(py_strip(&s.text)).ok_or(IntErr::Value),
        _ => Err(IntErr::Fatal), // TypeError
    }
}

/// Teks bilangan bulat gaya `int(str)`: tanda opsional, digit ASCII, `_` tunggal di antara digit.
fn parse_digits(s: &str) -> Option<i128> {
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
            b'_' => {}
            b'0'..=b'9' => v = v.saturating_mul(10).saturating_add((b - b'0') as i128),
            _ => return None,
        }
    }
    Some(if neg { -v } else { v })
}

fn int_claim(claims: &Claims, name: &str) -> Result<Option<i128>, JwtError> {
    match get(claims, name) {
        None => Ok(None),
        Some(v) => match py_int(v) {
            Ok(i) => Ok(Some(i)),
            Err(IntErr::Value) => Err(JwtError::Invalid),
            Err(IntErr::Fatal) => Err(JwtError::Fatal),
        },
    }
}

/// `jwt.decode(token, secret, algorithms=["HS256"])` python-jose, `now` = detik epoch.
pub fn decode_hs256(token: &str, secret: &str, now: i64) -> Result<Claims, JwtError> {
    let raw = token.as_bytes();
    // jws._load: rsplit(".", 1) lalu split(".", 1)
    let dot = raw.iter().rposition(|&b| b == b'.').ok_or(JwtError::Invalid)?;
    let (signing_input, crypto) = (&raw[..dot], &raw[dot + 1..]);
    let first = signing_input.iter().position(|&b| b == b'.').ok_or(JwtError::Invalid)?;
    let (header_seg, claims_seg) = (&signing_input[..first], &signing_input[first + 1..]);
    let header = json_object(&padded_urlsafe_b64decode(header_seg).ok_or(JwtError::Invalid)?).ok_or(JwtError::Invalid)?;
    let payload = padded_urlsafe_b64decode(claims_seg).ok_or(JwtError::Invalid)?;
    let signature = padded_urlsafe_b64decode(crypto).ok_or(JwtError::Invalid)?;

    match get(&header, "alg") {
        Some(PyValue::Str(a)) if !a.lone_surrogate && a.text == "HS256" => {}
        _ => return Err(JwtError::Invalid), // alg kosong / tidak diizinkan
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC menerima kunci berapa pun panjangnya");
    mac.update(signing_input);
    mac.verify_slice(&signature).map_err(|_| JwtError::Invalid)?;

    let claims = json_object(&payload).ok_or(JwtError::Invalid)?;
    // _validate_claims, urutan sama dengan jose: iat, nbf, exp, aud, iss, sub, jti, at_hash
    int_claim(&claims, "iat")?;
    if let Some(nbf) = int_claim(&claims, "nbf")? {
        if nbf > now as i128 {
            return Err(JwtError::Invalid);
        }
    }
    if let Some(exp) = int_claim(&claims, "exp")? {
        if exp < now as i128 {
            return Err(JwtError::Expired);
        }
    }
    if get(&claims, "aud").is_some() {
        return Err(JwtError::Invalid); // ada `aud` tapi decode tanpa audience
    }
    for name in ["sub", "jti"] {
        if matches!(get(&claims, name), Some(v) if !matches!(v, PyValue::Str(_))) {
            return Err(JwtError::Invalid);
        }
    }
    if get(&claims, "at_hash").is_some() {
        return Err(JwtError::Invalid); // tidak ada access_token pembanding
    }
    Ok(claims)
}

fn str_claim<'a>(claims: &'a Claims, name: &str) -> Option<&'a str> {
    match get(claims, name) {
        Some(PyValue::Str(s)) if !s.lone_surrogate => Some(&s.text),
        _ => None,
    }
}

/// Subjek access token (`_decode_user_token`): wajib `sub` UUID dan **tidak** boleh punya `purpose`
/// (token reset password / state Calendar bukan access token).
pub fn access_subject(claims: &Claims) -> Option<Uuid> {
    if get(claims, "purpose").is_some() {
        return None;
    }
    Uuid::parse_str(str_claim(claims, "sub")?).ok()
}

/// Subjek + sidik jari token reset password (`decode_password_reset_token`).
pub fn reset_subject(claims: &Claims) -> Option<(Uuid, String)> {
    if str_claim(claims, "purpose") != Some("password_reset") {
        return None;
    }
    let fingerprint = str_claim(claims, "pwd")?.to_string();
    Some((Uuid::parse_str(str_claim(claims, "sub")?).ok()?, fingerprint))
}

/// (user, email yang dibuktikan, sidik jari password) token verifikasi email
/// (`decode_email_verification_token`).
pub fn verify_subject(claims: &Claims) -> Option<(Uuid, String, String)> {
    if str_claim(claims, "purpose") != Some("email_verify") {
        return None;
    }
    let email = str_claim(claims, "email")?.to_string();
    let fingerprint = str_claim(claims, "pwd")?.to_string();
    Some((Uuid::parse_str(str_claim(claims, "sub")?).ok()?, email, fingerprint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn oracle() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        serde_json::from_str(&std::fs::read_to_string(path).expect("oracle.json")).unwrap()
    }

    fn now() -> i64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
    }

    #[test]
    fn jwt_encode_matches_jose() {
        let o = oracle();
        let secret = o["jwt"]["secret"].as_str().unwrap();
        for c in o["jwt"]["encode"].as_array().unwrap() {
            let sub = Uuid::parse_str(c["sub"].as_str().unwrap()).unwrap();
            let exp = c["exp"].as_i64().unwrap();
            // expire_minutes 0 → exp = now
            let got = match c["kind"].as_str().unwrap() {
                "access" => access_token(sub, secret, 0, exp),
                _ => password_reset_token(sub, c["password_hash"].as_str().unwrap(), secret, 0, exp),
            };
            assert_eq!(got, c["token"].as_str().unwrap(), "{}", c["kind"]);
        }
    }

    #[test]
    fn jwt_decode_matches_jose() {
        let o = oracle();
        let secret = o["jwt"]["secret"].as_str().unwrap();
        for c in o["jwt"]["decode"].as_array().unwrap() {
            let token = c["token"].as_str().unwrap();
            let got = match decode_hs256(token, secret, now()) {
                Ok(_) => "ok",
                Err(JwtError::Expired) => "expired",
                Err(JwtError::Invalid) => "invalid",
                Err(JwtError::Fatal) => "fatal",
            };
            assert_eq!(got, c["result"].as_str().unwrap(), "decode({token:?}) {:?}", c.get("exc"));
        }
    }

    #[test]
    fn fingerprint_matches_python() {
        for c in oracle()["jwt"]["fingerprints"].as_array().unwrap() {
            assert_eq!(password_fingerprint(c[0].as_str().unwrap()), c[1].as_str().unwrap());
        }
    }

    #[test]
    fn purpose_claim_is_not_an_access_token() {
        let id = Uuid::new_v4();
        let reset = password_reset_token(id, "$2b$hash", "s", 30, now());
        let claims = decode_hs256(&reset, "s", now()).unwrap();
        assert_eq!(access_subject(&claims), None);
        assert_eq!(reset_subject(&claims), Some((id, password_fingerprint("$2b$hash"))));

        let access = access_token(id, "s", 30, now());
        let claims = decode_hs256(&access, "s", now()).unwrap();
        assert_eq!(access_subject(&claims), Some(id));
        assert_eq!(reset_subject(&claims), None);
        assert_eq!(verify_subject(&claims), None);
    }

    #[test]
    fn email_verify_token_roundtrip() {
        let id = Uuid::new_v4();
        let tok = email_verify_token(id, "a@x.com", Some("$2b$h"), "s", 30, now());
        let claims = decode_hs256(&tok, "s", now()).unwrap();
        assert_eq!(verify_subject(&claims), Some((id, "a@x.com".to_string(), password_fingerprint("$2b$h"))));
        assert_eq!(access_subject(&claims), None, "token verifikasi bukan access token");
        assert_eq!(reset_subject(&claims), None);
        let keys: Vec<&str> = claims.iter().map(|(k, _)| k.text.as_str()).collect();
        assert_eq!(keys, ["sub", "purpose", "email", "pwd", "exp"]);

        let no_pw = email_verify_token(id, "a@x.com", None, "s", 30, now());
        let claims = decode_hs256(&no_pw, "s", now()).unwrap();
        assert_eq!(verify_subject(&claims).unwrap().2, "");
    }
}
