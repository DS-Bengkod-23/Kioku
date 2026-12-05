//! Test integrasi gateway: upstream tiruan (axum / TCP mentah) dan gateway asli, keduanya
//! di port acak dalam proses test ini.

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::Router;
use futures_util::StreamExt;
use kioku_gateway::config::{Config, PublicConfig};
use kioku_gateway::proxy::{app, build_upstream, AppState};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const BIG: usize = 64 * 1024 * 1024;

fn test_config(upstream: SocketAddr, pool_idle: Duration) -> Config {
    Config {
        rust_routes: vec![],
        upstream_url: format!("http://{upstream}"),
        upstream_connect_timeout: Duration::from_secs(2),
        upstream_pool_idle: pool_idle,
        trusted_proxies: vec![],
        app_env: "test".into(),
        cors_origins: vec!["http://allowed.test".into()],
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
    }
}

async fn serve(router: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
    });
    addr
}

async fn spawn_gateway(cfg: Config) -> SocketAddr {
    let upstream = build_upstream(&cfg);
    serve(app(AppState { cfg: Arc::new(cfg), upstream, api: None })).await
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap()
}

fn header(h: &HeaderMap, name: &str) -> String {
    h.get(name).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default()
}

/// Checksum sederhana (FNV-1a) — cukup untuk memastikan byte sampai utuh dan berurutan.
fn fnv(acc: u64, data: &[u8]) -> u64 {
    data.iter().fold(acc, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}
const FNV0: u64 = 0xcbf29ce484222325;

fn pattern(i: usize) -> u8 {
    (i % 251) as u8
}

/// Upstream yang menjawab dengan apa yang ia terima.
fn echo_upstream() -> Router {
    async fn echo(req: Request) -> Response {
        let h = req.headers();
        let body = serde_json::json!({
            "method": req.method().as_str(),
            "uri": req.uri().to_string(),
            "host": header(h, "host"),
            "xff": h.get_all("x-forwarded-for").iter().map(|v| v.to_str().unwrap().to_string()).collect::<Vec<_>>(),
            "xfp": header(h, "x-forwarded-proto"),
            "forwarded": header(h, "forwarded"),
            "x_rahasia": header(h, "x-rahasia"),
            "connection": header(h, "connection"),
        });
        Response::builder()
            .status(StatusCode::CREATED)
            .header("set-cookie", "a=1")
            .header("set-cookie", "b=2")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }
    async fn redirect() -> Response {
        (StatusCode::TEMPORARY_REDIRECT, [("location", "http://kioku.test/tujuan")]).into_response()
    }
    async fn count(req: Request) -> String {
        let mut stream = req.into_body().into_data_stream();
        let (mut n, mut h) = (0usize, FNV0);
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.unwrap();
            n += chunk.len();
            h = fnv(h, &chunk);
        }
        format!("{n} {h}")
    }
    async fn big() -> Body {
        let chunks = (0..BIG / 65536).map(|c| {
            Ok::<_, std::io::Error>(bytes::Bytes::from((0..65536).map(|i| pattern(c * 65536 + i)).collect::<Vec<u8>>()))
        });
        Body::from_stream(futures_util::stream::iter(chunks))
    }
    Router::new()
        .route("/redirect", get(redirect))
        .route("/count", any(count))
        .route("/big", get(big))
        .fallback(echo)
}

#[tokio::test]
async fn passes_status_headers_body_and_query() {
    let up = serve(echo_upstream()).await;
    let gw = spawn_gateway(test_config(up, Duration::from_secs(3))).await;
    let path = "/api/v1/check-in/%E2%9C%93?q=a%20b&q=c";
    let resp = client().post(format!("http://{gw}{path}")).body("isi").send().await.unwrap();
    assert_eq!(resp.status(), 201);
    let cookies: Vec<_> = resp.headers().get_all("set-cookie").iter().map(|v| v.to_str().unwrap()).collect();
    assert_eq!(cookies, vec!["a=1", "b=2"]);
    let seen: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(seen["method"], "POST");
    assert_eq!(seen["uri"], path);
}

#[tokio::test]
async fn does_not_follow_redirects_and_keeps_host() {
    let up = serve(echo_upstream()).await;
    let gw = spawn_gateway(test_config(up, Duration::from_secs(3))).await;
    let resp = client().get(format!("http://{gw}/redirect")).header("host", "kioku.test").send().await.unwrap();
    assert_eq!(resp.status(), 307);
    assert_eq!(header(resp.headers(), "location"), "http://kioku.test/tujuan");
    let seen: serde_json::Value =
        client().get(format!("http://{gw}/x")).header("host", "kioku.test").send().await.unwrap().json().await.unwrap();
    assert_eq!(seen["host"], "kioku.test");
}

#[tokio::test]
async fn overwrites_forwarded_headers() {
    let up = serve(echo_upstream()).await;
    let gw = spawn_gateway(test_config(up, Duration::from_secs(3))).await;
    let seen: serde_json::Value = client()
        .get(format!("http://{gw}/x"))
        .header("x-forwarded-for", "6.6.6.6")
        .header("x-forwarded-proto", "https")
        .header("forwarded", "for=6.6.6.6")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(seen["xff"], serde_json::json!(["127.0.0.1"]));
    assert_eq!(seen["xfp"], "http");
    assert_eq!(seen["forwarded"], "");
}

