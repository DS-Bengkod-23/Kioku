//! Dokumen fpdf2 sebatas yang dipakai `services/pdf.py`: halaman A4 potret dalam mm, kursor
//! `x`/`y`, `cell`, `multi_cell`, `ln`, `line`, `rect`, `image`, pindah halaman otomatis, serta
//! header/footer berjalan `NotulenPDF` (dilewati di halaman 1). Isi halaman disimpan sebagai
//! operasi (`Op`) yang baru diubah ke byte PDF oleh `writer` — alias `{nb}` (jumlah halaman)
//! baru diketahui di akhir, sama seperti fpdf2.

use super::font::{Font, Fonts, Style};
use super::line_break::{wrap, Line, BREAKING};
use super::{C_MARGIN, K, MARGIN};

/// Alias jumlah halaman (`alias_nb_pages()` bawaan).
pub const NB_ALIAS: &str = "{nb}";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    L,
    C,
    R,
    /// Rata kiri-kanan (bawaan `multi_cell`): hanya baris yang dipotong di spasi.
    J,
}

/// `XPos` yang dipakai: `RIGHT` (bawaan), `LMARGIN`, `LEFT` (x tetap).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewX {
    Right,
    LMargin,
    Left,
}

/// `YPos` yang dipakai: `TOP` (y tetap, bawaan `cell`), `NEXT` (bawaan `multi_cell`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewY {
    Top,
    Next,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Operator PDF apa adanya (garis, kotak, tebal garis, gambar).
    Raw(String),
    /// `BT /F{i} {size:.2f} Tf ET` dari `set_font`.
    Font(Style, f64),
    /// Satu baris teks di (x, y) dalam pt, koordinat PDF; teks belum dipetakan ke glyph.
    /// `tj` = penyesuaian sebelum tiap spasi (satuan TJ, 1/1000 em) untuk baris rata kiri-kanan.
    Text { x: f64, y: f64, style: Style, text: String, tj: Option<f64> },
}

/// Header berjalan halaman ≥ 2 (`NotulenPDF.header_*`).
#[derive(Clone, Debug, Default)]
pub struct Running {
    pub title: String,
    pub date: String,
    pub label: String,
}

pub struct Doc<'a> {
    fonts: &'a Fonts,
    pub pages: Vec<Vec<Op>>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub l_margin: f64,
    pub t_margin: f64,
    pub r_margin: f64,
    pub page_break_trigger: f64,
    font: Option<(Style, f64)>,
    line_width: f64,
    lasth: f64,
    in_footer: bool,
    pub running: Running,
}

impl<'a> Doc<'a> {
    /// `FPDF()` A4 potret mm, lalu `set_auto_page_break(True, margin=b_margin)`.
    pub fn new(fonts: &'a Fonts, b_margin: f64) -> Doc<'a> {
        let h = 841.89 / K;
        Doc {
            fonts,
            pages: Vec::new(),
            x: 0.0,
            y: 0.0,
            w: 595.28 / K,
            h,
            l_margin: MARGIN,
            t_margin: MARGIN,
            r_margin: MARGIN,
            page_break_trigger: h - b_margin,
            font: None,
            line_width: 0.567 / K,
            lasth: 0.0,
            in_footer: false,
            running: Running::default(),
        }
    }

    pub fn page_no(&self) -> usize {
        self.pages.len()
    }

    fn out(&mut self, op: Op) {
        if let Some(page) = self.pages.last_mut() {
            page.push(op);
        }
    }

    fn current(&self) -> (&'a Font, Style, f64) {
        let (style, size) = self.font.expect("set_font dipanggil sebelum menulis teks");
        (self.fonts.get(style), style, size)
    }

    /// Tinggi font saat ini (mm) = `font_size`.
    fn font_size(&self) -> f64 {
        self.font.map_or(0.0, |(_, s)| s / K)
    }

    pub fn set_font(&mut self, style: Style, size_pt: f64) {
        if let Some((s, z)) = self.font {
            if s == style && (z - size_pt).abs() <= 1e-9 * z.abs().max(size_pt.abs()) {
                return;
            }
        }
        self.font = Some((style, size_pt));
        if !self.pages.is_empty() {
            self.out(Op::Font(style, size_pt));
        }
    }

    pub fn set_line_width(&mut self, width: f64) {
        if width != self.line_width {
            self.line_width = width;
            if !self.pages.is_empty() {
                self.out(Op::Raw(format!("{:.2} w", width * K)));
            }
        }
    }

    pub fn set_x(&mut self, x: f64) {
        self.x = if x >= 0.0 { x } else { self.w + x };
    }

    pub fn set_y(&mut self, y: f64) {
        self.x = self.l_margin;
        self.y = if y >= 0.0 { y } else { self.h + y };
    }

    pub fn set_xy(&mut self, x: f64, y: f64) {
        self.set_y(y);
        self.set_x(x);
    }

    /// `ln(h)`: `None`/0 = tinggi baris terakhir.
    pub fn ln(&mut self, h: Option<f64>) {
        self.x = self.l_margin;
        match h {
            Some(h) if h != 0.0 => self.y += h,
            _ if self.lasth != 0.0 => self.y += self.lasth,
            _ => self.y += self.font_size(),
        }
    }

    pub fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        let h = self.h;
        self.out(Op::Raw(format!("{:.2} {:.2} m {:.2} {:.2} l S", x1 * K, (h - y1) * K, x2 * K, (h - y2) * K)));
    }

