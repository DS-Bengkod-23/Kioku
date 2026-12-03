//! Handler per rute. Setiap handler mengikuti urutan FastAPI di `crate::fastapi`.

mod auth;
pub mod common;
mod profile;

use std::net::IpAddr;

use axum::body::Body;
use http::{Request, Response, StatusCode};

use crate::fastapi::ApiError;
use crate::routes::{ApiRoute, Matched};
use crate::state::ApiState;

/// Jawab satu request yang rutenya dimiliki Rust. Nilai kedua: apakah header CORS ditambahkan
/// (tidak untuk 500, yang di Starlette dibuat di luar CORSMiddleware).
pub async fn handle(st: &ApiState, m: Matched, req: Request<Body>, client_ip: IpAddr) -> (Response<Body>, bool) {
    let result = match m.route {
        ApiRoute::Register => auth::register(st, req, client_ip).await,
        ApiRoute::Login => auth::login(st, req, client_ip).await,
        ApiRoute::Google => auth::google(st, req, client_ip).await,
        ApiRoute::ResetConfirm => auth::reset_confirm(st, req).await,
        ApiRoute::MeGet => profile::me_get(st, req).await,
        ApiRoute::MePatch => profile::me_patch(st, req).await,
        ApiRoute::AvatarPost => profile::avatar_post(st, req).await,
        ApiRoute::AvatarDelete => profile::avatar_delete(st, req).await,
        // Kelompok admin menyusul; jangan dinyalakan sebelum handler-nya ada.
        _ => Err(ApiError::detail(StatusCode::NOT_IMPLEMENTED, "Not Implemented")),
    };
    match result {
        Ok(resp) => (resp, true),
        Err(e) => {
            if let ApiError::Internal(err) = &e {
                tracing::error!("{:?} gagal: {err:#}", m.route);
            }
            e.into_response()
        }
    }
}
