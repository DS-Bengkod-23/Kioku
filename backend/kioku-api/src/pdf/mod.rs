//! PDF notulen yang dibuat Rust: tiruan `services/pdf.py` (fpdf2 2.8.2). Standar paritasnya
//! "isi & susunan sama" — jumlah halaman dan teks tiap halaman sama dengan Python — jadi yang
//! menentukan pemenggalan ditiru persis: lebar glyph DejaVu Serif (`font`), pemotongan baris
//! `multi_cell` (`line_break`), posisi kursor, margin dan pindah halaman fpdf2 (`doc`). Byte PDF-nya
//! sendiri (subset font, kompresi, metadata) tidak sama dengan fpdf2.

pub mod doc;
pub mod font;
pub mod line_break;
pub mod notulen;
mod writer;

use std::path::Path;

use anyhow::{anyhow, Context};

use font::Fonts;

/// Logo `ORG_LOGO_PATH` yang sudah didecode dan dikompresi sekali saat start.
pub struct Logo {
    pub width: u32,
    pub height: u32,
    /// RGB 8-bit, terkompresi zlib (FlateDecode)
    pub rgb: Vec<u8>,
    /// Kanal alpha (SMask), terkompresi; None = gambar tanpa transparansi
    pub alpha: Option<Vec<u8>>,
}

/// Font + logo untuk PDF notulen; dimuat sekali saat gateway start (kelompok `notulen`).
pub struct PdfAssets {
    pub fonts: Fonts,
    pub logo: Option<Logo>,
}

impl PdfAssets {
    /// `logo_path` kosong atau bukan file = tanpa logo (seperti `Path.is_file()` di Python); file
    /// yang ada tapi bukan PNG yang bisa dibaca = error (gateway tidak start).
    pub fn load(font_dir: &str, logo_path: &str) -> anyhow::Result<PdfAssets> {
        let fonts = Fonts::load(font_dir).context("font DejaVu Serif untuk PDF notulen (kelompok notulen)")?;
        let logo = if !logo_path.is_empty() && Path::new(logo_path).is_file() {
            Some(load_png(logo_path).with_context(|| format!("ORG_LOGO_PATH={logo_path} (harus PNG)"))?)
        } else {
            None
        };
        Ok(PdfAssets { fonts, logo })
    }
}

fn load_png(path: &str) -> anyhow::Result<Logo> {
    let mut dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path)?));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    let px = &buf[..info.buffer_size()];
    let (rgb, alpha): (Vec<u8>, Option<Vec<u8>>) = match info.color_type {
        png::ColorType::Rgb => (px.to_vec(), None),
        png::ColorType::Rgba => {
            (px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect(), Some(px.chunks_exact(4).map(|p| p[3]).collect()))
        }
        png::ColorType::Grayscale => (px.iter().flat_map(|&g| [g, g, g]).collect(), None),
        png::ColorType::GrayscaleAlpha => {
            (px.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0]]).collect(), Some(px.chunks_exact(2).map(|p| p[1]).collect()))
        }
        other => return Err(anyhow!("tipe warna PNG {other:?} tidak didukung")),
    };
    Ok(Logo { width: info.width, height: info.height, rgb: writer::deflate(&rgb), alpha: alpha.map(|a| writer::deflate(&a)) })
}

/// `FPDF.k` untuk satuan mm: titik per mm.
pub const K: f64 = 72.0 / 25.4;
/// Margin bawaan fpdf2 (`(7200 / 254) / k` = 10 mm): kiri, atas, kanan.
pub const MARGIN: f64 = (7200.0 / 254.0) / K;
/// `FPDF.c_margin`: jarak teks dari tepi sel (1 mm).
pub const C_MARGIN: f64 = MARGIN / 10.0;
