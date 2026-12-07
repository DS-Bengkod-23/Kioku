//! Server tiruan in-process (`axum`) untuk pengujian integrasi Rust (pengganti `parity/mock_gemini`):
//! - Gemini Files API (`/upload/v1/files`, `/_upload/{id}`, `/v1/files/{id}`) & `generateContent`
//! - Google SSO Certs (`/oauth2/v1/certs`)
//! - Google OAuth Token (`/token`) & Google Calendar v3 Events (`/calendar/v3/calendars/primary/events...`)

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::Router;
use http::header::{CACHE_CONTROL, CONTENT_TYPE};
use http::{Method, Request, Response, StatusCode};
use http_body_util::BodyExt;
use kioku_common::pycompat::parse_qsl;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use uuid::Uuid;

const GOOGLE_KID: &str = "parity-kid-1";
const ACTION_ITEMS_MARKER: &str = "Ekstrak semua action item dari transkrip di atas";

#[derive(Clone, Debug)]
struct MockFile {
    mime_type: String,
    received: usize,
    state: String,
}

#[derive(Default)]
struct Inner {
    files: HashMap<String, MockFile>,
    upload_state: String,
    get_states: VecDeque<String>,
    generate: HashMap<String, VecDeque<Value>>,
    gemini_requests: Vec<Value>,
    gcal_requests: Vec<Value>,
    invalid_grant: bool,
    patch_404: bool,
}

#[derive(Clone)]
pub struct MockGoogle {
    pub addr: SocketAddr,
    cert_pem: Arc<String>,
    inner: Arc<Mutex<Inner>>,
}

impl MockGoogle {
    pub async fn start() -> Self {
        let cert_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../testdata/oracle/google_test_cert.pem");
        let cert_pem = Arc::new(std::fs::read_to_string(cert_path).expect("google_test_cert.pem"));
        let inner = Arc::new(Mutex::new(Inner {
            upload_state: "ACTIVE".into(),
            ..Inner::default()
        }));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mock = MockGoogle { addr, cert_pem, inner };
        let router = Router::new().fallback(dispatch).with_state(mock.clone());
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        mock
    }

    pub fn base_url(&self) -> String {
        format!("http://{}/", self.addr)
    }

    pub fn certs_url(&self) -> String {
        format!("http://{}/oauth2/v1/certs", self.addr)
    }

    pub fn token_url(&self) -> String {
        format!("http://{}/token", self.addr)
    }

    pub fn calendar_base_url(&self) -> String {
        format!("http://{}/calendar/v3", self.addr)
    }

    pub fn set_gemini_scenario(&self, transcribe_json: &str, summary_json: &str, action_items_json: &str) {
        let mut g = self.inner.lock().unwrap();
        g.files.clear();
        g.gemini_requests.clear();
        g.upload_state = "ACTIVE".into();
        g.get_states.clear();
        g.generate.clear();
        g.generate.insert("transcribe".into(), VecDeque::from([json!({"text": transcribe_json})]));
        g.generate.insert("summary".into(), VecDeque::from([json!({"text": summary_json})]));
        g.generate.insert("action_items".into(), VecDeque::from([json!({"text": action_items_json})]));
    }

    pub fn clear_gcal(&self) {
        let mut g = self.inner.lock().unwrap();
        g.gcal_requests.clear();
        g.invalid_grant = false;
        g.patch_404 = false;
    }

    pub fn gcal_requests(&self) -> Vec<Value> {
        self.inner.lock().unwrap().gcal_requests.clone()
    }
}

fn json_resp(status: StatusCode, val: Value) -> Response<Body> {
    let bytes = serde_json::to_vec(&val).unwrap();
    let mut r = Response::new(Body::from(bytes));
    *r.status_mut() = status;
    r.headers_mut().insert(CONTENT_TYPE, "application/json".parse().unwrap());
    r
}

fn file_json(addr: SocketAddr, id: &str, f: &MockFile) -> Value {
    json!({
        "name": format!("files/{id}"),
        "uri": format!("http://{addr}/v1/files/{id}"),
        "mimeType": f.mime_type,
        "sizeBytes": f.received.to_string(),
        "state": f.state,
    })
}

