//! Pemotongan baris `FPDF.multi_cell` (fpdf2 2.8.2 `line_break.MultiLineBreak`, mode WORD) untuk
//! satu fragmen teks polos dengan satu font.
//!
//! Aturannya: karakter ditambahkan satu per satu; kalau lebar baris + karakter berikutnya melewati
//! `w - 2 * c_margin`, baris dipotong di spasi terakhir (spasinya dibuang), atau — kalau belum ada
//! spasi — tepat sebelum karakter itu (kata dipecah). Spasi yang menyebabkan luapan dibuang, tapi
//! spasi lain di akhir baris tetap ada (`"dua  spasi  "`). `\n` selalu memotong.
//! Soft hyphen (U+00AD) tidak ditangani khusus (diperlakukan seperti karakter biasa).

use super::font::Font;
use super::C_MARGIN;

/// Spasi yang boleh jadi titik potong (`BREAKING_SPACE_SYMBOLS`).
pub(crate) const BREAKING: &[char] = &[
    ' ', '\u{200b}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}', '\u{2008}',
    '\u{2009}', '\u{200a}', '\u{205f}', '\u{3000}', '\t',
];
const NBSP: char = '\u{a0}';

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    /// Baris diakhiri `\n` (multi_cell lalu memanggil `ln()` setelah baris terakhir).
    pub trailing_nl: bool,
    /// Dipotong otomatis di spasi: baris ini memakai perataan blok (`align="J"`, bawaan `multi_cell`).
    /// Baris yang diakhiri baris baru, baris terakhir dan kata yang dipecah paksa tetap rata kiri.
    pub justify: bool,
}

/// Baris `multi_cell(w, h, text, dry_run=True, output=LINES)`; teks tanpa baris (mis. `""`) menjadi satu
/// baris kosong, seperti fpdf2 (issue #349).
/// Error = "Not enough horizontal space to render a single character" fpdf2.
pub fn wrap(font: &Font, size_pt: f64, w: f64, text: &str) -> anyhow::Result<Vec<Line>> {
    let chars: Vec<char> = text.chars().filter(|&c| c != '\r').collect();
    let max_width = w - C_MARGIN - C_MARGIN;
    let width = |units: u64| Font::width_of_units(units, size_pt);
    let mut lines = Vec::new();
    let mut idx = 0;
    let mut last_forced: Option<usize> = None;
    while idx < chars.len() {
        let prev_forced = last_forced.take();
        let mut line = String::new();
        let mut line_len = 0usize; // jumlah karakter di `line`
        let mut units = 0u64;
        // (indeks spasi di teks asli, panjang baris sebelum spasi itu, units sebelum spasi)
        let mut space_hint: Option<(usize, usize, u64)> = None;
        let mut finished = None; // Some((trailing_nl, justify))
        while idx < chars.len() {
            let c = chars[idx];
            let cw = font.cw(c) as u64;
            if c == '\n' || c == '\u{c}' {
                idx += 1;
                finished = Some((c == '\n', false));
                break;
            }
            if width(units) + width(cw) > max_width {
                let justify = if BREAKING.contains(&c) {
                    idx += 1;
                    true
                } else if let Some((space_idx, len, _)) = space_hint {
                    line = line.chars().take(len).collect();
                    idx = space_idx + 1;
                    true
                } else {
                    if prev_forced == Some(idx) {
                        anyhow::bail!("Not enough horizontal space to render a single character");
                    }
                    last_forced = Some(idx);
                    false
                };
                finished = Some((false, justify));
                break;
            }
            let stored = if BREAKING.contains(&c) {
                space_hint = Some((idx, line_len, units));
                c
            } else if c == NBSP {
                ' '
            } else {
                c
            };
            line.push(stored);
            line_len += 1;
            units += if stored == c { cw } else { font.cw(stored) as u64 };
            idx += 1;
        }
        match finished {
            Some((trailing_nl, justify)) => lines.push(Line { text: line, trailing_nl, justify }),
            // Teks habis: `if current_line.width:` — baris tanpa lebar tidak dikembalikan.
            None if width(units) != 0.0 => lines.push(Line { text: line, trailing_nl: false, justify: false }),
            None => {}
        }
    }
    if lines.is_empty() {
        lines.push(Line { text: String::new(), trailing_nl: false, justify: false });
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::font::{Fonts, Style, DEJAVU_DIR};

    #[test]
    fn wrap_matches_fpdf() {
        let fonts = Fonts::load(DEJAVU_DIR).unwrap();
        let o = crate::pdf::font::tests::oracle();
        for c in o["wraps"].as_array().unwrap() {
            let (style, size, w, text) = (c[0].as_str().unwrap(), c[1].as_f64().unwrap(), c[2].as_f64().unwrap(), c[3].as_str().unwrap());
            let want: Vec<&str> = c[4].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
            let lines = wrap(fonts.get(Style::parse(style)), size, w, text).unwrap();
            let got: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
            assert_eq!(got, want, "{style} {size} w={w} {text:?}");
        }
    }

    #[test]
    fn only_lines_broken_at_a_space_are_justified() {
        let fonts = Fonts::load(DEJAVU_DIR).unwrap();
        let f = fonts.get(Style::Regular);
        let lines = wrap(f, 10.0, 30.0, "satu dua tiga empat lima
enam").unwrap();
        let just: Vec<bool> = lines.iter().map(|l| l.justify).collect();
        assert_eq!(just, vec![true, false, false], "{lines:?}");
        assert!(!wrap(f, 10.0, 22.0, &"x".repeat(40)).unwrap()[0].justify);
    }

    #[test]
    fn trailing_newline_is_reported() {
        let fonts = Fonts::load(DEJAVU_DIR).unwrap();
        let lines = wrap(fonts.get(Style::Regular), 10.0, 184.0, "a\n").unwrap();
        assert_eq!((lines.len(), lines[0].trailing_nl), (1, true));
    }
}
