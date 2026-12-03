//! CORS untuk respons yang dijawab gateway sendiri, meniru `CORSMiddleware` Starlette
//! 0.46 dengan konfigurasi `backend/app/main.py`: origin dari `CORS_ORIGINS`,
//! `allow_credentials=True`, methods dan headers `*`. Respons yang diteruskan ke
//! FastAPI sudah diberi header CORS oleh FastAPI sendiri dan tidak disentuh di sini.

use axum::body::Body;
use http::header::{
    ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS,
    ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_MAX_AGE, ACCESS_CONTROL_REQUEST_HEADERS,
    ACCESS_CONTROL_REQUEST_METHOD, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, ORIGIN, VARY,
};
use http::{HeaderMap, HeaderValue, Response, StatusCode};

/// `ALL_METHODS` Starlette (dipakai karena `allow_methods=["*"]`).
const ALL_METHODS: &[&str] = &["DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT"];

/// Preflight menurut Starlette: ada `Origin` DAN `Access-Control-Request-Method`
/// (method OPTIONS dicek pemanggil). Tanpa `Origin`, request diteruskan ke rute.
pub fn is_preflight(req: &HeaderMap) -> bool {
    req.contains_key(ORIGIN) && req.contains_key(ACCESS_CONTROL_REQUEST_METHOD)
}

fn allow_all(origins: &[String]) -> bool {
    origins.iter().any(|o| o == "*")
}

fn is_allowed(origins: &[String], origin: &HeaderValue) -> bool {
    allow_all(origins) || origins.iter().any(|o| o.as_bytes() == origin.as_bytes())
}

/// `add_vary_header` Starlette: tambahkan `Origin` ke `Vary` yang sudah ada.
fn add_vary_origin(resp: &mut HeaderMap) {
    let vary = match resp.get(VARY).and_then(|v| v.to_str().ok()) {
        Some(existing) => format!("{existing}, Origin"),
        None => "Origin".to_string(),
    };
    resp.insert(VARY, HeaderValue::from_str(&vary).expect("Vary valid"));
}

/// Header CORS untuk respons biasa (`simple_response` Starlette). Tidak berbuat apa-apa
/// kalau request tidak membawa `Origin`.
pub fn cors_simple(origins: &[String], req: &HeaderMap, resp: &mut HeaderMap) {
    let Some(origin) = req.get(ORIGIN) else { return };
    let all = allow_all(origins);
    if all {
        resp.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    }
    resp.insert(ACCESS_CONTROL_ALLOW_CREDENTIALS, HeaderValue::from_static("true"));
    // Dengan cookie, "*" tidak sah: origin harus disebut persis.
    if (all && req.contains_key(COOKIE)) || (!all && is_allowed(origins, origin)) {
        resp.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
        add_vary_origin(resp);
    }
}

