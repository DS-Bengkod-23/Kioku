//! Tabel rute REST API Kioku. Dicocokkan pada path yang sudah di-percent-decode
//! (seperti `scope["path"]` ASGI), metode persis; parameter `*` = satu segmen tidak kosong.
//! `/api/v1/meetings` (tanpa slash, dipanggil frontend) maupun `/api/v1/meetings/` (ber-slash)
//! dilayani langsung tanpa redirect 307.

use http::Method;

use crate::docs::match_builtin_path;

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
    /// Nilai segmen `{...}` (sudah ter-decode, belum divalidasi).
    pub params: Vec<String>,
}

/// `(metode, pola path, rute)`. `*` = satu segmen parameter.
const TABLE: &[(&str, &str, ApiRoute)] = &[
    ("POST", "/api/v1/auth/register", ApiRoute::Register),
    ("POST", "/api/v1/auth/login", ApiRoute::Login),
    ("POST", "/api/v1/auth/google", ApiRoute::Google),
    ("POST", "/api/v1/auth/reset-password/confirm", ApiRoute::ResetConfirm),
    ("POST", "/api/v1/auth/verify-email/confirm", ApiRoute::VerifyConfirm),
    ("POST", "/api/v1/auth/verify-email/resend", ApiRoute::VerifyResend),
    ("GET", "/api/v1/auth/me", ApiRoute::MeGet),
    ("PATCH", "/api/v1/auth/me", ApiRoute::MePatch),
    ("POST", "/api/v1/auth/me/avatar", ApiRoute::AvatarPost),
    ("DELETE", "/api/v1/auth/me/avatar", ApiRoute::AvatarDelete),
    ("GET", "/api/v1/admin/users", ApiRoute::AdminUsers),
    ("PATCH", "/api/v1/admin/users/*/suspend", ApiRoute::Suspend),
    ("PATCH", "/api/v1/admin/users/*/unsuspend", ApiRoute::Unsuspend),
    ("PATCH", "/api/v1/admin/users/*/role", ApiRoute::Role),
    ("POST", "/api/v1/admin/users/*/reset-password", ApiRoute::ResetPassword),
    ("POST", "/api/v1/admin/meetings/*/access-requests", ApiRoute::AccessRequest),
    ("DELETE", "/api/v1/admin/meetings/*", ApiRoute::DeleteMeeting),
    ("DELETE", "/api/v1/admin/recordings/*", ApiRoute::DeleteRecording),
    ("GET", "/api/v1/admin/audit-logs", ApiRoute::AuditLogs),
    ("GET", "/api/v1/admin/meetings", ApiRoute::AdminMeetings),
    // Layani langsung bentuk tanpa slash (dipakai frontend) maupun ber-slash tanpa redirect 307.
    ("GET", "/api/v1/meetings", ApiRoute::MeetingList),
    ("POST", "/api/v1/meetings", ApiRoute::MeetingCreate),
    ("GET", "/api/v1/meetings/", ApiRoute::MeetingList),
    ("POST", "/api/v1/meetings/", ApiRoute::MeetingCreate),
    // `/search` sebelum `/{meeting_id}`.
    ("GET", "/api/v1/meetings/search", ApiRoute::MeetingSearch),
    ("GET", "/api/v1/meetings/*", ApiRoute::MeetingGet),
    ("PATCH", "/api/v1/meetings/*", ApiRoute::MeetingPatch),
    ("DELETE", "/api/v1/meetings/*", ApiRoute::MeetingDelete),
    ("PATCH", "/api/v1/meetings/*/complete", ApiRoute::MeetingComplete),
    ("PATCH", "/api/v1/meetings/*/rsvp", ApiRoute::Rsvp),
    ("PATCH", "/api/v1/meetings/*/attendance/lock", ApiRoute::AttendanceLock),
    ("PATCH", "/api/v1/meetings/*/participants/*/attendance", ApiRoute::AttendanceManual),
    ("GET", "/api/v1/check-in/*", ApiRoute::CheckinPage),
    ("POST", "/api/v1/check-in/*/confirm", ApiRoute::CheckinConfirm),
    ("PATCH", "/api/v1/check-in/*/action-items/*", ApiRoute::CheckinActionItem),
    ("POST", "/api/v1/meetings/*/action-items", ApiRoute::ActionItemCreate),
    ("PATCH", "/api/v1/action-items/*", ApiRoute::ActionItemPatch),
    ("DELETE", "/api/v1/action-items/*", ApiRoute::ActionItemDelete),
    ("GET", "/api/v1/me/action-items", ApiRoute::MyActionItems),
    ("POST", "/api/v1/meetings/*/recording", ApiRoute::RecordingUpload),
    ("GET", "/api/v1/meetings/*/recording/status", ApiRoute::RecordingStatus),
    ("GET", "/api/v1/meetings/*/recording/audio", ApiRoute::RecordingAudio),
    ("POST", "/api/v1/meetings/*/recording/sessions", ApiRoute::SessionStart),
    ("PUT", "/api/v1/meetings/*/recording/sessions/*/chunks/*", ApiRoute::SessionChunk),
    ("POST", "/api/v1/meetings/*/recording/sessions/*/finish", ApiRoute::SessionFinish),
    ("GET", "/api/v1/meetings/*/recording/sessions/*", ApiRoute::SessionGet),
    ("DELETE", "/api/v1/meetings/*/recording", ApiRoute::RecordingDelete),
    ("PATCH", "/api/v1/meetings/*/summary", ApiRoute::SummaryPatch),
    ("PATCH", "/api/v1/meetings/*/transcript/speakers", ApiRoute::SpeakersPatch),
    ("POST", "/api/v1/meetings/*/notulen/publish", ApiRoute::NotulenPublish),
    ("POST", "/api/v1/meetings/*/notulen/resend", ApiRoute::NotulenResend),
    ("GET", "/api/v1/meetings/*/notulen.pdf", ApiRoute::MeetingPdf),
    ("GET", "/api/v1/check-in/*/notulen.pdf", ApiRoute::CheckinPdf),
    ("GET", "/api/v1/auth/google/calendar/connect", ApiRoute::CalendarConnect),
    ("GET", "/api/v1/auth/google/calendar/callback", ApiRoute::CalendarCallback),
    ("GET", "/api/v1/me/calendar-status", ApiRoute::CalendarStatus),
    ("DELETE", "/api/v1/auth/google/calendar", ApiRoute::CalendarDisconnect),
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
    TABLE.iter().find_map(|(m, pattern, route)| {
        (method.as_str() == *m)
            .then(|| match_pattern(pattern, decoded_path))
            .flatten()
            .map(|params| Matched { route: *route, params })
    })
}

