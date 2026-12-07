//! Klien Gemini minimal, meniru request SDK Python google-genai 3.6.1 yang dipakai Kioku.
//!
//! Detail yang ditiru (diverifikasi lewat server tiruan parity/mock_gemini):
//! - versi API `v1` (default SDK, dengan atau tanpa base_url);
//! - upload resumable: body pembuka `{"file": {"mime_type", "size_bytes"}}`, potongan 8 MiB,
//!   potongan terakhir "upload, finalize";
//! - bagian file di generateContent: `{"fileData": {"file_uri", "mime_type"}}`;
//! - teks respons = gabungan part teks kandidat pertama (part `thought` dilewati);
//! - tidak ada retry internal (SDK tanpa retry_options = 1 percobaan).

use crate::errors::{ErrorKind, PipelineError};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncReadExt;

const API_VERSION: &str = "v1";
// Ukuran potongan upload = konstanta internal SDK google-genai (`_api_client.py`: CHUNK_SIZE),
// bagian protokol upload, bukan setelan. Jumlah percobaan saat header status upload tidak ada
// (SDK: MAX_RETRY_COUNT=3, jeda 1 × 2^n dtk) datang dari `GEMINI_UPLOAD_STATUS_RETRIES`, default 3
// = SDK, supaya kedua engine tetap berperilaku sama (test paritas).
const CHUNK_SIZE: usize = 8 * 1024 * 1024;

#[derive(Clone)]
pub struct Gemini {
    http: reqwest::Client,
    base: String,
    api_key: String,
    model: String,
    upload_status_retries: u32,
}

#[derive(Debug, Clone)]
pub struct FileInfo {
    pub name: String,
    pub uri: String,
    pub mime_type: String,
    pub state: String,
    pub error: Option<Value>,
}

/// Kenapa panggilan Gemini gagal; pesan akhirnya disusun pemanggil (transcribe/extract)
/// dengan awalan Python yang berbeda.
#[derive(Debug)]
pub enum CallError {
    /// HTTP error: `"{code} {status}. {body}"`. Awalannya sama dengan `str(APIError)` SDK;
    /// body ditulis mentah (JSON), bukan repr dict Python seperti SDK.
    Http { code: u16, text: String },
    Network(String),
    Protocol(String),
}

impl CallError {
    pub fn text(&self) -> &str {
        match self {
            CallError::Http { text, .. } | CallError::Network(text) | CallError::Protocol(text) => text,
        }
    }
}

/// Teks respons generateContent, atau alasan kenapa tidak ada teks.
pub enum Generated {
    Text(String),
    /// `candidates` kosong → `prompt_feedback.block_reason` (format enum Python, mis. "BlockedReason.SAFETY")
    Blocked(String),
    /// kandidat ada tapi tanpa teks → (finish_reason, finish_message) dalam format Python
    NoText(String, String),
}

fn py_enum(type_name: &str, v: Option<&Value>) -> String {
    match v.and_then(Value::as_str) {
        Some(s) => format!("{type_name}.{s}"),
        None => "None".to_string(),
    }
}

impl Gemini {
    pub fn new(base_url: &str, api_key: &str, model: &str, upload_status_retries: u32) -> Self {
        let base = if base_url.ends_with('/') { base_url.to_string() } else { format!("{base_url}/") };
        // SDK: nama model tanpa awalan diberi "models/"
        let model = if model.starts_with("models/") || model.starts_with("tunedModels/") {
            model.to_string()
        } else {
            format!("models/{model}")
        };
        Self { http: reqwest::Client::new(), base, api_key: api_key.to_string(), model, upload_status_retries }
    }

