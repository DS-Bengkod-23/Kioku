//! Cek bahwa default setting Rust sama dengan `Settings` Python.
//!
//! `parity/oracle/oracle.json` berisi default dari config.py untuk setiap nama di
//! `RUST_SETTINGS` (gen_oracle.py) — gabungan setting semua crate Rust.

use serde_json::Value;

/// Panik kalau ada default Rust yang tidak ada di oracle atau nilainya beda.
pub fn assert_defaults_match(defaults: &[(&str, &str)]) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
    let oracle: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("oracle.json")).unwrap();
    let py = oracle["settings_defaults"].as_object().expect("settings_defaults di oracle.json");
    for (name, rust_default) in defaults {
        let want = match py.get(*name) {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => panic!("{name} tidak ada di oracle (tambahkan ke RUST_SETTINGS di gen_oracle.py)"),
        };
        assert_eq!(*rust_default, want, "default {name} beda dengan config.py");
    }
}
