//! Verifikasi ID token Google seperti google-auth 2.35 `id_token.verify_token(..., certs_url)` +
//! cek issuer `verify_oauth2_token` (dipakai `authenticate_google` di `services/auth.py`).
//!
//! Beda yang disengaja: sertifikat di-cache sesuai `Cache-Control: max-age` (Python mengambil
//! ulang tiap login), dan hanya RS256 yang didukung (google-auth juga menerima ES256/ES384, tapi
//! Google tidak pernah menerbitkannya; token ES* ditolak sebagai tidak sah).

use std::time::{Duration, Instant};

use kioku_common::pyjson::{loads_str, PyStr, PyValue};
use rsa::pkcs1v15::{Signature, VerifyingKey};
use rsa::pkcs8::DecodePublicKey;
use rsa::signature::Verifier;
use rsa::RsaPublicKey;
use sha2::Sha256;
use tokio::sync::Mutex;
use x509_cert::der::{DecodePem, Encode};
use x509_cert::Certificate;

use super::b64::padded_urlsafe_b64decode;
use super::jwt::Claims;

const ISSUERS: [&str; 2] = ["accounts.google.com", "https://accounts.google.com"];

#[derive(Debug, PartialEq)]
pub enum GoogleError {
    /// `ValueError`/`GoogleAuthError` → 400 "ID token Google tidak valid atau sudah expired".
    Invalid,
    /// Exception lain (KeyError `iss`, TypeError `iat`) → 500.
    Fatal,
}

/// Isi `certs_url`: dict `{kid: PEM}` (format Google) atau list PEM.
#[derive(Clone, Debug)]
pub enum CertSet {
    Map(Vec<(PyStr, PyValue)>),
    List(Vec<PyValue>),
}

pub struct GoogleVerifier {
    http: reqwest::Client,
    certs_url: String,
    client_id: String,
    cache: Mutex<Option<(Instant, CertSet)>>,
}

impl GoogleVerifier {
    /// `certs_timeout` = `GOOGLE_CERTS_TIMEOUT_SECONDS` (default 120 = `google.auth.transport.requests._DEFAULT_TIMEOUT`).
    pub fn new(certs_url: String, client_id: String, certs_timeout: Duration) -> Self {
        let http = reqwest::Client::builder().timeout(certs_timeout).build().expect("klien HTTP");
        GoogleVerifier { http, certs_url, client_id, cache: Mutex::new(None) }
    }

    pub async fn verify(&self, token: &str, now: i64) -> Result<Claims, GoogleError> {
        let certs = self.certs().await?;
        verify_with_certs(&certs, token, &self.client_id, now)
    }

    async fn certs(&self) -> Result<CertSet, GoogleError> {
        let mut cache = self.cache.lock().await;
        if let Some((until, certs)) = cache.as_ref() {
            if Instant::now() < *until {
                return Ok(certs.clone());
            }
        }
        let resp = self.http.get(&self.certs_url).send().await.map_err(|_| GoogleError::Invalid)?;
        if resp.status() != reqwest::StatusCode::OK {
            return Err(GoogleError::Invalid); // TransportError("Could not fetch certificates ...")
        }
        let max_age = resp
            .headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_max_age);
        let body = resp.bytes().await.map_err(|_| GoogleError::Invalid)?;
        let text = std::str::from_utf8(&body).map_err(|_| GoogleError::Invalid)?;
        let certs = match loads_str(text).map_err(|_| GoogleError::Invalid)? {
            PyValue::Dict(items) => CertSet::Map(items),
            PyValue::List(items) => CertSet::List(items),
            _ => return Err(GoogleError::Invalid),
        };
        *cache = max_age.map(|s| (Instant::now() + Duration::from_secs(s), certs.clone()));
        Ok(certs)
    }
}

fn parse_max_age(cc: &str) -> Option<u64> {
    cc.split(',').find_map(|part| part.trim().strip_prefix("max-age=")?.trim().parse().ok())
}

fn get<'a>(obj: &'a [(PyStr, PyValue)], name: &str) -> Option<&'a PyValue> {
    obj.iter().find(|(k, _)| !k.lone_surrogate && k.text == name).map(|(_, v)| v)
}

fn segment(seg: &[u8]) -> Result<Vec<(PyStr, PyValue)>, GoogleError> {
    let raw = padded_urlsafe_b64decode(seg).ok_or(GoogleError::Invalid)?;
    let text = std::str::from_utf8(&raw).map_err(|_| GoogleError::Invalid)?;
    match loads_str(text).map_err(|_| GoogleError::Invalid)? {
        PyValue::Dict(items) => Ok(items),
        _ => Err(GoogleError::Invalid),
    }
}

fn rs256_ok(pem: &PyValue, signed: &[u8], sig: &[u8]) -> Result<bool, GoogleError> {
    let PyValue::Str(pem) = pem else { return Err(GoogleError::Invalid) };
    let cert = Certificate::from_pem(pem.text.as_bytes()).map_err(|_| GoogleError::Invalid)?;
    let spki = cert.tbs_certificate.subject_public_key_info.to_der().map_err(|_| GoogleError::Invalid)?;
    let key = RsaPublicKey::from_public_key_der(&spki).map_err(|_| GoogleError::Invalid)?;
    let Ok(sig) = Signature::try_from(sig) else { return Ok(false) };
    Ok(VerifyingKey::<Sha256>::new(key).verify(signed, &sig).is_ok())
}

