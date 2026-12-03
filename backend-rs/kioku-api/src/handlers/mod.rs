//! Handler per rute. Setiap handler mengikuti urutan FastAPI di `crate::fastapi`.

use std::net::IpAddr;

use axum::body::Body;
use http::{Request, Response, StatusCode};

use crate::fastapi::ApiError;
use crate::routes::Matched;
use crate::state::ApiState;

/// Jawab satu request yang rutenya dimiliki Rust. Nilai kedua: apakah header CORS ditambahkan
/// (tidak untuk 500, yang di Starlette dibuat di luar CORSMiddleware).
pub async fn handle(_st: &ApiState, m: Matched, _req: Request<Body>, _client_ip: IpAddr) -> (Response<Body>, bool) {
    // Diisi per kelompok di task berikutnya; sampai saat itu kelompoknya jangan dinyalakan.
    let _ = m;
    ApiError::detail(StatusCode::NOT_IMPLEMENTED, "Not Implemented").into_response()
}
