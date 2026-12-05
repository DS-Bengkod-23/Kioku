//! Rute yang dijawab gateway sendiri. Bentuk respons sama persis dengan FastAPI
//! (`JSONResponse`: JSON ringkas tanpa spasi, `content-type: application/json`).

use crate::config::{Config, PublicConfig};
use crate::cors::cors_simple;
use crate::routes::NativeRoute;
use axum::body::Body;
use http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, Response};
use serde::Serialize;

/// `GET /health` — `{"status": "ok", "env": settings.APP_ENV}` di `main.py`.
pub fn health_body(app_env: &str) -> Vec<u8> {
    // Struct, bukan `json!`: urutan key harus status lalu env seperti dict Python.
    #[derive(Serialize)]
    struct Health<'a> {
        status: &'a str,
        env: &'a str,
    }
    serde_json::to_vec(&Health { status: "ok", env: app_env }).expect("JSON health")
}

/// `GET /api/v1/config` — `PublicConfigResponse`.
pub fn public_config_body(p: &PublicConfig) -> Vec<u8> {
    serde_json::to_vec(p).expect("JSON config")
}

/// Respons lengkap rute native, termasuk header CORS bila request membawa `Origin`.
pub fn respond(route: NativeRoute, cfg: &Config, req: &HeaderMap) -> Response<Body> {
    let body = match route {
        NativeRoute::Health => health_body(&cfg.app_env),
        NativeRoute::PublicConfig => public_config_body(&cfg.public),
    };
    let mut resp = Response::new(Body::empty());
    resp.headers_mut().insert(CONTENT_LENGTH, HeaderValue::from(body.len()));
    resp.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    *resp.body_mut() = Body::from(body);
    cors_simple(&cfg.cors_origins, req, resp.headers_mut());
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_body_is_fastapi_compact_json() {
        assert_eq!(health_body("parity"), br#"{"status":"ok","env":"parity"}"#);
    }

    #[test]
    fn config_body_field_order() {
        let p = PublicConfig {
            max_upload_size_mb: 200,
            allowed_audio_formats: vec!["mp3".into(), "mp4".into(), "wav".into(), "m4a".into()],
            avatar_max_size_mb: 5,
            recording_poll_interval_seconds: 3,
            recording_poll_max_minutes: 60,
            recording_chunk_seconds: 10,
            max_audio_duration_hours: 2,
            recording_audio_retention_days: 30,
        };
        assert_eq!(
            String::from_utf8(public_config_body(&p)).unwrap(),
            r#"{"max_upload_size_mb":200,"allowed_audio_formats":["mp3","mp4","wav","m4a"],"avatar_max_size_mb":5,"recording_poll_interval_seconds":3,"recording_poll_max_minutes":60,"recording_chunk_seconds":10,"max_audio_duration_hours":2,"recording_audio_retention_days":30}"#
        );
    }
}