    /// `rect(x, y, w, h, style="D")`.
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let ph = self.h;
        self.out(Op::Raw(format!("{:.2} {:.2} {:.2} {:.2} re S", x * K, (ph - y) * K, w * K, -h * K)));
    }

    /// `image(path, x, y, h=h)`: lebar mengikuti rasio gambar; `y` diberikan, jadi kursor tidak bergerak.
    pub fn image(&mut self, x: f64, y: f64, h: f64, px_w: u32, px_h: u32) {
        let w = h * px_w as f64 / px_h as f64;
        let ph = self.h;
        self.out(Op::Raw(format!("q {:.2} 0 0 {:.2} {:.2} {:.2} cm /I1 Do Q", w * K, h * K, x * K, (ph - (y + h)) * K)));
    }

    fn will_page_break(&self, height: f64) -> bool {
        self.y + height > self.page_break_trigger && !self.in_footer
    }

    fn perform_page_break(&mut self) {
        if self.in_footer {
            return;
        }
        let x = self.x;
        self.add_page();
        self.x = x;
    }

    pub fn add_page(&mut self) {
        let saved_font = self.font;
        let lw = self.line_width;
        if !self.pages.is_empty() {
            self.in_footer = true;
            self.footer();
            self.in_footer = false;
        }
        self.pages.push(Vec::new());
        self.x = self.l_margin;
        self.y = self.t_margin;
        self.font = None;
        self.out(Op::Raw("2 J".into()));
        self.line_width = lw;
        self.out(Op::Raw(format!("{:.2} w", lw * K)));
        if let Some((s, z)) = saved_font {
            self.set_font(s, z);
        }
        self.header();
        if self.line_width != lw {
            self.line_width = lw;
            self.out(Op::Raw(format!("{:.2} w", lw * K)));
        }
        if let Some((s, z)) = saved_font {
            self.set_font(s, z);
        }
    }

    fn header(&mut self) {
        if self.page_no() == 1 {
            return;
        }
        let r = self.running.clone();
        self.set_font(Style::Bold, 9.0);
        self.cell(95.0, 5.0, &r.title, Align::L, NewX::Right, NewY::Top);
        self.set_font(Style::Regular, 9.0);
        self.cell(95.0, 5.0, &r.date, Align::R, NewX::LMargin, NewY::Next);
        if !r.label.is_empty() {
            // Baris sendiri supaya label panjang ("DRAFT — belum dipublikasikan") tidak meluber.
            self.set_font(Style::Bold, 8.0);
            self.cell(0.0, 4.0, &r.label, Align::R, NewX::LMargin, NewY::Next);
        }
        self.set_line_width(0.3);
        let (l, r_edge, y) = (self.l_margin, self.w - self.r_margin, self.y);
        self.line(l, y, r_edge, y);
        self.ln(Some(4.0));
    }

    fn footer(&mut self) {
        if self.page_no() == 1 {
            return;
        }
        self.set_y(-15.0);
        self.set_line_width(0.2);
        let (l, r_edge, y) = (self.l_margin, self.w - self.r_margin, self.y);
        self.line(l, y, r_edge, y);
        self.ln(Some(1.0));
        self.set_font(Style::Regular, 8.0);
        self.cell(95.0, 5.0, "Minutes of Meeting", Align::L, NewX::Right, NewY::Top);
        let page = format!("Page {}/{NB_ALIAS}", self.page_no());
        self.cell(95.0, 5.0, &page, Align::R, NewX::Right, NewY::Top);
    }

    /// `_render_styled_text_line` untuk satu baris teks berfont tunggal.
    fn text_line(&mut self, text: &str, text_width: f64, w: f64, h: f64, align: Align, new_x: NewX, new_y: NewY) {
        let w = if w == 0.0 { self.w - self.r_margin - self.x } else { w };
        if self.will_page_break(h) {
            self.perform_page_break();
        }
        if !text.is_empty() {
            let (_, style, size) = self.current();
            let dx = match align {
                Align::R => w - C_MARGIN - text_width,
                Align::C => (w - text_width) / 2.0,
                Align::L | Align::J => C_MARGIN,
            };
            let spaces = text.chars().filter(|c| BREAKING.contains(c)).count();
            // fpdf2 meratakan baris TTF dengan penyesuaian TJ sebelum tiap spasi (Tw tidak berlaku
            // untuk kode 2 byte): -(word_spacing * k) * 1000 / size_pt.
            let tj = (align == Align::J && spaces > 0).then(|| {
                let word_spacing = (w - C_MARGIN - C_MARGIN - text_width) / spaces as f64;
                -(word_spacing * K) * 1000.0 / size
            });
            let x = (self.x + dx) * K;
            let y = (self.h - self.y - 0.5 * h - 0.3 * (size / K)) * K;
            self.out(Op::Text { x, y, style, text: text.to_string(), tj });
        }
        self.lasth = if h != 0.0 { h } else { self.font_size() };
        match new_x {
            NewX::Right => self.x += w,
            NewX::LMargin => self.x = self.l_margin,
            NewX::Left => {}
        }
        if new_y == NewY::Next {
            self.y += h;
        }
    }

    pub fn cell(&mut self, w: f64, h: f64, text: &str, align: Align, new_x: NewX, new_y: NewY) {
        let (font, _, size) = self.current();
        // Lebar alias `{nb}` dihitung dari teks alias itu sendiri, seperti fragmen pengganti fpdf2.
        let width = font.string_width(text, size);
        self.text_line(text, width, w, h, align, new_x, new_y);
    }

    /// Baris hasil `multi_cell(dry_run=True, output=LINES)` dengan font saat ini.
    pub fn lines(&self, w: f64, text: &str) -> anyhow::Result<Vec<Line>> {
        let (font, _, size) = self.current();
        let w = if w == 0.0 { self.w - self.r_margin - self.x } else { w };
        wrap(font, size, w, text)
    }

    pub fn multi_cell(&mut self, w: f64, h: f64, text: &str, align: Align, new_x: NewX, new_y: NewY) -> anyhow::Result<()> {
        let w = if w == 0.0 { self.w - self.r_margin - self.x } else { w };
        let lines = self.lines(w, text)?;
        let (font, _, size) = self.current();
        let last = lines.len() - 1;
        for (i, line) in lines.iter().enumerate() {
            if self.will_page_break(h) {
                self.perform_page_break();
            }
            let width = font.string_width(&line.text, size);
            let (nx, ny) = if i == last { (new_x, new_y) } else { (NewX::Left, NewY::Next) };
            let line_align = if align == Align::J && !line.justify { Align::L } else { align };
            self.text_line(&line.text, width, w, h, line_align, nx, ny);
        }
        if lines[last].trailing_nl && new_y == NewY::Next {
            self.ln(None);
        }
        Ok(())
    }

    /// `output()` → `close()`: footer halaman terakhir baru digambar saat dokumen ditutup.
    pub fn close(&mut self) {
        self.in_footer = true;
        self.footer();
        self.in_footer = false;
    }
}
