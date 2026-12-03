//! Handler per rute. Setiap handler mengikuti urutan FastAPI di `crate::fastapi`.

mod admin;
mod auth;
pub mod common;
pub mod meeting_view;
mod profile;

use std::net::IpAddr;

use axum::body::Body;
use http::{Request, Response};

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
        ApiRoute::AdminUsers => admin::list_users(st, req).await,
        ApiRoute::Suspend => admin::suspend(st, m.clone(), req, true).await,
        ApiRoute::Unsuspend => admin::suspend(st, m.clone(), req, false).await,
        ApiRoute::Role => admin::role(st, m.clone(), req).await,
        ApiRoute::ResetPassword => admin::reset_password(st, m.clone(), req).await,
        ApiRoute::AccessRequest => admin::access_request(st, m.clone(), req).await,
        ApiRoute::DeleteMeeting => admin::soft_delete(st, m.clone(), req, true).await,
        ApiRoute::DeleteRecording => admin::soft_delete(st, m.clone(), req, false).await,
        ApiRoute::AuditLogs => admin::audit_logs(st, req).await,
        ApiRoute::AdminMeetings => admin::list_meetings(st, req).await,
        _ => Err(ApiError::internal("rute Tahap 4 belum diimplementasikan")),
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
