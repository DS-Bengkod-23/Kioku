//! Meneruskan request ke FastAPI apa adanya (stream dua arah), dan satu handler axum
//! yang memilih: jawab sendiri (rute native) atau teruskan.
//!
//! Klien hyper dipakai (bukan reqwest) karena path harus diteruskan persis — tanpa
//! normalisasi `..` — dan redirect tidak boleh diikuti (307 slash-redirect dan redirect
//! OAuth Calendar harus sampai ke browser).

use crate::client_ip::{resolve_client, ClientInfo};
use crate::config::Config;
use crate::cors::{cors_preflight, cors_simple, is_preflight};
use crate::native::respond;
use crate::routes::{decide, Decision};
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::Router;
use http::header::{HeaderName, CONNECTION, CONTENT_TYPE, HOST};
use http::{HeaderMap, HeaderValue, Request, Response, StatusCode, Uri, Version};
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioTimer};
use std::net::SocketAddr;
use std::sync::Arc;

pub type Upstream = hyper_util::client::legacy::Client<HttpConnector, Body>;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub upstream: Upstream,
    /// Handler `kioku-api`; `Some` hanya kalau ada kelompok auth/profile/admin di `GATEWAY_RUST_ROUTES`.
    pub api: Option<Arc<kioku_api::ApiState>>,
}

const BAD_GATEWAY_BODY: &str = r#"{"detail":"Server sedang tidak bisa dihubungi. Coba lagi sebentar lagi."}"#;

/// Header yang hanya berlaku untuk satu sambungan (RFC 9110 §7.6.1), tidak diteruskan.
const HOP_BY_HOP: &[&str] =
    &["connection", "keep-alive", "proxy-connection", "te", "trailer", "transfer-encoding", "upgrade"];

pub fn build_upstream(cfg: &Config) -> Upstream {
    let mut conn = HttpConnector::new();
    conn.set_connect_timeout(Some(cfg.upstream_connect_timeout));
    conn.set_nodelay(true);
    hyper_util::client::legacy::Client::builder(TokioExecutor::new())
        // Tanpa timer, batas idle pool tidak pernah ditegakkan.
        .pool_timer(TokioTimer::new())
        .pool_idle_timeout(cfg.upstream_pool_idle)
        .build(conn)
}

fn strip_hop_by_hop(headers: &mut HeaderMap) {
    let named: Vec<HeaderName> = headers
        .get_all(CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|name| HeaderName::from_bytes(name.trim().as_bytes()).ok())
        .collect();
    for name in named {
        headers.remove(name);
    }
    for name in HOP_BY_HOP {
        headers.remove(*name);
    }
}

fn bad_gateway() -> Response<Body> {
    Response::builder()
        .status(StatusCode::BAD_GATEWAY)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(BAD_GATEWAY_BODY))
        .expect("respons 502 statis")
}

pub async fn forward(up: &Upstream, base: &str, req: Request<Body>, client: &ClientInfo) -> Response<Body> {
    let (mut parts, body) = req.into_parts();
    let path_and_query = parts.uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");
    let uri: Uri = match format!("{base}{path_and_query}").parse() {
        Ok(uri) => uri,
        Err(e) => {
            tracing::warn!("URI upstream tidak valid untuk {path_and_query:?}: {e}");
            return bad_gateway();
        }
    };
    // Klien HTTP/2 tidak mengirim header Host; pertahankan host aslinya untuk FastAPI.
    if !parts.headers.contains_key(HOST) {
        if let Some(authority) = parts.uri.authority().and_then(|a| HeaderValue::from_str(a.as_str()).ok()) {
            parts.headers.insert(HOST, authority);
        }
    }
    strip_hop_by_hop(&mut parts.headers);
    for name in ["x-forwarded-for", "x-forwarded-proto", "forwarded"] {
        parts.headers.remove(name);
    }
    parts.headers.insert("x-forwarded-for", HeaderValue::from_str(&client.ip.to_string()).expect("IP valid"));
    parts.headers.insert("x-forwarded-proto", HeaderValue::from_str(&client.proto).expect("proto valid"));
    parts.uri = uri;
    parts.version = Version::HTTP_11;

    match up.request(Request::from_parts(parts, body)).await {
        Ok(resp) => {
            let (mut parts, body) = resp.into_parts();
            strip_hop_by_hop(&mut parts.headers);
            Response::from_parts(parts, Body::new(body))
        }
        Err(e) => {
            tracing::warn!("FastAPI tidak bisa dihubungi: {e:?}");
            bad_gateway()
        }
    }
}

async fn handle(State(state): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request<Body>) -> Response<Body> {
    let preflight = is_preflight(req.headers());
    match decide(req.method(), req.uri().path(), preflight, &state.cfg.rust_routes) {
        Decision::Native(route) => respond(route, &state.cfg, req.headers()),
        Decision::Preflight(_) | Decision::ApiPreflight => cors_preflight(&state.cfg.cors_origins, req.headers()),
        Decision::Api(m) if state.api.is_some() => {
            let api = state.api.as_ref().unwrap();
            let client = resolve_client(peer.ip(), req.headers(), &state.cfg.trusted_proxies);
            let req_headers = req.headers().clone();
            let (mut resp, cors) = kioku_api::handle(api, m, req, client.ip).await;
            if cors {
                cors_simple(&state.cfg.cors_origins, &req_headers, resp.headers_mut());
            }
            resp
        }
        Decision::Api(_) | Decision::Proxy => {
            let client = resolve_client(peer.ip(), req.headers(), &state.cfg.trusted_proxies);
            forward(&state.upstream, &state.cfg.upstream_url, req, &client).await
        }
    }
}

pub fn app(state: AppState) -> Router {
    Router::new().fallback(handle).with_state(state)
}
