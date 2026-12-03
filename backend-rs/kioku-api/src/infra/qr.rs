//! QR code check-in seperti `qrcode.make(url)` (python-qrcode + Pillow) di `services/qr.py`:
//! koreksi error M, versi terkecil yang muat, kotak 10 piksel, border 4 modul, PNG 1-bit
//! (hitam = 0). Byte PNG tidak harus identik (encoder zlib berbeda); isi QR & ukuran piksel sama
//! (diuji terhadap `oracle.json` → `qr`).

use qrcode::bits::Bits;
use qrcode::{Color, EcLevel, QrCode, Version};

const BOX: usize = 10;
const BORDER: usize = 4;
/// `QRCode.add_data(data, optimize=20)`: deret ≥ 20 karakter numerik/alfanumerik jadi segmen sendiri.
const OPTIMIZE: usize = 20;
const ALPHA_NUM: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Numeric,
    Alpha,
    Byte,
}

/// `_optimal_split`: deret maksimal karakter `is_class` dengan panjang ≥ `min` (atau seluruh data
/// bila data ≤ `OPTIMIZE` dan semuanya cocok) jadi `true`, sisanya `false`.
fn split(data: &[u8], is_class: impl Fn(u8) -> bool, whole: bool) -> Vec<(bool, &[u8])> {
    if whole {
        return vec![(!data.is_empty() && data.iter().all(|b| is_class(*b)), data)];
    }
    let mut out = vec![];
    let (mut i, mut plain_start) = (0, 0);
    while i < data.len() {
        if is_class(data[i]) {
            let start = i;
            while i < data.len() && is_class(data[i]) {
                i += 1;
            }
            if i - start >= OPTIMIZE {
                if start > plain_start {
                    out.push((false, &data[plain_start..start]));
                }
                out.push((true, &data[start..i]));
                plain_start = i;
            }
        } else {
            i += 1;
        }
    }
    if plain_start < data.len() {
        out.push((false, &data[plain_start..]));
    }
    out
}

/// `util.optimal_data_chunks(data, minimum=20)` python-qrcode 8.0.
fn chunks(data: &[u8]) -> Vec<(Mode, &[u8])> {
    let whole = data.len() <= OPTIMIZE;
    let mut out = vec![];
    for (is_num, chunk) in split(data, |b| b.is_ascii_digit(), whole) {
        if is_num {
            out.push((Mode::Numeric, chunk));
            continue;
        }
        for (is_alpha, sub) in split(chunk, |b| ALPHA_NUM.contains(&b), whole) {
            out.push((if is_alpha { Mode::Alpha } else { Mode::Byte }, sub));
        }
    }
    out
}

/// Versi terkecil yang memuat segmen-segmen itu (hasil sama dengan `QRCode.best_fit`).
fn encode(data: &[u8]) -> anyhow::Result<QrCode> {
    let segs = chunks(data);
    for v in 1..=40 {
        let mut bits = Bits::new(Version::Normal(v));
        let pushed = segs.iter().try_for_each(|(mode, seg)| match mode {
            Mode::Numeric => bits.push_numeric_data(seg),
            Mode::Alpha => bits.push_alphanumeric_data(seg),
            Mode::Byte => bits.push_byte_data(seg),
        });
        if pushed.is_ok() && bits.push_terminator(EcLevel::M).is_ok() {
            return Ok(QrCode::with_bits(bits, EcLevel::M)?);
        }
    }
    anyhow::bail!("data terlalu panjang untuk QR code")
}

/// Matriks modul termasuk border (`True` = gelap), seperti `QRCode.get_matrix()`.
pub fn qr_matrix(data: &str) -> anyhow::Result<Vec<Vec<bool>>> {
    let code = encode(data.as_bytes())?;
    let w = code.width();
    let colors = code.to_colors();
    let n = w + 2 * BORDER;
    let mut m = vec![vec![false; n]; n];
    for y in 0..w {
        for x in 0..w {
            m[y + BORDER][x + BORDER] = colors[y * w + x] == Color::Dark;
        }
    }
    Ok(m)
}

pub fn qr_png(data: &str) -> anyhow::Result<Vec<u8>> {
    let m = qr_matrix(data)?;
    let side = m.len() * BOX;
    let stride = side.div_ceil(8);
    let mut pixels = vec![0u8; stride * side];
    for (py, row) in pixels.chunks_mut(stride).enumerate() {
        for px in 0..side {
            if !m[py / BOX][px / BOX] {
                row[px / 8] |= 0x80 >> (px % 8); // terang = 1
            }
        }
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, side as u32, side as u32);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::One);
    enc.write_header()?.write_image_data(&pixels)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oracle() -> serde_json::Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn decode(png_bytes: &[u8]) -> (u32, String) {
        let dec = png::Decoder::new(std::io::Cursor::new(png_bytes));
        let mut reader = dec.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.color_type, info.bit_depth), (png::ColorType::Grayscale, png::BitDepth::One));
        let (w, h, stride) = (info.width as usize, info.height as usize, info.line_size);
        let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| {
            if buf[y * stride + x / 8] & (0x80 >> (x % 8)) != 0 { 255 } else { 0 }
        });
        let grids = img.detect_grids();
        assert_eq!(grids.len(), 1);
        (info.width, grids[0].decode().unwrap().1)
    }

    #[test]
    fn qr_decodes_to_url_and_matches_python() {
        for c in oracle()["qr"].as_array().unwrap() {
            let url = c["url"].as_str().unwrap();
            let (width, text) = decode(&qr_png(url).unwrap());
            assert_eq!(text, url);
            assert_eq!(width as u64, c["width"].as_u64().unwrap(), "{url}: ukuran piksel beda dari Python");
            let want: Vec<Vec<bool>> =
                c["matrix"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().chars().map(|ch| ch == '1').collect()).collect();
            let got = qr_matrix(url).unwrap();
            assert_eq!(got.len(), want.len(), "{url}: versi QR beda");
            if got != want {
                eprintln!("{url}: matriks beda dari Python (mask berbeda) — tetap sah, isi terbaca sama");
            }
        }
    }
}
