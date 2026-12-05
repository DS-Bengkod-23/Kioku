//! "FastAPI mini": urutan pemrosesan request, validasi gaya Pydantic, dan bentuk respons error
//! persis seperti FastAPI 0.115.12 + Pydantic 2.13.4 + Starlette (versi di backend/requirements.txt).
//!
//! Urutan FastAPI yang harus diikuti handler:
//! 1. baca body: JSON rusak → 422 `json_invalid` (sebelum auth); body tak bisa di-decode → 400;
//! 2. dependency (auth) → 401/403;
//! 3. error path → query → body dikumpulkan jadi satu 422;
//! 4. rate limit slowapi (hanya endpoint yang memakainya);
//! 5. logika endpoint.

pub mod auth;
pub mod body;
pub mod cookies;
pub mod error;
pub mod multipart;
pub mod validate;

#[cfg(test)]
mod oracle_tests;

pub use body::{content_maintype_subtype, decode_json_body, BodyInput};
pub use error::{ApiError, ErrorItem, LocPart};
