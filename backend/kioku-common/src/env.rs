//! Membaca setting dari environment dengan aturan pydantic-settings (`backend/app/config.py`):
//! nama tidak peka huruf besar/kecil, nilai env menang atas default.
//!
//! Default tiap crate ada di tabel `DEFAULTS` crate itu, dan WAJIB sama dengan config.py
//! (dicek oleh [`crate::oracle::assert_defaults_match`]).

use anyhow::{anyhow, Result};

/// Pembaca setting dengan tabel default `(nama, default sebagai teks)`.
pub struct Env {
    pub defaults: &'static [(&'static str, &'static str)],
}

impl Env {
    fn default_of(&self, name: &str) -> Option<&'static str> {
        self.defaults.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
    }

    pub fn raw(&self, name: &str) -> Option<String> {
        std::env::var(name)
            .ok()
            .or_else(|| std::env::vars().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v))
            .or_else(|| self.default_of(name).map(str::to_string))
    }

    pub fn required(&self, name: &str) -> Result<String> {
        self.raw(name).ok_or_else(|| anyhow!("{name} tidak ditemukan di environment (isi di .env)"))
    }

    pub fn parse<T: std::str::FromStr>(&self, name: &str) -> Result<T>
    where
        T::Err: std::fmt::Display,
    {
        let v = self.required(name)?;
        v.trim().parse::<T>().map_err(|e| anyhow!("{name}={v:?} tidak valid: {e}"))
    }

    /// Bool gaya pydantic: true/false, 1/0, yes/no, on/off (tidak peka huruf besar/kecil).
    pub fn parse_bool(&self, name: &str) -> Result<bool> {
        let v = self.required(name)?;
        match v.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "t" | "yes" | "y" | "on" => Ok(true),
            "0" | "false" | "f" | "no" | "n" | "off" => Ok(false),
            _ => Err(anyhow!("{name}={v:?} bukan boolean")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENV: Env = Env { defaults: &[("KIOKU_COMMON_TEST_DEFAULT", "42")] };

    #[test]
    fn default_used_when_unset_and_env_wins_case_insensitively() {
        assert_eq!(ENV.parse::<u32>("KIOKU_COMMON_TEST_DEFAULT").unwrap(), 42);
        std::env::set_var("kioku_common_test_lower", " 7 ");
        assert_eq!(ENV.parse::<u32>("KIOKU_COMMON_TEST_LOWER").unwrap(), 7);
        assert!(ENV.required("KIOKU_COMMON_TEST_MISSING").is_err());
        std::env::set_var("KIOKU_COMMON_TEST_BOOL", "Off");
        assert!(!ENV.parse_bool("KIOKU_COMMON_TEST_BOOL").unwrap());
    }
}
