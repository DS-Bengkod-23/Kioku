//! Rute FastAPI yang bisa dijawab Rust. Dicocokkan pada path yang sudah di-percent-decode
//! (seperti `scope["path"]` uvicorn), metode persis, tanpa slash di akhir; parameter `{id}`
//! = satu segmen tidak kosong (`[^/]+` Starlette). Yang tidak cocok diteruskan ke FastAPI.

use http::Method;

/// Kelompok saklar `GATEWAY_RUST_ROUTES`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    /// register, login, login Google, konfirmasi reset password, verifikasi email
    Auth,
    /// `/auth/me` dan avatar
    Profile,
    /// `/admin/*` (pengguna, peran, reset password, konten meeting, hapus, audit log)
    Admin,
    /// CRUD meeting, daftar/cari, RSVP, selesai, absensi (+ email undangan & sync Google Calendar)
    Meetings,
    /// portal check-in tanpa login (halaman, konfirmasi hadir, ubah status action item)
    Checkin,
    /// action item (buat/ubah/hapus) dan `/me/action-items`
    ActionItems,
    /// rekaman (upload, status, audio, hapus) dan sesi rekam langsung; pekerjaan latarnya
    /// (finalize, sweep, hapus audio otomatis) ikut pindah ke `pipeline-worker`
    Recordings,
    /// edit ringkasan, ganti nama speaker, publish/kirim ulang (+ email & PDF di latar), unduh PDF
    Notulen,
    /// sambung/putus Google Calendar (OAuth connect + callback) dan status koneksi
    Calendar,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ApiRoute {
    Register,
    Login,
    Google,
    ResetConfirm,
    VerifyConfirm,
    VerifyResend,
    MeGet,
    MePatch,
    AvatarPost,
    AvatarDelete,
    AdminUsers,
    Suspend,
    Unsuspend,
    Role,
    ResetPassword,
    AccessRequest,
    DeleteMeeting,
    DeleteRecording,
    AuditLogs,
    AdminMeetings,
    MeetingCreate,
    MeetingList,
    MeetingSearch,
    MeetingGet,
    MeetingPatch,
    MeetingDelete,
    MeetingComplete,
    Rsvp,
    AttendanceLock,
    AttendanceManual,
    CheckinPage,
    CheckinConfirm,
    CheckinActionItem,
    ActionItemCreate,
    ActionItemPatch,
    ActionItemDelete,
    MyActionItems,
    RecordingUpload,
    RecordingStatus,
    RecordingAudio,
    SessionStart,
    SessionChunk,
    SessionFinish,
    SessionGet,
    RecordingDelete,
    SummaryPatch,
    SpeakersPatch,
    NotulenPublish,
    NotulenResend,
    MeetingPdf,
    CheckinPdf,
    CalendarConnect,
    CalendarCallback,
    CalendarStatus,
    CalendarDisconnect,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Matched {
    pub route: ApiRoute,
    pub group: Group,
    /// Nilai segmen `{...}` (sudah ter-decode, belum divalidasi).
    pub params: Vec<String>,
}

/// (metode, pola path, rute, kelompok). `*` = satu segmen parameter.
const TABLE: &[(&str, &str, ApiRoute, Group)] = &[
    ("POST", "/api/v1/auth/register", ApiRoute::Register, Group::Auth),
    ("POST", "/api/v1/auth/login", ApiRoute::Login, Group::Auth),
    ("POST", "/api/v1/auth/google", ApiRoute::Google, Group::Auth),
    ("POST", "/api/v1/auth/reset-password/confirm", ApiRoute::ResetConfirm, Group::Auth),
    ("POST", "/api/v1/auth/verify-email/confirm", ApiRoute::VerifyConfirm, Group::Auth),
    ("POST", "/api/v1/auth/verify-email/resend", ApiRoute::VerifyResend, Group::Auth),
    ("GET", "/api/v1/auth/me", ApiRoute::MeGet, Group::Profile),
    ("PATCH", "/api/v1/auth/me", ApiRoute::MePatch, Group::Profile),
    ("POST", "/api/v1/auth/me/avatar", ApiRoute::AvatarPost, Group::Profile),
    ("DELETE", "/api/v1/auth/me/avatar", ApiRoute::AvatarDelete, Group::Profile),
    ("GET", "/api/v1/admin/users", ApiRoute::AdminUsers, Group::Admin),
    ("PATCH", "/api/v1/admin/users/*/suspend", ApiRoute::Suspend, Group::Admin),
    ("PATCH", "/api/v1/admin/users/*/unsuspend", ApiRoute::Unsuspend, Group::Admin),
    ("PATCH", "/api/v1/admin/users/*/role", ApiRoute::Role, Group::Admin),
    ("POST", "/api/v1/admin/users/*/reset-password", ApiRoute::ResetPassword, Group::Admin),
    ("POST", "/api/v1/admin/meetings/*/access-requests", ApiRoute::AccessRequest, Group::Admin),
    ("DELETE", "/api/v1/admin/meetings/*", ApiRoute::DeleteMeeting, Group::Admin),
    ("DELETE", "/api/v1/admin/recordings/*", ApiRoute::DeleteRecording, Group::Admin),
    ("GET", "/api/v1/admin/audit-logs", ApiRoute::AuditLogs, Group::Admin),
    ("GET", "/api/v1/admin/meetings", ApiRoute::AdminMeetings, Group::Admin),
    // Router meeting FastAPI dipasang dengan prefix `/api/v1/meetings` dan path "/", jadi bentuk
    // resminya ber-slash; `/api/v1/meetings` tanpa slash tetap diproxy (FastAPI menjawab 307).
    ("POST", "/api/v1/meetings/", ApiRoute::MeetingCreate, Group::Meetings),
    ("GET", "/api/v1/meetings/", ApiRoute::MeetingList, Group::Meetings),
    // `/search` sebelum `/{meeting_id}`, sama dengan urutan deklarasi FastAPI.
    ("GET", "/api/v1/meetings/search", ApiRoute::MeetingSearch, Group::Meetings),
    ("GET", "/api/v1/meetings/*", ApiRoute::MeetingGet, Group::Meetings),
    ("PATCH", "/api/v1/meetings/*", ApiRoute::MeetingPatch, Group::Meetings),
    ("DELETE", "/api/v1/meetings/*", ApiRoute::MeetingDelete, Group::Meetings),
    ("PATCH", "/api/v1/meetings/*/complete", ApiRoute::MeetingComplete, Group::Meetings),
    ("PATCH", "/api/v1/meetings/*/rsvp", ApiRoute::Rsvp, Group::Meetings),
    ("PATCH", "/api/v1/meetings/*/attendance/lock", ApiRoute::AttendanceLock, Group::Meetings),
    ("PATCH", "/api/v1/meetings/*/participants/*/attendance", ApiRoute::AttendanceManual, Group::Meetings),
    ("GET", "/api/v1/check-in/*", ApiRoute::CheckinPage, Group::Checkin),
    ("POST", "/api/v1/check-in/*/confirm", ApiRoute::CheckinConfirm, Group::Checkin),
    ("PATCH", "/api/v1/check-in/*/action-items/*", ApiRoute::CheckinActionItem, Group::Checkin),
    ("POST", "/api/v1/meetings/*/action-items", ApiRoute::ActionItemCreate, Group::ActionItems),
    ("PATCH", "/api/v1/action-items/*", ApiRoute::ActionItemPatch, Group::ActionItems),
    ("DELETE", "/api/v1/action-items/*", ApiRoute::ActionItemDelete, Group::ActionItems),
    ("GET", "/api/v1/me/action-items", ApiRoute::MyActionItems, Group::ActionItems),
    // Urutan deklarasi router rekaman FastAPI.
    ("POST", "/api/v1/meetings/*/recording", ApiRoute::RecordingUpload, Group::Recordings),
    ("GET", "/api/v1/meetings/*/recording/status", ApiRoute::RecordingStatus, Group::Recordings),
    ("GET", "/api/v1/meetings/*/recording/audio", ApiRoute::RecordingAudio, Group::Recordings),
    ("POST", "/api/v1/meetings/*/recording/sessions", ApiRoute::SessionStart, Group::Recordings),
    ("PUT", "/api/v1/meetings/*/recording/sessions/*/chunks/*", ApiRoute::SessionChunk, Group::Recordings),
    ("POST", "/api/v1/meetings/*/recording/sessions/*/finish", ApiRoute::SessionFinish, Group::Recordings),
    ("GET", "/api/v1/meetings/*/recording/sessions/*", ApiRoute::SessionGet, Group::Recordings),
    ("DELETE", "/api/v1/meetings/*/recording", ApiRoute::RecordingDelete, Group::Recordings),
    // Tahap 6
    ("PATCH", "/api/v1/meetings/*/summary", ApiRoute::SummaryPatch, Group::Notulen),
    ("PATCH", "/api/v1/meetings/*/transcript/speakers", ApiRoute::SpeakersPatch, Group::Notulen),
    ("POST", "/api/v1/meetings/*/notulen/publish", ApiRoute::NotulenPublish, Group::Notulen),
    ("POST", "/api/v1/meetings/*/notulen/resend", ApiRoute::NotulenResend, Group::Notulen),
    ("GET", "/api/v1/meetings/*/notulen.pdf", ApiRoute::MeetingPdf, Group::Notulen),
    ("GET", "/api/v1/check-in/*/notulen.pdf", ApiRoute::CheckinPdf, Group::Notulen),
    ("GET", "/api/v1/auth/google/calendar/connect", ApiRoute::CalendarConnect, Group::Calendar),
    ("GET", "/api/v1/auth/google/calendar/callback", ApiRoute::CalendarCallback, Group::Calendar),
    ("GET", "/api/v1/me/calendar-status", ApiRoute::CalendarStatus, Group::Calendar),
    ("DELETE", "/api/v1/auth/google/calendar", ApiRoute::CalendarDisconnect, Group::Calendar),
];

fn match_pattern(pattern: &str, path: &str) -> Option<Vec<String>> {
    let (p, s): (Vec<&str>, Vec<&str>) = (pattern.split('/').collect(), path.split('/').collect());
    if p.len() != s.len() {
        return None;
    }
    let mut params = Vec::new();
    for (a, b) in p.iter().zip(&s) {
        if *a == "*" {
            if b.is_empty() {
                return None;
            }
            params.push(b.to_string());
        } else if a != b {
            return None;
        }
    }
    Some(params)
}

pub fn match_route(method: &Method, decoded_path: &str) -> Option<Matched> {
    TABLE.iter().find_map(|(m, pattern, route, group)| {
        (method.as_str() == *m)
            .then(|| match_pattern(pattern, decoded_path))
            .flatten()
            .map(|params| Matched { route: *route, group: *group, params })
    })
}

/// Kelompok pemilik path (metode apa pun), untuk preflight CORS.
pub fn match_path_any_method(decoded_path: &str) -> Option<Group> {
    TABLE.iter().find(|(_, pattern, _, _)| match_pattern(pattern, decoded_path).is_some()).map(|(_, _, _, g)| *g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_exact_method_and_single_segment_params() {
        let m = match_route(&Method::PATCH, "/api/v1/admin/users/abc/suspend").unwrap();
        assert_eq!((m.route, m.group, m.params), (ApiRoute::Suspend, Group::Admin, vec!["abc".to_string()]));
        assert_eq!(match_route(&Method::GET, "/api/v1/admin/users/abc/suspend"), None);
        assert_eq!(match_route(&Method::PATCH, "/api/v1/admin/users//suspend"), None);
        assert_eq!(match_route(&Method::PATCH, "/api/v1/admin/users/a/b/suspend"), None);
        assert_eq!(match_route(&Method::GET, "/api/v1/auth/me/"), None);
        assert_eq!(match_route(&Method::HEAD, "/api/v1/auth/me"), None);
        // Tahap 7: Calendar OAuth jadi kelompok `calendar`; slash di akhir tetap FastAPI
        assert_eq!(match_route(&Method::GET, "/api/v1/auth/google/calendar/connect").unwrap().group, Group::Calendar);
        assert_eq!(match_route(&Method::GET, "/api/v1/me/calendar-status").unwrap().route, ApiRoute::CalendarStatus);
        assert_eq!(match_route(&Method::GET, "/api/v1/me/calendar-status/"), None);
        assert_eq!(match_path_any_method("/api/v1/admin/users/x/role"), Some(Group::Admin));
        assert_eq!(match_path_any_method("/api/v1/meetings"), None);
        // Tahap 4: bentuk tanpa slash, PDF, rekaman, notulen tetap FastAPI
        assert_eq!(match_route(&Method::GET, "/api/v1/meetings"), None);
        assert_eq!(match_route(&Method::POST, "/api/v1/meetings"), None);
        assert_eq!(match_route(&Method::GET, "/api/v1/meetings/x/notulen.pdf").unwrap().route, ApiRoute::MeetingPdf);
        assert_eq!(match_route(&Method::GET, "/api/v1/check-in/t/notulen.pdf").unwrap().group, Group::Notulen);
        assert_eq!(match_route(&Method::POST, "/api/v1/meetings/x/recording").unwrap().group, Group::Recordings);
        assert_eq!(match_route(&Method::GET, "/api/v1/meetings/x/recording"), None);
        let m = match_route(&Method::PUT, "/api/v1/meetings/m/recording/sessions/s/chunks/3").unwrap();
        assert_eq!((m.route, m.params), (ApiRoute::SessionChunk, vec!["m".to_string(), "s".to_string(), "3".to_string()]));
        let m = match_route(&Method::PATCH, "/api/v1/meetings/x/summary").unwrap();
        assert_eq!((m.route, m.group), (ApiRoute::SummaryPatch, Group::Notulen));
        assert_eq!(match_route(&Method::GET, "/api/v1/meetings/x/summary"), None);
        assert_eq!(match_route(&Method::GET, "/api/v1/meetings/search").unwrap().route, ApiRoute::MeetingSearch);
        assert_eq!(match_route(&Method::PATCH, "/api/v1/meetings/search").unwrap().route, ApiRoute::MeetingPatch);
        let m = match_route(&Method::PATCH, "/api/v1/meetings/m1/participants/p1/attendance").unwrap();
        assert_eq!((m.group, m.params), (Group::Meetings, vec!["m1".to_string(), "p1".to_string()]));
        assert_eq!(match_path_any_method("/api/v1/me/action-items"), Some(Group::ActionItems));
        // verifikasi email
        let m = match_route(&Method::POST, "/api/v1/auth/verify-email/confirm").unwrap();
        assert_eq!((m.route, m.group), (ApiRoute::VerifyConfirm, Group::Auth));
        assert_eq!(match_route(&Method::POST, "/api/v1/auth/verify-email/resend").unwrap().route, ApiRoute::VerifyResend);
        assert_eq!(match_route(&Method::GET, "/api/v1/auth/verify-email/confirm"), None);
        // semua rute bisa dicapai
        for (m, pattern, route, _) in TABLE {
            let path = pattern.replace('*', "id");
            assert_eq!(match_route(&Method::from_bytes(m.as_bytes()).unwrap(), &path).map(|x| x.route), Some(*route));
        }
        assert_eq!(TABLE.len(), 55);
        assert_eq!(match_route(&Method::DELETE, "/api/v1/auth/google/calendar").unwrap().route, ApiRoute::CalendarDisconnect);
        assert!(match_route(&Method::GET, "/api/v1/auth/google/calendar").is_none());
        assert!(match_route(&Method::POST, "/api/v1/auth/google/calendar/connect").is_none());
    }
}
