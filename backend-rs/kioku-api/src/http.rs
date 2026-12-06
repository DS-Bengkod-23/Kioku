//! Router HTTP tingkat atas `kioku-api`, meniru urutan pemrosesan Starlette + FastAPI:
//! 1. Preflight CORS (`OPTIONS` + `Origin` + `Access-Control-Request-Method`) pada path apa pun;
//! 2. Rute bawaan GET (`/health`, `/api/v1/config`, `/openapi.json`, `/docs`, `/redoc`);
//! 3. Rute bisnis `crate::routes::match_route`;
//! 4. Path terdaftar tapi method tidak cocok (termasuk `HEAD` & `OPTIONS` tanpa `Origin`) → `405` + `Allow`;
//! 5. Selain itu → `404 Not Found`.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::Router;
use http::header::{ALLOW, CONTENT_LENGTH, CONTENT_TYPE};
use http::{HeaderValue, Method, Request, Response, StatusCode};
use kioku_common::pycompat::py_unquote;

use crate::client_ip::resolve_client;
use crate::cors::{cors_preflight, cors_simple, is_preflight};
use crate::docs::{match_builtin_path, respond_builtin};
use crate::routes::{allowed_methods, match_route};
use crate::state::ApiState;

const NOT_FOUND_BODY: &[u8] = br#"{"detail":"Not Found"}"#;
const METHOD_NOT_ALLOWED_BODY: &[u8] = br#"{"detail":"Method Not Allowed"}"#;

fn json_error(status: StatusCode, body: &'static [u8], allow: Option<&str>) -> Response<Body> {
    let mut resp = Response::new(Body::from(body));
    *resp.status_mut() = status;
    if let Some(a) = allow {
        if let Ok(v) = HeaderValue::from_str(a) {
            resp.headers_mut().insert(ALLOW, v);
        }
    }
    resp.headers_mut().insert(CONTENT_LENGTH, HeaderValue::from(body.len()));
    resp.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    resp
}

async fn dispatch(
    State(st): State<Arc<ApiState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request<Body>,
) -> Response<Body> {
    if *req.method() == Method::OPTIONS && is_preflight(req.headers()) {
        return cors_preflight(&st.cfg.cors_origins, req.headers());
    }

    let decoded_path = py_unquote(req.uri().path());
    let req_headers = req.headers().clone();

    if *req.method() == Method::GET {
        if let Some(builtin) = match_builtin_path(&decoded_path) {
            let mut resp = respond_builtin(builtin, &st.cfg.app_env, &st.cfg.public);
            cors_simple(&st.cfg.cors_origins, &req_headers, resp.headers_mut());
            return resp;
        }
    }

    if let Some(matched) = match_route(req.method(), &decoded_path) {
        let client = resolve_client(peer.ip(), &req_headers, &st.cfg.trusted_proxies);
        let (mut resp, add_cors) = crate::handlers::handle(&st, matched, req, client.ip).await;
        if add_cors {
            cors_simple(&st.cfg.cors_origins, &req_headers, resp.headers_mut());
        }
        return resp;
    }

    let allowed = allowed_methods(&decoded_path);
    let mut resp = if !allowed.is_empty() {
        json_error(StatusCode::METHOD_NOT_ALLOWED, METHOD_NOT_ALLOWED_BODY, Some(&allowed.join(", ")))
    } else {
        json_error(StatusCode::NOT_FOUND, NOT_FOUND_BODY, None)
    };
    cors_simple(&st.cfg.cors_origins, &req_headers, resp.headers_mut());
    resp
}

