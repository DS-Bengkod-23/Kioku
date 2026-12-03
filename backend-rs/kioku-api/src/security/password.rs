//! bcrypt seperti passlib 1.7.4 `CryptContext(schemes=["bcrypt"])` + bcrypt 4.0.1:
//! hash `$2b$` cost 12, password dipotong di 72 byte, password ber-NUL dan hash yang tidak
//! dikenali/rusak meledak (500 di FastAPI). bcrypt berat di CPU → dijalankan di `spawn_blocking`.

use crate::fastapi::ApiError;

/// `passlib.hash.bcrypt.default_rounds` (dicek oracle).
pub const PASSLIB_BCRYPT_ROUNDS: u32 = 12;

const BCRYPT64: &[u8] = b"./ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// Bentuk hash yang diterima passlib: `$2a$`/`$2b$`/`$2y$`, cost 2 digit 04–31, salt 22 + checksum 31
/// karakter bcrypt64. `$2x$` sengaja ditolak passlib. `None` = passlib melempar ValueError.
fn passlib_parse(hash: &str) -> Option<()> {
    let rest = hash.strip_prefix("$2a$").or_else(|| hash.strip_prefix("$2b$")).or_else(|| hash.strip_prefix("$2y$"))?;
    let (rounds, body) = rest.split_once('$')?;
    if rounds.len() != 2 || !rounds.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let cost: u32 = rounds.parse().ok()?;
    if !(4..=31).contains(&cost) || body.len() != 53 || !body.bytes().all(|b| BCRYPT64.contains(&b)) {
        return None;
    }
    Some(())
}

fn check_secret(pw: &str) -> Result<(), ApiError> {
    if pw.contains('\0') {
        return Err(ApiError::internal("bcrypt does not allow NULL bytes in password"));
    }
    Ok(())
}

/// `hash_password(pw)`.
pub async fn hash_password(pw: String) -> Result<String, ApiError> {
    check_secret(&pw)?;
    tokio::task::spawn_blocking(move || bcrypt::hash(pw, PASSLIB_BCRYPT_ROUNDS))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// `verify_password(pw, hash)`; `Err` = passlib melempar (hash tak dikenal/rusak, password ber-NUL).
pub fn verify_password_blocking(pw: &str, hash: &str) -> Result<bool, ApiError> {
    passlib_parse(hash).ok_or_else(|| ApiError::internal("hash could not be identified"))?;
    check_secret(pw)?;
    bcrypt::verify(pw, hash).map_err(|e| ApiError::internal(e.to_string()))
}

pub async fn verify_password(pw: String, hash: String) -> Result<bool, ApiError> {
    tokio::task::spawn_blocking(move || verify_password_blocking(&pw, &hash))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn oracle() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        serde_json::from_str(&std::fs::read_to_string(path).expect("oracle.json")).unwrap()
    }

    #[test]
    fn bcrypt_matches_passlib_oracle() {
        let o = oracle();
        assert_eq!(o["bcrypt"]["default_rounds"].as_u64(), Some(PASSLIB_BCRYPT_ROUNDS as u64));
        for c in o["bcrypt"]["verify"].as_array().unwrap() {
            let (pw, hash) = (c[0].as_str().unwrap(), c[1].as_str().unwrap());
            let got = verify_password_blocking(pw, hash);
            match &c[2] {
                Value::Bool(want) => assert_eq!(got.ok(), Some(*want), "verify({pw:?}, {hash:?})"),
                _ => assert!(got.is_err(), "verify({pw:?}, {hash:?}) harus error seperti passlib"),
            }
        }
    }

    #[tokio::test]
    async fn rust_hash_verifies_with_same_rules() {
        for pw in ["rahasia123", "pässwörd-日本", &"a".repeat(80)] {
            let h = hash_password(pw.to_string()).await.unwrap();
            assert!(h.starts_with("$2b$12$"), "{h}");
            assert!(verify_password(pw.to_string(), h.clone()).await.unwrap());
            assert!(!verify_password(format!("{pw}x"), h.clone()).await.unwrap() || pw.len() >= 72);
        }
        assert!(hash_password("a\0b".into()).await.is_err());
    }
}
