//! Gateway Kioku (rewrite Rust Tahap 2), pola "strangler": kelompok rute yang sudah
//! dipindah ke Rust (`GATEWAY_RUST_ROUTES`) dijawab di sini, semua yang lain
//! diteruskan apa adanya ke FastAPI.

pub mod config;
pub mod routes;
