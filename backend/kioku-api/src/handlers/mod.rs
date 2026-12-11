//! Handler per rute. Setiap handler mengikuti urutan FastAPI di `crate::fastapi`.

mod action_items;
mod admin;
mod auth;
mod calendar_hooks;
mod calendar_oauth;
mod checkin;
pub mod common;
pub mod meeting_view;
mod meetings;
mod notulen;
mod notulen_send;
mod profile;
mod recording_sessions;
pub mod recordings;
mod verify;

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
        ApiRoute::VerifyConfirm => verify::confirm(st, req, client_ip).await,
        ApiRoute::VerifyResend => verify::resend(st, req, client_ip).await,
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
        ApiRoute::MeetingCreate => meetings::create(st, req).await,
        ApiRoute::MeetingList => meetings::list(st, req).await,
        ApiRoute::MeetingSearch => meetings::search(st, req).await,
        ApiRoute::MeetingGet => meetings::get(st, m.clone(), req).await,
        ApiRoute::MeetingPatch => meetings::update(st, m.clone(), req).await,
        ApiRoute::MeetingDelete => meetings::delete(st, m.clone(), req).await,
        ApiRoute::MeetingComplete => meetings::complete(st, m.clone(), req).await,
        ApiRoute::Rsvp => meetings::rsvp(st, m.clone(), req).await,
        ApiRoute::AttendanceLock => meetings::lock(st, m.clone(), req).await,
        ApiRoute::AttendanceManual => meetings::attendance(st, m.clone(), req).await,
        ApiRoute::CheckinPage => checkin::page(st, m.clone(), client_ip).await,
        ApiRoute::CheckinConfirm => checkin::confirm(st, m.clone(), client_ip).await,
        ApiRoute::CheckinActionItem => checkin::action_item(st, m.clone(), req, client_ip).await,
        ApiRoute::ActionItemCreate => action_items::create(st, m.clone(), req).await,
        ApiRoute::ActionItemPatch => action_items::update(st, m.clone(), req).await,
        ApiRoute::ActionItemDelete => action_items::delete(st, m.clone(), req).await,
        ApiRoute::MyActionItems => action_items::mine(st, req).await,
        ApiRoute::RecordingUpload => recordings::upload(st, m.clone(), req).await,
        ApiRoute::RecordingStatus => recordings::status(st, m.clone(), req).await,
        ApiRoute::RecordingAudio => recordings::audio(st, m.clone(), req).await,
        ApiRoute::RecordingDelete => recordings::delete(st, m.clone(), req).await,
        ApiRoute::SessionStart => recording_sessions::start(st, m.clone(), req).await,
        ApiRoute::SessionChunk => recording_sessions::put_chunk(st, m.clone(), req).await,
        ApiRoute::SessionFinish => recording_sessions::finish_session(st, m.clone(), req).await,
        ApiRoute::SessionGet => recording_sessions::get(st, m.clone(), req).await,
        ApiRoute::SummaryPatch => notulen::update_summary(st, m.clone(), req).await,
        ApiRoute::SpeakersPatch => notulen::rename_speakers(st, m.clone(), req).await,
        ApiRoute::NotulenPublish => notulen::publish(st, m.clone(), req).await,
        ApiRoute::NotulenResend => notulen::resend(st, m.clone(), req).await,
        ApiRoute::MeetingPdf => notulen::meeting_pdf(st, m.clone(), req).await,
        ApiRoute::CheckinPdf => checkin::notulen_pdf(st, m.clone(), client_ip).await,
        ApiRoute::CalendarConnect => calendar_oauth::connect(st, req).await,
        ApiRoute::CalendarCallback => calendar_oauth::callback(st, req).await,
        ApiRoute::CalendarStatus => calendar_oauth::status(st, req).await,
        ApiRoute::CalendarDisconnect => calendar_oauth::disconnect(st, req).await,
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