pub fn app(state: Arc<ApiState>) -> Router {
    Router::new().fallback(dispatch).with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ApiConfig, CalendarOAuthConfig, PublicConfig, RecordingConfig, S3Config, SmtpConfig};
    use kioku_recording::store::StoreLimits;
    use std::time::Duration;
    use tokio::net::TcpListener;

    fn dummy_state() -> Arc<ApiState> {
        Arc::new(
            ApiState::new(ApiConfig {
                app_env: "test".into(),
                cors_origins: vec!["http://allowed.test".into()],
                trusted_proxies: vec![],
                public: PublicConfig {
                    max_upload_size_mb: 200,
                    allowed_audio_formats: vec!["mp3".into()],
                    avatar_max_size_mb: 5,
                    recording_poll_interval_seconds: 3,
                    recording_poll_max_minutes: 60,
                    recording_chunk_seconds: 10,
                    max_audio_duration_hours: 2,
                    recording_audio_retention_days: 30,
                },
                database_url: "postgresql://x/y".into(),
                db_max_connections: 1,
                jwt_secret: "secret".into(),
                jwt_expire_minutes: 60,
                password_reset_expire_minutes: 30,
                email_verification_expire_minutes: 60,
                auth_rate_limit_per_minute: 10,
                google_sso_enabled: false,
                google_client_id: String::new(),
                google_certs_url: "http://127.0.0.1:1/certs".into(),
                google_certs_timeout: Duration::from_secs(1),
                app_base_url: "http://app.test".into(),
                avatar_max_size_mb: 5,
                smtp: SmtpConfig {
                    host: "mailhog".into(),
                    port: 1025,
                    user: String::new(),
                    password: String::new(),
                    use_tls: false,
                },
                s3: S3Config {
                    endpoint: "minio:9000".into(),
                    access_key: "a".into(),
                    secret_key: "b".into(),
                    bucket: "kioku".into(),
                    secure: false,
                    public_endpoint: "minio:9000".into(),
                },
                recordings: RecordingConfig {
                    allowed_formats: vec!["mp3".into()],
                    limits: StoreLimits { max_upload_size_mb: 200, max_audio_duration_hours: 2 },
                    chunk_seconds: 10,
                    chunk_max_size_mb: 5,
                    chunk_count_tolerance_percent: 10,
                    audio_retention_days: 30,
                },
                checkin_rate_limit_per_minute: 30,
                checkin_token_expire_hours: 24,
                calendar: None,
                org_name: "Kioku".into(),
                org_logo_path: String::new(),
                calendar_oauth: CalendarOAuthConfig {
                    sync_enabled: false,
                    client_id: String::new(),
                    client_secret: String::new(),
                    redirect_uri: String::new(),
                    encryption_key: String::new(),
                    token_url: "http://127.0.0.1:1/token".into(),
                    timeout_seconds: 5,
                },
            })
            .unwrap(),
        )
    }

    #[tokio::test]
    async fn standalone_builtin_docs_cors_404_and_405_contract() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = app(dummy_state());
        tokio::spawn(async move {
            axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
        });
        let c = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();

        // /health + CORS
        let r = c.get(format!("http://{addr}/health")).header("origin", "http://allowed.test").send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(r.headers()["access-control-allow-origin"], "http://allowed.test");
        assert_eq!(r.text().await.unwrap(), r#"{"status":"ok","env":"test"}"#);

        // /api/v1/config (termasuk recording_audio_retention_days=30)
        let r = c.get(format!("http://{addr}/api/v1/config")).send().await.unwrap();
        assert_eq!(r.status(), 200);
        let cfg_json: serde_json::Value = r.json().await.unwrap();
        assert_eq!(cfg_json["recording_audio_retention_days"], 30);

        // /docs, /redoc, /openapi.json
        let r = c.get(format!("http://{addr}/docs")).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert!(r.headers()["content-type"].to_str().unwrap().starts_with("text/html"));
        assert!(r.text().await.unwrap().contains("SwaggerUIBundle"));

        let r = c.get(format!("http://{addr}/redoc")).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert!(r.text().await.unwrap().contains("<redoc"));

        let r = c.get(format!("http://{addr}/openapi.json")).send().await.unwrap();
        assert_eq!(r.status(), 200);
        let oa: serde_json::Value = r.json().await.unwrap();
        assert_eq!(oa["info"]["title"], "Kioku API");

        // HEAD & method salah -> 405 + Allow + CORS
        let r = c.head(format!("http://{addr}/health")).send().await.unwrap();
        assert_eq!(r.status(), 405);
        assert_eq!(r.headers()["allow"], "GET");
        assert_eq!(r.text().await.unwrap(), "");

        let r = c
            .put(format!("http://{addr}/api/v1/auth/me"))
            .header("origin", "http://allowed.test")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 405);
        assert_eq!(r.headers()["allow"], "GET, PATCH");
        assert_eq!(r.headers()["access-control-allow-origin"], "http://allowed.test");
        assert_eq!(r.text().await.unwrap(), r#"{"detail":"Method Not Allowed"}"#);

        // OPTIONS tanpa Origin bukan preflight -> 405
        let r = c
            .request(reqwest::Method::OPTIONS, format!("http://{addr}/api/v1/meetings"))
            .header("access-control-request-method", "POST")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 405);
        assert_eq!(r.headers()["allow"], "GET, POST");

        // OPTIONS preflight dengan Origin (termasuk pada /api/v1/meetings tanpa slash & path acak) -> 200 OK
        for path in ["/api/v1/meetings", "/tidak-ada"] {
            let r = c
                .request(reqwest::Method::OPTIONS, format!("http://{addr}{path}"))
                .header("origin", "http://allowed.test")
                .header("access-control-request-method", "POST")
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), 200);
            assert_eq!(r.text().await.unwrap(), "OK");
        }

        // GET /api/v1/meetings tanpa slash langsung masuk handler (403 Not authenticated tanpa token, bukan 307/404)
        let r = c.get(format!("http://{addr}/api/v1/meetings")).send().await.unwrap();
        assert_eq!(r.status(), 403);
        assert_eq!(r.text().await.unwrap(), r#"{"detail":"Not authenticated"}"#);

        // 404 Not Found + CORS
        let r = c
            .get(format!("http://{addr}/tidak-ada"))
            .header("origin", "http://allowed.test")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 404);
        assert_eq!(r.headers()["access-control-allow-origin"], "http://allowed.test");
        assert_eq!(r.text().await.unwrap(), r#"{"detail":"Not Found"}"#);
    }
}
