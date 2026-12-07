//! Rute bawaan sistem (`/health`, `/api/v1/config`) dan dokumentasi interaktif (`/docs`, `/redoc`, `/openapi.json`).

use axum::body::Body;
use http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use http::{HeaderValue, Response};
use serde::Serialize;

use crate::config::PublicConfig;

pub const OPENAPI_JSON: &[u8] = include_bytes!("../../assets/openapi.json");

pub const SWAGGER_HTML: &str = r##"<!DOCTYPE html>
<html>
<head>
<link type="text/css" rel="stylesheet" href="https://cdn.jsdelivr.net/npm/swagger-ui-dist@5/swagger-ui.css">
<link rel="shortcut icon" href="https://fastapi.tiangolo.com/img/favicon.png">
<title>Kioku API - Swagger UI</title>
</head>
<body>
<div id="swagger-ui">
</div>
<script src="https://cdn.jsdelivr.net/npm/swagger-ui-dist@5/swagger-ui-bundle.js"></script>
<script>
const ui = SwaggerUIBundle({
    url: '/openapi.json',
    "dom_id": "#swagger-ui",
    "layout": "BaseLayout",
    "deepLinking": true,
    "showExtensions": true,
    "showCommonExtensions": true,
    oauth2RedirectUrl: window.location.origin + '/docs/oauth2-redirect',
    presets: [
        SwaggerUIBundle.presets.apis,
        SwaggerUIBundle.SwaggerUIStandalonePreset
    ],
})
</script>
</body>
</html>
"##;

pub const REDOC_HTML: &str = r#"<!DOCTYPE html>
<html>
<head>
<title>Kioku API - ReDoc</title>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width, initial-scale=1">
<link href="https://fonts.googleapis.com/css?family=Montserrat:300,400,700|Roboto:300,400,700" rel="stylesheet">
<link rel="shortcut icon" href="https://fastapi.tiangolo.com/img/favicon.png">
<style>
  body { margin: 0; padding: 0; }
</style>
</head>
<body>
<noscript>
    ReDoc requires Javascript to function. Please enable it to browse the documentation.
</noscript>
<redoc spec-url="/openapi.json"></redoc>
<script src="https://cdn.jsdelivr.net/npm/redoc@next/bundles/redoc.standalone.js"></script>
</body>
</html>
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinRoute {
    Health,
    PublicConfig,
    OpenApiJson,
    Docs,
    Redoc,
}

pub fn match_builtin_path(decoded_path: &str) -> Option<BuiltinRoute> {
    match decoded_path {
        "/health" => Some(BuiltinRoute::Health),
        "/api/v1/config" => Some(BuiltinRoute::PublicConfig),
        "/openapi.json" => Some(BuiltinRoute::OpenApiJson),
        "/docs" => Some(BuiltinRoute::Docs),
        "/redoc" => Some(BuiltinRoute::Redoc),
        _ => None,
    }
}

pub fn health_body(app_env: &str) -> Vec<u8> {
    #[derive(Serialize)]
    struct Health<'a> {
        status: &'a str,
        env: &'a str,
    }
    serde_json::to_vec(&Health { status: "ok", env: app_env }).expect("JSON health")
}

pub fn public_config_body(p: &PublicConfig) -> Vec<u8> {
    serde_json::to_vec(p).expect("JSON config")
}

pub fn respond_builtin(route: BuiltinRoute, app_env: &str, public: &PublicConfig) -> Response<Body> {
    let (body, content_type): (Vec<u8>, &'static str) = match route {
        BuiltinRoute::Health => (health_body(app_env), "application/json"),
        BuiltinRoute::PublicConfig => (public_config_body(public), "application/json"),
        BuiltinRoute::OpenApiJson => (OPENAPI_JSON.to_vec(), "application/json"),
        BuiltinRoute::Docs => (SWAGGER_HTML.as_bytes().to_vec(), "text/html; charset=utf-8"),
        BuiltinRoute::Redoc => (REDOC_HTML.as_bytes().to_vec(), "text/html; charset=utf-8"),
    };
    let mut resp = Response::new(Body::empty());
    resp.headers_mut().insert(CONTENT_LENGTH, HeaderValue::from(body.len()));
    resp.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    *resp.body_mut() = Body::from(body);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_and_config_bodies_are_compact_json() {
        assert_eq!(health_body("development"), br#"{"status":"ok","env":"development"}"#);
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

    #[test]
    fn embedded_openapi_json_is_valid_and_has_slashless_meetings() {
        let doc: serde_json::Value = serde_json::from_slice(OPENAPI_JSON).expect("openapi.json valid");
        assert_eq!(doc["info"]["title"], "Kioku API");
        let paths = doc["paths"].as_object().expect("paths object");
        assert!(paths.contains_key("/api/v1/meetings"), "harus memuat /api/v1/meetings");
    }
}
