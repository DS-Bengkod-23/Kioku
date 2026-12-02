//! Durasi audio, persis urutan `_get_duration` di ml/transcribe.py:
//! 1. libsndfile (`frames / samplerate`) — library dan versi yang sama dengan soundfile Python (1.2.2);
//! 2. kalau gagal: `ffprobe -show_entries format=duration`;
//! 3. kalau gagal juga: 0.0 (timestamp segmen lalu jatuh ke 0,5 dtk per kalimat).

use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;

#[repr(C)]
#[derive(Default)]
struct SfInfo {
    frames: i64,
    samplerate: c_int,
    channels: c_int,
    format: c_int,
    sections: c_int,
    seekable: c_int,
}

const SFM_READ: c_int = 0x10;

#[link(name = "sndfile")]
extern "C" {
    fn sf_open(path: *const c_char, mode: c_int, info: *mut SfInfo) -> *mut c_void;
    fn sf_close(sndfile: *mut c_void) -> c_int;
}

/// `len(sf.SoundFile(path)) / samplerate`, atau None kalau libsndfile tidak bisa membukanya.
pub fn soundfile_duration(path: &Path) -> Option<f64> {
    let c_path = CString::new(path.to_str()?).ok()?;
    let mut info = SfInfo::default();
    // SAFETY: c_path hidup selama panggilan; info adalah struct SF_INFO milik kita.
    let handle = unsafe { sf_open(c_path.as_ptr(), SFM_READ, &mut info) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: handle bukan null dan hanya ditutup sekali.
    unsafe { sf_close(handle) };
    if info.samplerate <= 0 {
        return None;
    }
    Some(info.frames as f64 / info.samplerate as f64)
}

pub async fn ffprobe_duration(path: &Path) -> Option<f64> {
    let out = tokio::process::Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(path)
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    // float(result.stdout.strip()) Python
    String::from_utf8(out.stdout).ok()?.trim().parse::<f64>().ok()
}

pub async fn audio_duration(path: &Path) -> f64 {
    if let Some(d) = soundfile_duration(path) {
        return d;
    }
    if let Some(d) = ffprobe_duration(path).await {
        return d;
    }
    tracing::warn!(
        path = %path.display(),
        "Gagal membaca durasi audio (libsndfile & ffprobe gagal) — timestamp segmen akan fallback ke 0.5 detik/kalimat."
    );
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(seconds: f64, rate: u32) -> Vec<u8> {
        let frames = (seconds * rate as f64) as u32;
        let data_len = frames * 2;
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + data_len).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes()); // PCM
        v.extend_from_slice(&1u16.to_le_bytes()); // mono
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&(rate * 2).to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&data_len.to_le_bytes());
        v.resize(v.len() + data_len as usize, 0);
        v
    }

    #[tokio::test]
    async fn wav_duration_comes_from_libsndfile() {
        let dir = std::env::temp_dir().join(format!("kioku-dur-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.wav");
        std::fs::write(&p, wav(2.0, 16000)).unwrap();
        assert_eq!(soundfile_duration(&p), Some(2.0));
        assert_eq!(audio_duration(&p).await, 2.0);
    }

    #[tokio::test]
    async fn m4a_falls_back_to_ffprobe() {
        let p = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../backend/tests/fixtures/tiny.m4a"));
        assert_eq!(soundfile_duration(p), None, "libsndfile tidak membaca m4a, sama seperti di Python");
        assert_eq!(audio_duration(p).await, 1.0);
    }

    #[tokio::test]
    async fn unreadable_file_is_zero() {
        let p = std::env::temp_dir().join(format!("kioku-dur-{}.bin", uuid::Uuid::new_v4()));
        std::fs::write(&p, b"bukan audio").unwrap();
        assert_eq!(audio_duration(&p).await, 0.0);
    }
}