/// Jawaban preflight (`preflight_response` Starlette): 200 "OK" atau 400 "Disallowed CORS ...".
pub fn cors_preflight(origins: &[String], req: &HeaderMap) -> Response<Body> {
    let mut headers = HeaderMap::new();
    // allow_credentials=True → origin selalu disebut persis, jadi selalu `Vary: Origin`.
    headers.insert(VARY, HeaderValue::from_static("Origin"));
    headers.insert(ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_str(&ALL_METHODS.join(", ")).expect("valid"));
    headers.insert(ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"));
    headers.insert(ACCESS_CONTROL_ALLOW_CREDENTIALS, HeaderValue::from_static("true"));

    let mut failures = Vec::new();
    match req.get(ORIGIN) {
        Some(origin) if is_allowed(origins, origin) => {
            headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
        }
        _ => failures.push("origin"),
    }
    let method = req.get(ACCESS_CONTROL_REQUEST_METHOD).map(|m| m.as_bytes()).unwrap_or_default();
    if !ALL_METHODS.iter().any(|m| m.as_bytes() == method) {
        failures.push("method");
    }
    // allow_headers=["*"]: header yang diminta dipantulkan apa adanya.
    if let Some(requested) = req.get(ACCESS_CONTROL_REQUEST_HEADERS) {
        headers.insert(ACCESS_CONTROL_ALLOW_HEADERS, requested.clone());
    }

    let (status, text) = if failures.is_empty() {
        (StatusCode::OK, "OK".to_string())
    } else {
        (StatusCode::BAD_REQUEST, format!("Disallowed CORS {}", failures.join(", ")))
    };
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    headers.insert(CONTENT_LENGTH, HeaderValue::from(text.len()));
    let mut resp = Response::new(Body::from(text));
    *resp.status_mut() = status;
    *resp.headers_mut() = headers;
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origins() -> Vec<String> {
        vec!["http://allowed.test".into(), "http://kedua.test".into()]
    }

    fn req(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(http::HeaderName::from_bytes(k.as_bytes()).unwrap(), v.parse().unwrap());
        }
        h
    }

    fn get(h: &HeaderMap, name: &str) -> Option<String> {
        h.get(name).map(|v| v.to_str().unwrap().to_string())
    }

    #[test]
    fn preflight_requires_origin_and_request_method() {
        assert!(is_preflight(&req(&[("origin", "http://x.test"), ("access-control-request-method", "GET")])));
        assert!(!is_preflight(&req(&[("access-control-request-method", "GET")])));
        assert!(!is_preflight(&req(&[("origin", "http://x.test")])));
    }

    #[test]
    fn cors_allowed_origin_echoed() {
        let mut resp = HeaderMap::new();
        cors_simple(&origins(), &req(&[("origin", "http://kedua.test")]), &mut resp);
        assert_eq!(get(&resp, "access-control-allow-origin").as_deref(), Some("http://kedua.test"));
        assert_eq!(get(&resp, "access-control-allow-credentials").as_deref(), Some("true"));
        assert_eq!(get(&resp, "vary").as_deref(), Some("Origin"));
    }

    #[test]
    fn cors_disallowed_origin_still_gets_credentials_header() {
        let mut resp = HeaderMap::new();
        cors_simple(&origins(), &req(&[("origin", "http://jahat.test")]), &mut resp);
        assert_eq!(get(&resp, "access-control-allow-origin"), None);
        assert_eq!(get(&resp, "vary"), None);
        assert_eq!(get(&resp, "access-control-allow-credentials").as_deref(), Some("true"));

        let mut none = HeaderMap::new();
        cors_simple(&origins(), &HeaderMap::new(), &mut none);
        assert!(none.is_empty());
    }

    #[test]
    fn preflight_allowed_mirrors_requested_headers() {
        let r = cors_preflight(
            &origins(),
            &req(&[
                ("origin", "http://allowed.test"),
                ("access-control-request-method", "GET"),
                ("access-control-request-headers", "authorization,content-type"),
            ]),
        );
        assert_eq!(r.status(), 200);
        let h = r.headers();
        assert_eq!(get(h, "access-control-allow-origin").as_deref(), Some("http://allowed.test"));
        assert_eq!(get(h, "access-control-allow-headers").as_deref(), Some("authorization,content-type"));
        assert_eq!(get(h, "access-control-allow-methods").as_deref(), Some("DELETE, GET, HEAD, OPTIONS, PATCH, POST, PUT"));
        assert_eq!(get(h, "access-control-max-age").as_deref(), Some("600"));
        assert_eq!(get(h, "vary").as_deref(), Some("Origin"));
        assert_eq!(get(h, "content-type").as_deref(), Some("text/plain; charset=utf-8"));
    }

    #[test]
    fn preflight_disallowed_is_400() {
        let r = cors_preflight(&origins(), &req(&[("origin", "http://jahat.test"), ("access-control-request-method", "FOO")]));
        assert_eq!(r.status(), 400);
        assert_eq!(get(r.headers(), "access-control-allow-origin"), None);
        assert_eq!(get(r.headers(), "content-length").as_deref(), Some("30")); // "Disallowed CORS origin, method"
    }
}
