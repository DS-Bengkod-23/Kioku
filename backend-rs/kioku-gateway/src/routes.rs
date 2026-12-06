//! Tabel strangler: request mana yang dijawab Rust, mana yang diteruskan ke FastAPI.

use std::str::FromStr;

use kioku_api::routes::{match_path_any_method, match_route, Group, Matched};
use kioku_common::pycompat::py_unquote;

/// Kelompok rute yang bisa dipindah ke Rust lewat `GATEWAY_RUST_ROUTES`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RouteGroup {
    Health,
    Config,
    Auth,
    Profile,
    Admin,
    Meetings,
    Checkin,
    ActionItems,
    Recordings,
    Notulen,
    Calendar,
}

impl RouteGroup {
    /// Kelompok `kioku-api`, kalau ini salah satunya.
    pub fn api_group(self) -> Option<Group> {
        match self {
            RouteGroup::Auth => Some(Group::Auth),
            RouteGroup::Profile => Some(Group::Profile),
            RouteGroup::Admin => Some(Group::Admin),
            RouteGroup::Meetings => Some(Group::Meetings),
            RouteGroup::Checkin => Some(Group::Checkin),
            RouteGroup::ActionItems => Some(Group::ActionItems),
            RouteGroup::Recordings => Some(Group::Recordings),
            RouteGroup::Notulen => Some(Group::Notulen),
            RouteGroup::Calendar => Some(Group::Calendar),
            RouteGroup::Health | RouteGroup::Config => None,
        }
    }
}

impl FromStr for RouteGroup {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "health" => Ok(Self::Health),
            "config" => Ok(Self::Config),
            "auth" => Ok(Self::Auth),
            "profile" => Ok(Self::Profile),
            "admin" => Ok(Self::Admin),
            "meetings" => Ok(Self::Meetings),
            "checkin" => Ok(Self::Checkin),
            "action_items" => Ok(Self::ActionItems),
            "recordings" => Ok(Self::Recordings),
            "notulen" => Ok(Self::Notulen),
            "calendar" => Ok(Self::Calendar),
            other => Err(format!(
                "kelompok rute tidak dikenal: {other:?} (yang ada: health, config, auth, profile, admin, meetings, checkin, action_items, recordings, notulen, calendar)"
            )),
        }
    }
}

/// Rute yang bisa dijawab Rust.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NativeRoute {
    Health,
    PublicConfig,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Decision {
    Native(NativeRoute),
    /// Preflight CORS (`OPTIONS` + `Access-Control-Request-Method`) untuk path native.
    Preflight(NativeRoute),
    /// Rute `kioku-api` (auth/profile/admin) yang kelompoknya aktif.
    Api(Matched),
    /// Preflight CORS untuk path milik kelompok `kioku-api` yang aktif.
    ApiPreflight,
    Proxy,
}

fn api_enabled(group: Group, enabled: &[RouteGroup]) -> bool {
    enabled.iter().any(|g| g.api_group() == Some(group))
}

/// Path dicocokkan persis (tanpa query, tanpa normalisasi) dan hanya `GET` yang native.
/// Sisanya (HEAD, POST, slash di akhir, ...) diteruskan supaya FastAPI tetap yang
/// menjawab 405/307 — jangan ganti dengan `get()` axum, yang otomatis menjawab HEAD.
/// `is_preflight` = request membawa `Origin` dan `Access-Control-Request-Method`
/// (`cors::is_preflight`); tanpa `Origin`, Starlette meneruskannya ke rute → 405.
pub fn decide(method: &http::Method, path: &str, is_preflight: bool, enabled: &[RouteGroup]) -> Decision {
    let (group, route) = match path {
        "/health" => (RouteGroup::Health, NativeRoute::Health),
        "/api/v1/config" => (RouteGroup::Config, NativeRoute::PublicConfig),
        _ => return decide_api(method, path, is_preflight, enabled),
    };
    if !enabled.contains(&group) {
        return Decision::Proxy;
    }
    match *method {
        http::Method::GET => Decision::Native(route),
        http::Method::OPTIONS if is_preflight => Decision::Preflight(route),
        _ => Decision::Proxy,
    }
}