    async fn check(resp: reqwest::Response) -> Result<reqwest::Response, CallError> {
        let code = resp.status();
        if code.is_success() {
            return Ok(resp);
        }
        let body = resp.text().await.unwrap_or_default();
        let status = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| v["error"]["status"].as_str().map(str::to_string))
            .unwrap_or_else(|| "None".to_string());
        Err(CallError::Http { code: code.as_u16(), text: format!("{} {}. {}", code.as_u16(), status, body) })
    }

    fn net(e: reqwest::Error) -> CallError {
        CallError::Network(e.to_string())
    }

    fn file_info(v: &Value) -> FileInfo {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        FileInfo {
            name: s("name"),
            uri: s("uri"),
            mime_type: s("mimeType"),
            state: s("state"),
            error: v.get("error").cloned(),
        }
    }

    /// `client.files.upload(file=path, config=UploadFileConfig(mimeType=mime))`, dibaca bertahap dari disk.
    pub async fn upload_file(&self, path: &Path, mime: &str, timeout: Duration) -> Result<FileInfo, CallError> {
        let size = tokio::fs::metadata(path).await.map_err(|e| CallError::Protocol(e.to_string()))?.len();
        let start = self
            .http
            .post(format!("{}upload/{API_VERSION}/files", self.base))
            .timeout(timeout)
            .header("x-goog-api-key", &self.api_key)
            .header("X-Goog-Upload-Protocol", "resumable")
            .header("X-Goog-Upload-Command", "start")
            .header("X-Goog-Upload-Header-Content-Length", size.to_string())
            .header("X-Goog-Upload-Header-Content-Type", mime)
            .json(&json!({"file": {"mime_type": mime, "size_bytes": size}}))
            .send()
            .await
            .map_err(Self::net)?;
        let start = Self::check(start).await?;
        let upload_url = start
            .headers()
            .get("x-goog-upload-url")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
            .ok_or_else(|| {
                CallError::Protocol(
                    "'Failed to create file. Upload URL was not returned from the create file request.'".into(),
                )
            })?;

        let mut file = tokio::fs::File::open(path).await.map_err(|e| CallError::Protocol(e.to_string()))?;
        let mut offset: u64 = 0;
        let mut buf = vec![0u8; CHUNK_SIZE];
        loop {
            let mut filled = 0;
            while filled < CHUNK_SIZE {
                let n = file.read(&mut buf[filled..]).await.map_err(|e| CallError::Protocol(e.to_string()))?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            let command = if offset + filled as u64 >= size { "upload, finalize" } else { "upload" };
            let mut attempt = 0;
            let resp = loop {
                let resp = self
                    .http
                    .post(&upload_url)
                    .timeout(timeout)
                    .header("X-Goog-Upload-Command", command)
                    .header("X-Goog-Upload-Offset", offset.to_string())
                    .body(buf[..filled].to_vec())
                    .send()
                    .await
                    .map_err(Self::net)?;
                // SDK mencoba ulang (1, 2, 4 dtk) hanya kalau header status tidak ada sama sekali.
                if resp.headers().contains_key("x-goog-upload-status") || attempt + 1 >= self.upload_status_retries {
                    break resp;
                }
                tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
                attempt += 1;
            };
            offset += filled as u64;
            let status = resp
                .headers()
                .get("x-goog-upload-status")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            if status != "active" {
                let resp = Self::check(resp).await?;
                if status != "final" {
                    return Err(CallError::Protocol("Failed to upload file: Upload status is not finalized.".into()));
                }
                let body: Value = resp.json().await.map_err(Self::net)?;
                return Ok(Self::file_info(&body["file"]));
            }
            if offset >= size {
                return Err(CallError::Protocol(
                    "All content has been uploaded, but the upload status is not finalized.".into(),
                ));
            }
        }
    }

    pub async fn get_file(&self, name: &str, timeout: Duration) -> Result<FileInfo, CallError> {
        let resp = self
            .http
            .get(format!("{}{API_VERSION}/{name}", self.base))
            .timeout(timeout)
            .header("x-goog-api-key", &self.api_key)
            .send()
            .await
            .map_err(Self::net)?;
        let body: Value = Self::check(resp).await?.json().await.map_err(Self::net)?;
        Ok(Self::file_info(&body))
    }

    pub async fn delete_file(&self, name: &str, timeout: Duration) -> Result<(), CallError> {
        let resp = self
            .http
            .delete(format!("{}{API_VERSION}/{name}", self.base))
            .timeout(timeout)
            .header("x-goog-api-key", &self.api_key)
            .send()
            .await
            .map_err(Self::net)?;
        Self::check(resp).await.map(|_| ())
    }

    /// `client.models.generate_content(model, contents, GenerateContentConfig(response_mime_type="application/json"))`.
    pub async fn generate(&self, parts: Vec<Value>, timeout: Duration) -> Result<Generated, CallError> {
        let resp = self
            .http
            .post(format!("{}{API_VERSION}/{}:generateContent", self.base, self.model))
            .timeout(timeout)
            .header("x-goog-api-key", &self.api_key)
            .json(&json!({
                "contents": [{"parts": parts, "role": "user"}],
                "generationConfig": {"responseMimeType": "application/json"},
            }))
            .send()
            .await
            .map_err(Self::net)?;
        let body: Value = Self::check(resp).await?.json().await.map_err(Self::net)?;
        let candidates = body["candidates"].as_array().cloned().unwrap_or_default();
        let Some(first) = candidates.first() else {
            return Ok(Generated::Blocked(py_enum("BlockedReason", body["promptFeedback"].get("blockReason"))));
        };
        let texts: Vec<&str> = first["content"]["parts"]
            .as_array()
            .map(|parts| {
                parts
                    .iter()
                    .filter(|p| p["thought"].as_bool() != Some(true))
                    .filter_map(|p| p["text"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        // Python: `if not response.text` — None (tanpa part teks) maupun "" sama-sama "tanpa teks".
        let text = texts.concat();
        if text.is_empty() {
            let finish_message = first["finishMessage"].as_str().map(str::to_string).unwrap_or_else(|| "None".into());
            return Ok(Generated::NoText(py_enum("FinishReason", first.get("finishReason")), finish_message));
        }
        Ok(Generated::Text(text))
    }
}

/// Bagian file untuk generateContent, persis bentuk kiriman SDK Python.
pub fn file_part(file: &FileInfo) -> Value {
    json!({"fileData": {"file_uri": file.uri, "mime_type": file.mime_type}})
}

pub fn text_part(text: &str) -> Value {
    json!({"text": text})
}

/// Kategori error HTTP: 429 = kuota/rate limit (dicoba ulang), 4xx lain = ClientError SDK
/// (permanen), 5xx = ServerError.
pub fn http_kind(err: &CallError) -> ErrorKind {
    match err {
        CallError::Http { code: 429, .. } => ErrorKind::RateLimited,
        CallError::Http { code, .. } if (400..500).contains(code) => ErrorKind::ProviderRejected { status: *code },
        CallError::Http { .. } | CallError::Protocol(_) => ErrorKind::ProviderFailed,
        CallError::Network(_) => ErrorKind::Network,
    }
}

impl From<(ErrorKind, String)> for PipelineError {
    fn from((kind, message): (ErrorKind, String)) -> Self {
        PipelineError::new(kind, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http(code: u16) -> CallError {
        CallError::Http { code, text: String::new() }
    }

    #[test]
    fn http_errors_map_to_kinds() {
        assert_eq!(http_kind(&http(429)), ErrorKind::RateLimited);
        assert_eq!(http_kind(&http(400)), ErrorKind::ProviderRejected { status: 400 });
        assert_eq!(http_kind(&http(403)), ErrorKind::ProviderRejected { status: 403 });
        assert_eq!(http_kind(&http(500)), ErrorKind::ProviderFailed);
        assert_eq!(http_kind(&CallError::Network("x".into())), ErrorKind::Network);
    }
}
