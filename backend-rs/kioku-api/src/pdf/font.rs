//! Metrik font TrueType seperti `fpdf.fonts.TTFFont`: lebar tiap karakter dalam 1/1000 em
//! (`round(1000 / unitsPerEm * advance + 0.001)`, pembulatan Python), karakter tanpa glyph memakai
//! lebar `.notdef`. Lebar teks = `Σcw * size_pt * 0.001 / k` (tanpa kerning/shaping, seperti fpdf2
//! tanpa `set_text_shaping`).

use std::collections::HashMap;

use anyhow::{anyhow, Context};

use super::K;

/// Lokasi font di image (paket `fonts-dejavu-core` + `fonts-dejavu-extra`, sama dengan backend-api).
pub const DEJAVU_DIR: &str = "/usr/share/fonts/truetype/dejavu";

/// Gaya `set_font` yang dipakai PDF notulen.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Style {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl Style {
    pub const ALL: [Style; 4] = [Style::Regular, Style::Bold, Style::Italic, Style::BoldItalic];

    /// Gaya fpdf (`""`, `"B"`, `"I"`, `"BI"`).
    pub fn parse(s: &str) -> Style {
        match s {
            "B" => Style::Bold,
            "I" => Style::Italic,
            "BI" | "IB" => Style::BoldItalic,
            _ => Style::Regular,
        }
    }

    fn file(self) -> &'static str {
        match self {
            Style::Regular => "DejaVuSerif.ttf",
            Style::Bold => "DejaVuSerif-Bold.ttf",
            Style::Italic => "DejaVuSerif-Italic.ttf",
            Style::BoldItalic => "DejaVuSerif-BoldItalic.ttf",
        }
    }
}

/// Isi `FontDescriptor` seperti `TTFFont.desc` (satuan 1/1000 em).
#[derive(Clone, Debug)]
pub struct Descriptor {
    pub ascent: i32,
    pub descent: i32,
    pub cap_height: i32,
    pub bbox: [i32; 4],
    pub italic_angle: f32,
    pub flags: u32,
    pub stem_v: i32,
}

pub struct Font {
    pub data: Vec<u8>,
    pub name: String,
    pub desc: Descriptor,
    pub default_width: u32,
    /// karakter → (glyph id, lebar 1/1000 em)
    glyphs: HashMap<char, (u16, u32)>,
}

/// Python `round()` (setengah ke genap).
fn py_round(x: f64) -> f64 {
    x.round_ties_even()
}

impl Font {
    pub fn parse(data: Vec<u8>) -> anyhow::Result<Font> {
        let face = ttf_parser::Face::parse(&data, 0).map_err(|e| anyhow!("font tidak valid: {e}"))?;
        let scale = 1000.0 / face.units_per_em() as f64;
        let advance = |g: ttf_parser::GlyphId| {
            let w = face.glyph_hor_advance(g).unwrap_or(0);
            if w == 65535 { 0 } else { w }
        };
        let default_width = py_round(scale * advance(ttf_parser::GlyphId(0)) as f64) as u32;
        let mut glyphs = HashMap::new();
        if let Some(cmap) = face.tables().cmap {
            for sub in cmap.subtables.into_iter().filter(|s| s.is_unicode()) {
                sub.codepoints(|cp| {
                    if let Some(c) = char::from_u32(cp) {
                        if let Some(g) = face.glyph_index(c) {
                            glyphs.entry(c).or_insert_with(|| (g.0, py_round(scale * advance(g) as f64 + 0.001) as u32));
                        }
                    }
                });
            }
        }
        let hhea = face.tables().hhea;
        let head = face.tables().head;
        let os2 = face.tables().os2.ok_or_else(|| anyhow!("font tanpa tabel OS/2"))?;
        let cap = os2.capital_height().map(i32::from).unwrap_or(i32::from(hhea.ascender));
        let italic_angle = face.italic_angle();
        let weight = os2.weight().to_number();
        // FontDescriptorFlags fpdf2: SYMBOLIC (4) | FIXED_PITCH (1) | ITALIC (64) | FORCE_BOLD (262144)
        let mut flags = 4;
        if face.is_monospaced() {
            flags |= 1;
        }
        if italic_angle != 0.0 {
            flags |= 64;
        }
        if weight >= 600 {
            flags |= 262_144;
        }
        let sc = |v: i16| py_round(v as f64 * scale) as i32;
        let desc = Descriptor {
            ascent: sc(hhea.ascender),
            descent: sc(hhea.descender),
            cap_height: py_round(cap as f64 * scale) as i32,
            bbox: [sc(head.global_bbox.x_min), sc(head.global_bbox.y_min), sc(head.global_bbox.x_max), sc(head.global_bbox.y_max)],
            italic_angle,
            flags,
            stem_v: py_round(50.0 + ((weight as f64 / 65.0).powi(2)).trunc()) as i32,
        };
        let name = face
            .names()
            .into_iter()
            .find(|n| n.name_id == ttf_parser::name_id::FULL_NAME && n.is_unicode())
            .and_then(|n| n.to_string())
            .unwrap_or_else(|| "Font".into())
            .replace([' ', '(', ')'], "");
        Ok(Font { data, name, desc, default_width, glyphs })
    }

