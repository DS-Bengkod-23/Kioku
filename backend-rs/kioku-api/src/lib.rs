//! Endpoint Kioku yang dijawab Rust di belakang saklar `GATEWAY_RUST_ROUTES` (rewrite Tahap 3+).
//!
//! Kontraknya: respons byte-identik dengan FastAPI untuk request yang sama, termasuk error
//! 4xx/422/429/500. Modul `fastapi` meniru cara FastAPI 0.115 + Pydantic 2 memproses request.

pub mod fastapi;
pub mod security;