/// Angka klaim untuk aritmetika (`iat - skew`, `exp + skew`): int/float/bool; selain itu TypeError.
fn number(v: &PyValue) -> Result<f64, GoogleError> {
    match v {
        PyValue::Int(d) => Ok(d.parse::<f64>().unwrap_or(f64::INFINITY)),
        PyValue::Float(f) => Ok(*f),
        PyValue::Bool(b) => Ok(*b as i64 as f64),
        _ => Err(GoogleError::Fatal),
    }
}

/// `google.auth.jwt.decode(token, certs, audience=client_id)` lalu cek `iss`.
pub fn verify_with_certs(certs: &CertSet, token: &str, client_id: &str, now: i64) -> Result<Claims, GoogleError> {
    let raw = token.as_bytes();
    if raw.iter().filter(|&&b| b == b'.').count() != 2 {
        return Err(GoogleError::Invalid);
    }
    let mut parts = raw.split(|&b| b == b'.');
    let (h, p, s) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
    let signed = &raw[..h.len() + 1 + p.len()];
    let signature = padded_urlsafe_b64decode(s).ok_or(GoogleError::Invalid)?;
    let header = segment(h)?;
    let payload = segment(p)?;

    match get(&header, "alg") {
        Some(PyValue::Str(a)) if a.text == "RS256" => {}
        _ => return Err(GoogleError::Invalid),
    }
    let kid = get(&header, "kid").filter(|v| kioku_common::pyjson::truthy(v));
    let to_check: Vec<&PyValue> = match (certs, kid) {
        (CertSet::Map(items), Some(kid)) => {
            let PyValue::Str(kid) = kid else { return Err(GoogleError::Invalid) };
            vec![get(items, &kid.text).ok_or(GoogleError::Invalid)?]
        }
        (CertSet::Map(items), None) => items.iter().map(|(_, v)| v).collect(),
        (CertSet::List(items), _) => items.iter().collect(),
    };
    let mut verified = false;
    for pem in to_check {
        if rs256_ok(pem, signed, &signature)? {
            verified = true;
            break;
        }
    }
    if !verified {
        return Err(GoogleError::Invalid);
    }

    // _verify_iat_and_exp (clock skew 0)
    let iat = get(&payload, "iat").ok_or(GoogleError::Invalid)?;
    let exp = get(&payload, "exp").ok_or(GoogleError::Invalid)?;
    if (now as f64) < number(iat)? {
        return Err(GoogleError::Invalid);
    }
    if number(exp)? < now as f64 {
        return Err(GoogleError::Invalid);
    }
    match get(&payload, "aud") {
        Some(PyValue::Str(a)) if !a.lone_surrogate && a.text == client_id => {}
        _ => return Err(GoogleError::Invalid),
    }
    match get(&payload, "iss") {
        None => Err(GoogleError::Fatal), // idinfo["iss"] → KeyError
        Some(PyValue::Str(iss)) if ISSUERS.contains(&iss.text.as_str()) => Ok(payload),
        Some(_) => Err(GoogleError::Invalid),
    }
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

    fn certs(o: &Value) -> CertSet {
        let g = &o["google"];
        CertSet::Map(vec![(PyStr::new(g["kid"].as_str().unwrap()), PyValue::Str(PyStr::new(g["cert"].as_str().unwrap())))])
    }

    #[test]
    fn google_verify_matches_google_auth_oracle() {
        let o = oracle();
        let certs = certs(&o);
        for c in o["google"]["cases"].as_array().unwrap() {
            let got = match verify_with_certs(&certs, c["token"].as_str().unwrap(), c["audience"].as_str().unwrap(), now()) {
                Ok(_) => "ok",
                Err(GoogleError::Invalid) => "invalid",
                Err(GoogleError::Fatal) => "fatal",
            };
            assert_eq!(got, c["result"].as_str().unwrap(), "{} aud={:?}", c["name"], c["audience"]);
        }
    }

    /// Server sertifikat tiruan: ambil, cache sesuai max-age, dan sertifikat tak terjangkau → Invalid.
    #[tokio::test]
    async fn fetches_and_caches_certs() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let o = oracle();
        let g = &o["google"];
        let body = serde_json::json!({ g["kid"].as_str().unwrap(): g["cert"].as_str().unwrap() }).to_string();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let served = Arc::new(AtomicUsize::new(0));
        let counter = served.clone();
        tokio::spawn(async move {
            loop {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                counter.fetch_add(1, Ordering::SeqCst);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncache-control: public, max-age=3600\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        let valid = o["google"]["cases"].as_array().unwrap().iter().find(|c| c["name"] == "valid").unwrap();
        let token = valid["token"].as_str().unwrap();
        let client = valid["audience"].as_str().unwrap().to_string();
        let v = GoogleVerifier::new(format!("http://{addr}/oauth2/v1/certs"), client.clone(), Duration::from_secs(120));
        assert!(v.verify(token, now()).await.is_ok());
        assert!(v.verify(token, now()).await.is_ok());
        assert_eq!(served.load(Ordering::SeqCst), 1, "sertifikat harus di-cache");

        let down = GoogleVerifier::new("http://127.0.0.1:1/certs".into(), client, Duration::from_secs(120));
        assert_eq!(down.verify(token, now()).await.unwrap_err(), GoogleError::Invalid);
    }
}