/// Rute `kioku-api`: dicocokkan pada path yang sudah di-decode seperti uvicorn (`unquote`), jadi
/// `%7B...%7D` di segmen parameter sampai ke validasi UUID seperti di FastAPI.
fn decide_api(method: &http::Method, raw_path: &str, is_preflight: bool, enabled: &[RouteGroup]) -> Decision {
    let path = py_unquote(raw_path);
    if *method == http::Method::OPTIONS && is_preflight {
        return match match_path_any_method(&path) {
            Some(g) if api_enabled(g, enabled) => Decision::ApiPreflight,
            _ => Decision::Proxy,
        };
    }
    match match_route(method, &path) {
        Some(m) if api_enabled(m.group, enabled) => Decision::Api(m),
        _ => Decision::Proxy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::Method;
    use NativeRoute::*;
    use RouteGroup::{Config as GConfig, Health as GHealth};

    #[test]
    fn decide_matrix() {
        let both = [GHealth, GConfig];
        let cases: &[(Method, &str, bool, &[RouteGroup], Decision)] = &[
            (Method::GET, "/health", false, &[GHealth], Decision::Native(Health)),
            (Method::GET, "/health", false, &[], Decision::Proxy),
            (Method::GET, "/health", false, &[GConfig], Decision::Proxy),
            (Method::HEAD, "/health", false, &[GHealth], Decision::Proxy),
            (Method::POST, "/health", false, &both, Decision::Proxy),
            (Method::GET, "/health/", false, &both, Decision::Proxy),
            (Method::GET, "/HEALTH", false, &both, Decision::Proxy),
            (Method::GET, "/api/v1/config", false, &[GConfig], Decision::Native(PublicConfig)),
            (Method::GET, "/api/v1/config", false, &[GHealth], Decision::Proxy),
            (Method::POST, "/api/v1/config", false, &[GConfig], Decision::Proxy),
            (Method::GET, "/api/v1/config/", false, &[GConfig], Decision::Proxy),
            (Method::OPTIONS, "/api/v1/config", true, &[GConfig], Decision::Preflight(PublicConfig)),
            (Method::OPTIONS, "/api/v1/config", false, &[GConfig], Decision::Proxy),
            (Method::OPTIONS, "/api/v1/config", true, &[], Decision::Proxy),
            (Method::OPTIONS, "/health", true, &[GHealth], Decision::Preflight(Health)),
            (Method::GET, "/api/v1/meetings", false, &both, Decision::Proxy),
            (Method::OPTIONS, "/api/v1/meetings", true, &both, Decision::Proxy),
        ];
        for (method, path, acr, groups, want) in cases {
            assert_eq!(decide(method, path, *acr, groups), want.clone(), "{method} {path} acr={acr} groups={groups:?}");
        }
    }

    #[test]
    fn decide_api_groups() {
        use kioku_api::routes::ApiRoute;
        use RouteGroup::{Admin, Auth, Profile};
        let all = [Auth, Profile, Admin];
        let api = |m: Method, p: &str, groups: &[RouteGroup]| decide(&m, p, false, groups);
        let route = |d: Decision| match d {
            Decision::Api(m) => Some((m.route, m.params)),
            _ => None,
        };
        assert_eq!(route(api(Method::POST, "/api/v1/auth/login", &[Auth])), Some((ApiRoute::Login, vec![])));
        assert_eq!(api(Method::POST, "/api/v1/auth/login", &[Profile, Admin]), Decision::Proxy);
        assert_eq!(route(api(Method::GET, "/api/v1/auth/me", &[Profile])), Some((ApiRoute::MeGet, vec![])));
        assert_eq!(api(Method::GET, "/api/v1/auth/me", &[Auth]), Decision::Proxy);
        assert_eq!(api(Method::HEAD, "/api/v1/auth/me", &all), Decision::Proxy);
        assert_eq!(api(Method::PUT, "/api/v1/auth/me", &all), Decision::Proxy);
        assert_eq!(api(Method::GET, "/api/v1/auth/me/", &all), Decision::Proxy);
        assert_eq!(api(Method::GET, "/API/v1/auth/me", &all), Decision::Proxy);
        assert_eq!(api(Method::GET, "/api/v1/auth/google/calendar/connect", &all), Decision::Proxy);
        assert_eq!(api(Method::GET, "/api/v1/me/calendar-status", &all), Decision::Proxy);
        assert_eq!(api(Method::DELETE, "/api/v1/auth/google/calendar", &all), Decision::Proxy);
        assert_eq!(
            route(api(Method::PATCH, "/api/v1/admin/users/%7Babc%7D/suspend", &[Admin])),
            Some((ApiRoute::Suspend, vec!["{abc}".to_string()]))
        );
        assert_eq!(api(Method::PATCH, "/api/v1/admin/users/a%2Fb/suspend", &all), Decision::Proxy);
        assert_eq!(api(Method::GET, "/api/v1/admin/users", &[Auth, Profile]), Decision::Proxy);
        assert_eq!(decide(&Method::OPTIONS, "/api/v1/admin/users/x/role", true, &[Admin]), Decision::ApiPreflight);
        assert_eq!(decide(&Method::OPTIONS, "/api/v1/admin/users/x/role", true, &[Auth]), Decision::Proxy);
        assert_eq!(decide(&Method::OPTIONS, "/api/v1/admin/users/x/role", false, &[Admin]), Decision::Proxy);
        assert_eq!(decide(&Method::OPTIONS, "/api/v1/meetings", true, &all), Decision::Proxy);
        assert_eq!("profile".parse::<RouteGroup>(), Ok(Profile));
        assert!("Admin".parse::<RouteGroup>().is_err());
        // Tahap 6 (Notulen) & Tahap 7 (Calendar)
        assert_eq!("notulen".parse::<RouteGroup>(), Ok(RouteGroup::Notulen));
        assert_eq!("calendar".parse::<RouteGroup>(), Ok(RouteGroup::Calendar));
        let cal = [RouteGroup::Calendar];
        assert_eq!(route(api(Method::GET, "/api/v1/auth/google/calendar/connect", &cal)), Some((ApiRoute::CalendarConnect, vec![])));
        assert_eq!(route(api(Method::GET, "/api/v1/auth/google/calendar/callback", &cal)), Some((ApiRoute::CalendarCallback, vec![])));
        assert_eq!(route(api(Method::GET, "/api/v1/me/calendar-status", &cal)), Some((ApiRoute::CalendarStatus, vec![])));
        assert_eq!(route(api(Method::DELETE, "/api/v1/auth/google/calendar", &cal)), Some((ApiRoute::CalendarDisconnect, vec![])));
        assert_eq!(decide(&Method::OPTIONS, "/api/v1/auth/google/calendar/connect", true, &cal), Decision::ApiPreflight);
        assert_eq!(decide(&Method::OPTIONS, "/api/v1/auth/google/calendar/connect", true, &all), Decision::Proxy);
        assert_eq!(
            route(api(Method::GET, "/api/v1/meetings/abc/notulen.pdf", &[RouteGroup::Notulen])),
            Some((ApiRoute::MeetingPdf, vec!["abc".to_string()]))
        );
    }
}