async fn dispatch(State(mock): State<MockGoogle>, req: Request<Body>) -> Response<Body> {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let headers = req.headers().clone();
    let raw = req.into_body().collect().await.unwrap().to_bytes();

    if method == Method::GET && path == "/oauth2/v1/certs" {
        let mut r = json_resp(StatusCode::OK, json!({ GOOGLE_KID: *mock.cert_pem }));
        r.headers_mut().insert(CACHE_CONTROL, "public, max-age=3600".parse().unwrap());
        return r;
    }

    if method == Method::POST && path == "/upload/v1/files" {
        let body: Value = serde_json::from_slice(&raw).unwrap_or_else(|_| json!({}));
        let mime = headers
            .get("x-goog-upload-header-content-type")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
            .or_else(|| body["file"]["mimeType"].as_str().map(str::to_string))
            .unwrap_or_else(|| "audio/wav".into());
        let id = Uuid::new_v4().simple().to_string()[..12].to_string();
        {
            let mut g = mock.inner.lock().unwrap();
            g.files.insert(id.clone(), MockFile { mime_type: mime, received: 0, state: "PROCESSING".into() });
            g.gemini_requests.push(json!({"kind": "upload_start", "path": path}));
        }
        let mut r = json_resp(StatusCode::OK, json!({}));
        r.headers_mut()
            .insert("x-goog-upload-url", format!("http://{}/_upload/{id}", mock.addr).parse().unwrap());
        return r;
    }

    if let Some(id) = path.strip_prefix("/_upload/") {
        if method == Method::POST {
            let cmd = headers.get("x-goog-upload-command").and_then(|v| v.to_str().ok()).unwrap_or("");
            let mut g = mock.inner.lock().unwrap();
            let upload_state = g.upload_state.clone();
            let f = g.files.get_mut(id).expect("file_id harus terdaftar");
            f.received += raw.len();
            if !cmd.contains("finalize") {
                let mut r = Response::new(Body::empty());
                r.headers_mut().insert("x-goog-upload-status", "active".parse().unwrap());
                return r;
            }
            f.state = upload_state;
            let fj = file_json(mock.addr, id, f);
            let mut r = json_resp(StatusCode::OK, json!({"file": fj}));
            r.headers_mut().insert("x-goog-upload-status", "final".parse().unwrap());
            return r;
        }
    }

    if let Some(id) = path.strip_prefix("/v1/files/") {
        if method == Method::GET {
            let mut g = mock.inner.lock().unwrap();
            let next_state = g.get_states.pop_front();
            let f = g.files.get_mut(id).expect("file_id ada");
            if let Some(st) = next_state {
                f.state = st;
            }
            return json_resp(StatusCode::OK, file_json(mock.addr, id, f));
        }
        if method == Method::DELETE {
            let mut g = mock.inner.lock().unwrap();
            g.files.remove(id);
            g.gemini_requests.push(json!({"kind": "delete_file", "id": id}));
            return json_resp(StatusCode::OK, json!({}));
        }
    }

    if method == Method::POST && path.starts_with("/v1/models/") {
        let body: Value = serde_json::from_slice(&raw).unwrap();
        let parts = body["contents"][0]["parts"].as_array().cloned().unwrap_or_default();
        let prompt: String = parts.iter().filter_map(|p| p["text"].as_str()).collect();
        let kind = if parts.iter().any(|p| p.get("fileData").is_some() || p.get("file_data").is_some()) {
            "transcribe"
        } else if prompt.contains(ACTION_ITEMS_MARKER) {
            "action_items"
        } else {
            "summary"
        };

        let spec = {
            let mut g = mock.inner.lock().unwrap();
            g.gemini_requests.push(json!({"kind": kind, "prompt": prompt}));
            let q = g.generate.get_mut(kind);
            match q {
                Some(queue) if queue.len() > 1 => queue.pop_front().unwrap(),
                Some(queue) if !queue.is_empty() => queue[0].clone(),
                _ => json!({"status": 500, "error": {"code": 500, "message": "skenario kosong"}}),
            }
        };
        if let Some(code) = spec["status"].as_u64() {
            return json_resp(StatusCode::from_u16(code as u16).unwrap(), json!({"error": spec["error"]}));
        }
        return json_resp(
            StatusCode::OK,
            json!({
                "candidates": [{
                    "content": { "parts": [{ "text": spec["text"] }], "role": "model" },
                    "finishReason": "STOP"
                }]
            }),
        );
    }

    if method == Method::POST && path == "/token" {
        let form: HashMap<String, String> = parse_qsl(&String::from_utf8_lossy(&raw)).into_iter().collect();
        {
            let mut g = mock.inner.lock().unwrap();
            g.gcal_requests.push(json!({"method": "POST", "path": "/token", "form": form}));
            if g.invalid_grant {
                return json_resp(StatusCode::BAD_REQUEST, json!({"error": "invalid_grant"}));
            }
        }
        if form.get("grant_type").map(String::as_str) == Some("authorization_code") {
            let code = form.get("code").cloned().unwrap_or_default();
            if code.starts_with("bad") {
                return json_resp(StatusCode::BAD_REQUEST, json!({"error": "invalid_grant"}));
            }
            let mut out = json!({"access_token": format!("acc-{code}"), "expires_in": 3599, "token_type": "Bearer"});
            if !code.starts_with("norefresh") {
                out["refresh_token"] = json!(format!("ref-{code}"));
            }
            return json_resp(StatusCode::OK, out);
        }
        let rt = form.get("refresh_token").cloned().unwrap_or_default();
        return json_resp(StatusCode::OK, json!({"access_token": format!("acc-{rt}"), "expires_in": 3599, "token_type": "Bearer"}));
    }

    if path.starts_with("/calendar/v3/calendars/primary/events") {
        let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("");
        let body: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
        let patch_404 = {
            let mut g = mock.inner.lock().unwrap();
            g.gcal_requests.push(json!({"method": method.as_str(), "path": path, "auth": auth, "body": body}));
            g.patch_404
        };
        if method == Method::POST {
            let mut h = Sha256::new();
            h.update(auth.as_bytes());
            let hex = format!("{:x}", h.finalize());
            return json_resp(StatusCode::OK, json!({"id": format!("evt-{}", &hex[..10]), "status": "confirmed"}));
        }
        if method == Method::PATCH {
            if patch_404 {
                return json_resp(StatusCode::NOT_FOUND, json!({"error": {"code": 404, "message": "Not Found"}}));
            }
            let id = path.rsplit('/').next().unwrap_or("evt");
            return json_resp(StatusCode::OK, json!({"id": id, "status": "confirmed"}));
        }
        if method == Method::DELETE {
            let mut r = Response::new(Body::empty());
            *r.status_mut() = StatusCode::NO_CONTENT;
            return r;
        }
    }

    json_resp(StatusCode::NOT_FOUND, json!({"detail": "Mock Not Found"}))
}
