//! Aturan sesi rekam langsung yang dipakai endpoint (gateway) dan worker (finalize/sweep), sama
//! dengan `backend/app/services/recording_session.py`.

use uuid::Uuid;

pub const RECORDING: &str = "recording";
pub const FINALIZING: &str = "finalizing";
pub const FINALIZED: &str = "finalized";
pub const FAILED: &str = "failed";
pub const ABANDONED: &str = "abandoned";

/// `EXT_BY_MIME`: tipe dasar yang didukung → ekstensi berkas input ffmpeg.
pub fn ext_for_mime(mime: &str) -> Option<&'static str> {
    match mime {
        "audio/webm" => Some("webm"),
        "audio/ogg" => Some("ogg"),
        "audio/mp4" => Some("mp4"),
        _ => None,
    }
}

/// `chunk_prefix`: akhiran "/" supaya awalan satu sesi tidak mengambil sesi lain.
pub fn chunk_prefix(session_id: Uuid) -> String {
    format!("recording-sessions/{session_id}/")
}

/// `chunk_key`: `{prefix}{index:06d}`.
pub fn chunk_key(session_id: Uuid, index: i64) -> String {
    format!("{}{}", chunk_prefix(session_id), py_06d(index))
}

/// `f"{index:06d}"` (indeks negatif tidak pernah sampai ke sini; tetap ditiru: `-00001`).
fn py_06d(i: i64) -> String {
    if i < 0 {
        format!("-{:05}", -i)
    } else {
        format!("{i:06}")
    }
}

/// `max_chunk_count`: batas durasi / panjang potongan + toleransi persen, dibulatkan ke atas
/// dengan aritmetika integer.
pub fn max_chunk_count(max_hours: i64, tolerance_percent: i64, chunk_seconds: i64) -> i64 {
    let numerator = max_hours * 3600 * (100 + tolerance_percent);
    let denominator = chunk_seconds * 100;
    -((-numerator).div_euclid(denominator))
}

/// `contiguous_prefix_length`: panjang deret berurutan tanpa celah mulai dari 0.
pub fn contiguous_prefix_length(indices: &std::collections::BTreeSet<i64>) -> i64 {
    let mut n = 0;
    while indices.contains(&n) {
        n += 1;
    }
    n
}

/// Indeks dari kunci objek potongan (`int(key.rsplit("/", 1)[1])`).
pub fn index_of_key(key: &str) -> Option<i64> {
    key.rsplit('/').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_chunk_count_rounds_up_with_integers() {
        // 2 jam, toleransi 10%, potongan 10 dtk: 7200*110/1000 = 792
        assert_eq!(max_chunk_count(2, 10, 10), 792);
        // 1 jam, toleransi 0%, potongan 7 dtk: ceil(3600/7) = 515
        assert_eq!(max_chunk_count(1, 0, 7), 515);
    }

    #[test]
    fn contiguous_prefix_stops_at_first_gap() {
        let set = |v: &[i64]| v.iter().copied().collect();
        assert_eq!(contiguous_prefix_length(&set(&[0, 1, 2, 4])), 3);
        assert_eq!(contiguous_prefix_length(&set(&[1, 2])), 0);
        assert_eq!(contiguous_prefix_length(&set(&[])), 0);
    }

    #[test]
    fn chunk_keys_are_zero_padded() {
        let id = Uuid::nil();
        assert_eq!(chunk_key(id, 7), "recording-sessions/00000000-0000-0000-0000-000000000000/000007");
        assert_eq!(index_of_key(&chunk_key(id, 123)), Some(123));
    }
}