    /// Glyph untuk karakter ini (None = tidak ada di font; fpdf2 melewatinya saat menulis teks).
    pub fn glyph(&self, c: char) -> Option<u16> {
        self.glyphs.get(&c).map(|g| g.0)
    }

    /// `cw[c]` fpdf2.
    pub fn cw(&self, c: char) -> u32 {
        self.glyphs.get(&c).map_or(self.default_width, |g| g.1)
    }

    /// Jumlah `cw` untuk teks (satuan 1/1000 em).
    pub fn units(&self, text: &str) -> u64 {
        text.chars().map(|c| self.cw(c) as u64).sum()
    }

    /// Lebar (mm) untuk jumlah `cw` pada ukuran ini: `Fragment.get_width` = `Σcw * size * 0.001 / k`.
    pub fn width_of_units(units: u64, size_pt: f64) -> f64 {
        units as f64 * size_pt * 0.001 / K
    }

    /// `FPDF.get_string_width` (mm).
    pub fn string_width(&self, text: &str, size_pt: f64) -> f64 {
        if text.is_empty() {
            return 0.0;
        }
        Font::width_of_units(self.units(text), size_pt)
    }
}

/// Empat gaya DejaVu Serif (`NotulenSerif` di `services/pdf.py`).
pub struct Fonts {
    fonts: Vec<(Style, Font)>,
}

impl Fonts {
    pub fn load(dir: &str) -> anyhow::Result<Fonts> {
        let mut fonts = Vec::new();
        for style in Style::ALL {
            let path = format!("{dir}/{}", style.file());
            let data = std::fs::read(&path).with_context(|| format!("font {path} tidak bisa dibaca"))?;
            fonts.push((style, Font::parse(data).with_context(|| path.clone())?));
        }
        Ok(Fonts { fonts })
    }

    pub fn get(&self, style: Style) -> &Font {
        &self.fonts.iter().find(|(s, _)| *s == style).expect("keempat gaya dimuat di Fonts::load").1
    }

    pub fn iter(&self) -> impl Iterator<Item = &(Style, Font)> {
        self.fonts.iter()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::pdf::K;

    pub(crate) fn oracle() -> serde_json::Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        let o: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        o["fpdf_wrap"].clone()
    }

    #[test]
    fn scale_matches_fpdf() {
        let o = oracle();
        assert_eq!(K, o["k"].as_str().unwrap().parse::<f64>().unwrap());
        assert_eq!(crate::pdf::C_MARGIN, o["c_margin"].as_str().unwrap().parse::<f64>().unwrap());
    }

    #[test]
    fn width_matches_fpdf() {
        let fonts = Fonts::load(DEJAVU_DIR).unwrap();
        for c in oracle()["widths"].as_array().unwrap() {
            let (style, size, text) = (c[0].as_str().unwrap(), c[1].as_f64().unwrap(), c[2].as_str().unwrap());
            let want: f64 = c[3].as_str().unwrap().parse().unwrap();
            assert_eq!(fonts.get(Style::parse(style)).string_width(text, size), want, "{style} {size} {text:?}");
        }
    }
}
