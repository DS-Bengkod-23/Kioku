//! Tiruan `PIL.Image.open(f)` + `.format` + `.verify()` (Pillow 11.0.0) sejauh yang menentukan
//! pesan avatar di `services/auth.py::upload_avatar`: format apa yang terdeteksi, atau "tidak bisa
//! dibaca". PNG, JPEG (termasuk deteksi MPO) dan WEBP ditiru per langkah plugin Pillow-nya; format
//! lain (GIF, BMP, TIFF, ICO, PPM) hanya dikenali dari tanda tangan awal file, cukup untuk
//! membedakan "format lain" dari "bukan gambar". Diuji terhadap `oracle.json` (`pil`).

/// `Image.MAX_IMAGE_PIXELS * 2` — di atas ini Pillow melempar DecompressionBombError saat open.
const BOMB_PIXELS: u64 = 2 * 89_478_485;

#[derive(Debug, PartialEq, Eq)]
pub enum PilOutcome {
    Format(&'static str),
    Unreadable,
}

use PilOutcome::{Format, Unreadable};

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn read(&mut self, n: usize) -> &'a [u8] {
        let end = (self.pos + n).min(self.b.len());
        let s = &self.b[self.pos..end];
        self.pos = end;
        s
    }

    /// `ImageFile._safe_read`: kurang dari `n` byte → OSError.
    fn safe_read(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.read(n);
        (s.len() == n).then_some(s)
    }

    fn u16(&mut self) -> Option<usize> {
        let s = self.read(2);
        (s.len() == 2).then(|| u16::from_be_bytes([s[0], s[1]]) as usize)
    }
}

pub fn pil_open_verify(b: &[u8]) -> PilOutcome {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return png(b);
    }
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return jpeg(b);
    }
    if b.len() >= 16 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" && matches!(&b[12..16], b"VP8 " | b"VP8X" | b"VP8L") {
        return webp(b);
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return Format("GIF");
    }
    if b.starts_with(b"BM") {
        return Format("BMP");
    }
    if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        return Format("TIFF");
    }
    if b.starts_with(&[0, 0, 1, 0]) {
        return Format("ICO");
    }
    if b.len() >= 2 && b[0] == b'P' && b"0123456fy".contains(&b[1]) {
        return Format("PPM");
    }
    Unreadable
}

fn bomb(w: u64, h: u64) -> bool {
    w * h > BOMB_PIXELS
}

// ------------------------------------------------------------------ PNG

fn is_cid(c: &[u8]) -> bool {
    c.len() == 4 && c.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

fn crc_ok(r: &mut Reader, cid: &[u8], data: &[u8]) -> bool {
    let want = r.read(4);
    if want.len() != 4 {
        return false;
    }
    let mut h = crc32fast::Hasher::new();
    h.update(cid);
    h.update(data);
    h.finalize() == u32::from_be_bytes([want[0], want[1], want[2], want[3]])
}

/// `PngStream.read()`: (cid, panjang) atau error (struct.error / SyntaxError).
fn png_chunk_header<'a>(r: &mut Reader<'a>) -> Option<(&'a [u8], usize)> {
    let s = r.read(8);
    if s.len() < 4 {
        return None;
    }
    let len = u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize;
    let cid = &s[4..];
    is_cid(cid).then_some((cid, len))
}

fn png(b: &[u8]) -> PilOutcome {
    let mut r = Reader { b, pos: 8 };
    let mut size: Option<(u64, u64)> = None;
    let idat_start;
    loop {
        let Some((cid, len)) = png_chunk_header(&mut r) else { return Unreadable };
        match cid {
            b"IDAT" => {
                if size.is_none() {
                    return Unreadable; // (0, 0) + None → TypeError
                }
                idat_start = r.pos - 8;
                break;
            }
            b"IEND" => return Unreadable, // tanpa IDAT: verify() → self.tile[0] IndexError
            b"IHDR" => {
                if len < 13 {
                    return Unreadable;
                }
                let Some(s) = r.safe_read(len) else { return Unreadable };
                if s[11] != 0 {
                    return Unreadable; // unknown filter category
                }
                let w = u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as u64;
                let h = u32::from_be_bytes([s[4], s[5], s[6], s[7]]) as u64;
                size = Some((w, h));
                if !crc_ok(&mut r, cid, s) {
                    return Unreadable;
                }
            }
            _ => {
                let Some(s) = r.safe_read(len) else { return Unreadable };
                if !crc_ok(&mut r, cid, s) {
                    return Unreadable;
                }
            }
        }
    }
    let (w, h) = size.unwrap();
    if bomb(w, h) {
        return Unreadable;
    }
    // verify(): mulai lagi dari header IDAT, cek CRC tiap chunk sampai IEND.
    let mut r = Reader { b, pos: idat_start };
    loop {
        let Some((cid, len)) = png_chunk_header(&mut r) else { return Unreadable };
        if cid == b"IEND" {
            return Format("PNG");
        }
        let Some(s) = r.safe_read(len) else { return Unreadable };
        if !crc_ok(&mut r, cid, s) {
            return Unreadable;
        }
    }
}

// ------------------------------------------------------------------ JPEG

enum Marker {
    Sof,
    Dqt,
    App,
    Skip,
    NoHandler,
}

