//! Tabel strangler: request mana yang dijawab Rust, mana yang diteruskan ke FastAPI.

use std::str::FromStr;

/// Kelompok rute yang bisa dipindah ke Rust lewat `GATEWAY_RUST_ROUTES`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RouteGroup {
    Health,
    Config,
}

impl FromStr for RouteGroup {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "health" => Ok(Self::Health),
            "config" => Ok(Self::Config),
            other => Err(format!("kelompok rute tidak dikenal: {other:?} (yang ada: health, config)")),
        }
    }
}
