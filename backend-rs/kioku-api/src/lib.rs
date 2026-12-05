//! Endpoint Kioku yang dijawab Rust di belakang saklar `GATEWAY_RUST_ROUTES` (rewrite Tahap 3+).
//!
//! Kontraknya: respons byte-identik dengan FastAPI untuk request yang sama, termasuk error
//! 4xx/422/429/500. Modul `fastapi` meniru cara FastAPI 0.115 + Pydantic 2 memproses request.

pub mod config;
pub mod fastapi;
pub mod handlers;
pub mod infra;
pub mod pdf;
pub mod routes;
pub mod security;
pub mod state;

pub use config::ApiConfig;
pub use handlers::handle;
pub use routes::{match_path_any_method, match_route, Group, Matched};
pub use state::ApiState;
