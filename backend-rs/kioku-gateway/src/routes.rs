//! Tabel strangler: request mana yang dijawab Rust, mana yang diteruskan ke FastAPI.

use std::str::FromStr;

/// Kelompok rute yang bisa dipindah ke Rust lewat `GATEWAY_RUST_ROUTES`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RouteGroup {
    Health,
    Config,
}

impl FromStr for RouteGroup {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "health" => Ok(Self::Health),
            "config" => Ok(Self::Config),
            other => Err(format!("kelompok rute tidak dikenal: {other:?} (yang ada: health, config)")),
        }
    }
}

/// Rute yang bisa dijawab Rust.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NativeRoute {
    Health,
    PublicConfig,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Decision {
    Native(NativeRoute),
    /// Preflight CORS (`OPTIONS` + `Access-Control-Request-Method`) untuk path native.
    Preflight(NativeRoute),
    Proxy,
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
        _ => return Decision::Proxy,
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
            assert_eq!(decide(method, path, *acr, groups), *want, "{method} {path} acr={acr} groups={groups:?}");
        }
    }
}
