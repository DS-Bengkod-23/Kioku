//! Pemeriksaan bahwa setiap variabel setting Rust terdokumentasi di `.env.example` root repo
//! (pengganti `backend/tests/test_env_example.py` dan `oracle::assert_defaults_match`).

use std::collections::BTreeSet;

/// Ambil seluruh nama variabel `FOO_BAR=...` (termasuk contoh yang diawali `#`) dari `.env.example`.
pub fn env_example_keys() -> BTreeSet<String> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.env.example");
    let text = std::fs::read_to_string(path).expect(".env.example harus ada di root repo");
    let mut out = BTreeSet::new();
    for raw_line in text.lines() {
        let trimmed = raw_line.trim_start();
        let rest = trimmed.strip_prefix('#').map(str::trim_start).unwrap_or(trimmed);
        let Some((name, _)) = rest.split_once('=') else { continue };
        if !name.is_empty()
            && name.as_bytes()[0].is_ascii_uppercase()
            && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            out.insert(name.to_string());
        }
    }
    out
}

/// Panik bila ada nama setting crate yang belum tertulis di `.env.example`.
pub fn assert_documented_in_env_example(keys: &[&str]) {
    let documented = env_example_keys();
    let missing: Vec<&str> = keys.iter().copied().filter(|k| !documented.contains(*k)).collect();
    assert!(
        missing.is_empty(),
        "Setting berikut belum didokumentasikan di .env.example: {missing:?}"
    );
}