fn marker(i: usize) -> Option<Marker> {
    Some(match i {
        0xFFC0..=0xFFC3 | 0xFFC5..=0xFFC7 | 0xFFC9..=0xFFCB | 0xFFCD..=0xFFCF | 0xFFDE => Marker::Sof,
        0xFFC4 | 0xFFC8 | 0xFFCC | 0xFFDA | 0xFFDC | 0xFFDD | 0xFFDF | 0xFFF0..=0xFFFD | 0xFFFE => Marker::Skip,
        0xFFD0..=0xFFD9 => Marker::NoHandler,
        0xFFDB => Marker::Dqt,
        0xFFE0..=0xFFEF => Marker::App,
        _ => return None,
    })
}

/// Jumlah gambar di indeks MPF (tag 0xB001), `None` kalau tidak terbaca.
fn mpf_image_count(mp: &[u8]) -> Option<u32> {
    if mp.len() < 8 {
        return None;
    }
    let be = &mp[..4] == b"MM\0*";
    let u16_at = |o: usize| mp.get(o..o + 2).map(|s| if be { u16::from_be_bytes([s[0], s[1]]) } else { u16::from_le_bytes([s[0], s[1]]) });
    let u32_at = |o: usize| {
        mp.get(o..o + 4).map(|s| if be { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) })
    };
    let ifd = u32_at(4)? as usize;
    let count = u16_at(ifd)? as usize;
    (0..count).find_map(|k| {
        let e = ifd + 2 + k * 12;
        (u16_at(e)? == 0xB001).then(|| u32_at(e + 8)).flatten()
    })
}

fn jpeg(b: &[u8]) -> PilOutcome {
    let mut r = Reader { b, pos: 3 };
    let mut s: Vec<u8> = vec![0xFF];
    let mut size = (0u64, 0u64);
    let mut mp: Option<Vec<u8>> = None;
    loop {
        let Some(&first) = s.first() else { return Unreadable }; // s[0] IndexError
        if first != 0xFF {
            s = r.read(1).to_vec();
            continue;
        }
        s.extend_from_slice(r.read(1));
        if s.len() < 2 {
            return Unreadable;
        }
        let i = u16::from_be_bytes([s[0], s[1]]) as usize;
        if let Some(m) = marker(i) {
            let segment = |r: &mut Reader| -> Option<Vec<u8>> {
                let n = r.u16()?;
                Some(if n < 2 { Vec::new() } else { r.safe_read(n - 2)?.to_vec() })
            };
            match m {
                Marker::NoHandler => {}
                Marker::Skip => {
                    if segment(&mut r).is_none() {
                        return Unreadable;
                    }
                }
                Marker::Sof => {
                    let Some(seg) = segment(&mut r) else { return Unreadable };
                    if seg.len() < 6 || seg[0] != 8 || !matches!(seg[5], 1 | 3 | 4) {
                        return Unreadable;
                    }
                    size = (u16::from_be_bytes([seg[3], seg[4]]) as u64, u16::from_be_bytes([seg[1], seg[2]]) as u64);
                }
                Marker::Dqt => {
                    let Some(seg) = segment(&mut r) else { return Unreadable };
                    let mut rest = &seg[..];
                    while let Some(&v) = rest.first() {
                        let ql = 1 + if v >> 4 == 0 { 64 } else { 128 };
                        if rest.len() < ql {
                            return Unreadable;
                        }
                        rest = &rest[ql..];
                    }
                }
                Marker::App => {
                    let Some(seg) = segment(&mut r) else { return Unreadable };
                    if i == 0xFFE0 && seg.starts_with(b"JFIF") && seg.len() < 12 {
                        return Unreadable;
                    }
                    if i == 0xFFE2 && seg.starts_with(b"MPF\0") {
                        mp = Some(seg[4..].to_vec());
                    }
                }
            }
            if i == 0xFFDA {
                break;
            }
            s = r.read(1).to_vec();
        } else if i == 0 || i == 0xFFFF {
            s = vec![0xFF];
        } else if i == 0xFF00 {
            s = r.read(1).to_vec();
        } else {
            return Unreadable; // no marker found
        }
    }
    if bomb(size.0, size.1) {
        return Unreadable;
    }
    match mp.as_deref().and_then(mpf_image_count) {
        Some(n) if n > 1 => Format("MPO"),
        _ => Format("JPEG"),
    }
}

// ------------------------------------------------------------------ WEBP

/// `_webp.WebPAnimDecoder(data)`: demux libwebp butuh file utuh sepanjang ukuran RIFF.
fn webp(b: &[u8]) -> PilOutcome {
    let riff = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
    if riff < 4 || b.len() < riff + 8 {
        return Unreadable;
    }
    match image_webp::WebPDecoder::new(std::io::Cursor::new(&b[..riff + 8])) {
        Ok(d) => {
            let (w, h) = d.dimensions();
            if bomb(w as u64, h as u64) {
                Unreadable
            } else {
                Format("WEBP")
            }
        }
        Err(_) => Unreadable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn pil_matches_pillow_oracle() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        let o: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for (name, c) in o["pil"].as_object().unwrap() {
            let data = base64::engine::general_purpose::STANDARD.decode(c["data"].as_str().unwrap()).unwrap();
            let want = match c["result"].as_str() {
                Some(f) => format!("{f}"),
                None => "unreadable".to_string(),
            };
            let got = match pil_open_verify(&data) {
                Format(f) => f.to_string(),
                Unreadable => "unreadable".to_string(),
            };
            assert_eq!(got, want, "{name}");
        }
    }
}