#[tokio::test]
async fn strips_hop_by_hop() {
    let up = serve(echo_upstream()).await;
    let gw = spawn_gateway(test_config(up, Duration::from_secs(3))).await;
    let seen: serde_json::Value = client()
        .get(format!("http://{gw}/x"))
        .header("connection", "x-rahasia")
        .header("x-rahasia", "1")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(seen["x_rahasia"], "");
    assert_ne!(seen["connection"], "x-rahasia");
}

#[tokio::test]
async fn streams_large_body_without_buffering() {
    let up = serve(echo_upstream()).await;
    let gw = spawn_gateway(test_config(up, Duration::from_secs(3))).await;

    // Upload tanpa content-length (chunked), dibangkitkan sedikit-sedikit.
    let chunks = (0..BIG / 65536).map(|c| {
        Ok::<_, std::io::Error>(bytes::Bytes::from((0..65536).map(|i| pattern(c * 65536 + i)).collect::<Vec<u8>>()))
    });
    let body = reqwest::Body::wrap_stream(futures_util::stream::iter(chunks));
    let got = client().put(format!("http://{gw}/count")).body(body).send().await.unwrap().text().await.unwrap();
    let want = fnv(FNV0, &(0..BIG).map(pattern).collect::<Vec<u8>>());
    assert_eq!(got, format!("{BIG} {want}"));

    // Unduhan besar dari upstream.
    let mut stream = client().get(format!("http://{gw}/big")).send().await.unwrap().bytes_stream();
    let (mut n, mut h) = (0usize, FNV0);
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.unwrap();
        n += chunk.len();
        h = fnv(h, &chunk);
    }
    assert_eq!((n, h), (BIG, want));
}

#[tokio::test]
async fn returns_502_then_recovers() {
    let reserved = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let up_addr = reserved.local_addr().unwrap();
    drop(reserved);
    let gw = spawn_gateway(test_config(up_addr, Duration::from_secs(3))).await;

    let resp = client().get(format!("http://{gw}/x")).send().await.unwrap();
    assert_eq!(resp.status(), 502);
    assert_eq!(header(resp.headers(), "content-type"), "application/json");
    let body: serde_json::Value = resp.json().await.unwrap();
    assert!(body["detail"].as_str().unwrap().contains("tidak bisa dihubungi"), "{body}");

    let listener = TcpListener::bind(up_addr).await.unwrap();
    tokio::spawn(async move { axum::serve(listener, echo_upstream()).await.unwrap() });
    let resp = client().get(format!("http://{gw}/x")).send().await.unwrap();
    assert_eq!(resp.status(), 201);
}

#[tokio::test]
async fn survives_upstream_closing_idle_connection() {
    // Upstream mirip uvicorn: jawab keep-alive, lalu tutup koneksi yang idle setelah 1 dtk.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let up = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let mut seen = Vec::new();
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = sock.read(&mut buf).await.unwrap();
                    if n == 0 {
                        return;
                    }
                    seen.extend_from_slice(&buf[..n]);
                }
                sock.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok").await.unwrap();
                tokio::time::sleep(Duration::from_secs(1)).await;
                // drop = tutup socket
            });
        }
    });
    let gw = spawn_gateway(test_config(up, Duration::from_millis(500))).await;
    let c = client();
    assert_eq!(c.get(format!("http://{gw}/a")).send().await.unwrap().status(), 200);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(c.get(format!("http://{gw}/b")).send().await.unwrap().status(), 200);
}

#[tokio::test]
async fn native_routes_answered_by_gateway_when_enabled() {
    use kioku_gateway::routes::RouteGroup;
    let up = serve(echo_upstream()).await;
    let mut cfg = test_config(up, Duration::from_secs(3));
    cfg.rust_routes = vec![RouteGroup::Health, RouteGroup::Config];
    let gw = spawn_gateway(cfg).await;
    let c = client();

    let resp = c.get(format!("http://{gw}/health")).header("origin", "http://allowed.test").send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(header(resp.headers(), "content-type"), "application/json");
    assert_eq!(header(resp.headers(), "access-control-allow-origin"), "http://allowed.test");
    assert_eq!(resp.text().await.unwrap(), r#"{"status":"ok","env":"test"}"#);

    let resp = c.get(format!("http://{gw}/api/v1/config")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert!(resp.headers().get("access-control-allow-origin").is_none());
    assert!(resp.text().await.unwrap().starts_with(r#"{"max_upload_size_mb":200,"allowed_audio_formats":["mp3"]"#));

    let pre = c
        .request(reqwest::Method::OPTIONS, format!("http://{gw}/api/v1/config"))
        .header("origin", "http://allowed.test")
        .header("access-control-request-method", "GET")
        .send()
        .await
        .unwrap();
    assert_eq!(pre.status(), 200);
    assert_eq!(pre.text().await.unwrap(), "OK");

    // Tanpa Origin bukan preflight menurut Starlette → diteruskan ke FastAPI (upstream echo = 201).
    let no_origin = c
        .request(reqwest::Method::OPTIONS, format!("http://{gw}/api/v1/config"))
        .header("access-control-request-method", "GET")
        .send()
        .await
        .unwrap();
    assert_eq!(no_origin.status(), 201);
}
