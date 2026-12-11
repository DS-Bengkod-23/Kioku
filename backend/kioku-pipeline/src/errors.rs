//! Error pipeline: JENIS (menentukan retry atau tidak) + PESAN (disimpan ke
//! `recordings.error_message`, dibentuk sama dengan teks Python).

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// Input tidak bisa diproses: file audio lokal tidak ada, atau ekstensi tidak didukung.
    /// (Python: PermanentMLError dari `transcribe()`.)
    InputInvalid,
    /// Gemini menolak request dengan HTTP 4xx selain 429 (API key salah, request tidak valid).
    /// (Python: `genai_errors.ClientError` → PermanentMLError.)
    ProviderRejected { status: u16 },
    /// Gemini menolak karena kuota/rate limit (HTTP 429). PERUBAHAN DISENGAJA dari Python
    /// (keputusan user 2026-12-02): Python menganggapnya permanen, worker Rust mencoba ulang
    /// dengan backoff karena batas per menit bisa pulih sendiri.
    RateLimited,
    /// Gemini menjawab 200 tapi tanpa teks: diblokir safety filter / prompt diblokir.
    /// (Python: PermanentMLError "tidak mengembalikan teks/hasil".)
    ProviderNoText,
    /// Gemini bermasalah di sisinya: HTTP 5xx, file berstatus FAILED, terlalu lama PROCESSING,
    /// protokol upload tidak selesai. (Python: RuntimeError "Gemini STT gagal: …".)
    ProviderFailed,
    /// Jaringan putus atau timeout HTTP. (Python: RuntimeError dari httpx.)
    Network,
    /// Gemini menjawab, tapi isinya bukan JSON valid / tidak sesuai skema / tanpa segmen.
    /// (Python: ValueError.)
    BadOutput,
    /// Database atau storage (MinIO/R2) gagal. (Python: exception biasa dari SQLAlchemy/boto3.)
    Infra,
    /// Satu percobaan melewati `PIPELINE_SOFT_TIME_LIMIT_SECONDS`. (Python: SoftTimeLimitExceeded.)
    TimeLimit,
    /// Kunci rekaman sudah diambil percobaan lain (kunci sempat habis, mis. laptop tidur).
    /// Percobaan ini berhenti tanpa menulis apa pun; tidak ada padanan di Python.
    LeaseLost,
}

#[derive(Debug, Clone)]
pub struct PipelineError {
    pub kind: ErrorKind,
    pub message: String,
}

impl PipelineError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

impl fmt::Display for PipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PipelineError {}

/// Apakah error ini PERMANEN (rekaman langsung ditandai `failed`, tanpa retry)?
/// `false` = boleh dicoba ulang sampai `PIPELINE_MAX_RETRIES` dengan jeda backoff.
pub fn is_permanent(kind: &ErrorKind) -> bool {
    // Sama dengan Python: input tidak valid, ClientError Gemini, dan respons tanpa teks langsung
    // gagal. Bedanya hanya 429 (RateLimited): dicoba ulang, lihat ErrorKind::RateLimited.
    matches!(kind, ErrorKind::InputInvalid | ErrorKind::ProviderRejected { .. } | ErrorKind::ProviderNoText)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permanent_errors_match_python() {
        assert!(is_permanent(&ErrorKind::InputInvalid));
        assert!(is_permanent(&ErrorKind::ProviderRejected { status: 400 }));
        assert!(is_permanent(&ErrorKind::ProviderNoText));
        for retryable in [
            ErrorKind::RateLimited,
            ErrorKind::ProviderFailed,
            ErrorKind::Network,
            ErrorKind::BadOutput,
            ErrorKind::Infra,
            ErrorKind::TimeLimit,
        ] {
            assert!(!is_permanent(&retryable), "{retryable:?} harus dicoba ulang");
        }
    }
}

/// `raw[:500]` Python: 500 karakter (code point) pertama, bukan 500 byte.
pub fn py_prefix(raw: &str, n: usize) -> String {
    raw.chars().take(n).collect()
}