/// Seluruh metode HTTP yang terdaftar pada `decoded_path` (termasuk rute bawaan GET).
/// Kosong berarti path tidak dikenal (→ `404 Not Found`); tidak kosong berarti `405 Method Not Allowed`.
pub fn allowed_methods(decoded_path: &str) -> Vec<&'static str> {
    if match_builtin_path(decoded_path).is_some() {
        return vec!["GET"];
    }
    let mut methods = Vec::new();
    for (m, pattern, _) in TABLE {
        if match_pattern(pattern, decoded_path).is_some() && !methods.contains(m) {
            methods.push(*m);
        }
    }
    methods
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_exact_method_and_both_meetings_forms() {
        let m = match_route(&Method::PATCH, "/api/v1/admin/users/abc/suspend").unwrap();
        assert_eq!((m.route, m.params), (ApiRoute::Suspend, vec!["abc".to_string()]));
        assert_eq!(match_route(&Method::GET, "/api/v1/admin/users/abc/suspend"), None);
        assert_eq!(match_route(&Method::PATCH, "/api/v1/admin/users//suspend"), None);
        assert_eq!(match_route(&Method::PATCH, "/api/v1/admin/users/a/b/suspend"), None);
        assert_eq!(match_route(&Method::GET, "/api/v1/auth/me/"), None);
        assert_eq!(match_route(&Method::HEAD, "/api/v1/auth/me"), None);

        // Kedua bentuk `/api/v1/meetings` dan `/api/v1/meetings/` dilayani langsung
        assert_eq!(match_route(&Method::GET, "/api/v1/meetings").unwrap().route, ApiRoute::MeetingList);
        assert_eq!(match_route(&Method::POST, "/api/v1/meetings").unwrap().route, ApiRoute::MeetingCreate);
        assert_eq!(match_route(&Method::GET, "/api/v1/meetings/").unwrap().route, ApiRoute::MeetingList);
        assert_eq!(match_route(&Method::POST, "/api/v1/meetings/").unwrap().route, ApiRoute::MeetingCreate);

        // 405 vs 404 via allowed_methods
        assert_eq!(allowed_methods("/health"), vec!["GET"]);
        assert_eq!(allowed_methods("/docs"), vec!["GET"]);
        assert_eq!(allowed_methods("/api/v1/auth/me"), vec!["GET", "PATCH"]);
        assert_eq!(allowed_methods("/api/v1/meetings"), vec!["GET", "POST"]);
        assert!(allowed_methods("/tidak-ada").is_empty());
        assert!(allowed_methods("/api/v1/auth/me/").is_empty());

        for (m, pattern, route) in TABLE {
            let path = pattern.replace('*', "id");
            assert_eq!(match_route(&Method::from_bytes(m.as_bytes()).unwrap(), &path).map(|x| x.route), Some(*route));
        }
        assert_eq!(TABLE.len(), 57);
    }
}
