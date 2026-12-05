//! `services/pdf.py::generate_notulen_pdf`: sampul, RINGKASAN, lalu bagian 1–7 format notulen
//! kampus. Urutan panggilan dan nilai (ukuran font, tinggi sel, lebar kolom, jarak) disalin satu
//! per satu supaya pemenggalan baris dan halaman sama dengan Python. `multi_cell` tanpa `align` di Python
//! = `Align::J` (bawaan fpdf2).

use chrono::{DateTime, Duration, NaiveDate, Utc};
use kioku_common::mail::{to_wib, BULAN};

use super::doc::{Align, Doc, NewX, NewY};
use super::font::Style;
use super::{writer, PdfAssets};

pub struct PdfParticipant {
    /// `p.user.name if p.user else p.email`
    pub name: String,
    pub job_title: Option<String>,
    pub department: Option<String>,
    /// Status `attendances` (`hadir` / `tidak_hadir` / lainnya), None = belum ada baris.
    pub attendance: Option<String>,
}

pub struct PdfActionItem {
    pub task: String,
    /// Nama user peserta yang ditugaskan (`assignee_participant.user.name`); None = "-".
    pub assignee_name: Option<String>,
    pub due_date: Option<NaiveDate>,
}

pub struct NotulenPdfInput {
    pub title: String,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i64,
    pub location: Option<String>,
    pub location_building: Option<String>,
    pub location_room: Option<String>,
    pub location_city: Option<String>,
    pub org_name: String,
    pub organizer_name: String,
    pub participants: Vec<PdfParticipant>,
    pub tldr: String,
    pub topics: Vec<String>,
    pub decisions: Vec<String>,
    /// Sudah difilter pemanggil (peserta portal hanya melihat itemnya sendiri).
    pub action_items: Vec<PdfActionItem>,
    /// `notulen_service.version_label(meeting)`; kosong = tanpa label.
    pub version_label: String,
}

const BODY_INDENT: f64 = 6.0;

fn date_slash(dt: DateTime<Utc>) -> String {
    to_wib(dt).format("%d/%m/%Y").to_string()
}

fn time_wib(dt: DateTime<Utc>) -> String {
    format!("{} WIB", to_wib(dt).format("%H:%M"))
}

fn date_short(d: Option<NaiveDate>) -> String {
    use chrono::Datelike;
    match d {
        None => "-".into(),
        Some(d) => format!("{} {} {}", d.day(), BULAN[d.month() as usize], d.year()),
    }
}

/// `value or "-"` (string kosong juga dianggap tidak ada).
fn or_dash(v: &Option<String>) -> &str {
    match v.as_deref() {
        Some(s) if !s.is_empty() => s,
        _ => "-",
    }
}

fn attendance_label(status: Option<&str>) -> &'static str {
    match status {
        Some("hadir") => "Hadir",
        Some("tidak_hadir") => "Tidak Hadir",
        _ => "Belum Hadir",
    }
}

fn field(pdf: &mut Doc, label: &str, value: &str) -> anyhow::Result<()> {
    pdf.set_font(Style::Regular, 10.0);
    let x = pdf.l_margin + BODY_INDENT;
    pdf.set_x(x);
    pdf.cell(48.0, 6.5, label, Align::L, NewX::Right, NewY::Top);
    pdf.multi_cell(0.0, 6.5, &format!(": {value}"), Align::J, NewX::LMargin, NewY::Next)
}

fn section_heading(pdf: &mut Doc, heading: &str) {
    pdf.set_font(Style::Bold, 11.0);
    pdf.cell(0.0, 7.0, heading, Align::L, NewX::LMargin, NewY::Next);
    pdf.ln(Some(1.5));
}

fn draw_row(pdf: &mut Doc, x_start: f64, values: &[String], widths: &[f64], aligns: &[Align], line_h: f64) -> anyhow::Result<()> {
    let mut wrapped = Vec::with_capacity(values.len());
    for (text, w) in values.iter().zip(widths) {
        wrapped.push(pdf.lines(*w, text)?.into_iter().map(|l| l.text).collect::<Vec<_>>());
    }
    let row_h = wrapped.iter().map(Vec::len).max().unwrap_or(1) as f64 * line_h;
    let y0 = pdf.y;
    let mut x = x_start;
    for ((lines, w), align) in wrapped.iter().zip(widths).zip(aligns) {
        pdf.rect(x, y0, *w, row_h);
        pdf.set_xy(x, y0);
        pdf.multi_cell(*w, line_h, &lines.join("\n"), *align, NewX::Right, NewY::Next)?;
        x += w;
    }
    pdf.set_xy(x_start, y0 + row_h);
    Ok(())
}

struct TableHeader<'h> {
    values: &'h [String],
    aligns: &'h [Align],
    size: f64,
}

#[allow(clippy::too_many_arguments)]
fn table_row(
    pdf: &mut Doc,
    x_start: f64,
    values: &[String],
    widths: &[f64],
    aligns: &[Align],
    line_h: f64,
    header: Option<&TableHeader>,
) -> anyhow::Result<()> {
    let mut max_lines = 1;
    for (text, w) in values.iter().zip(widths) {
        max_lines = max_lines.max(pdf.lines(*w, text)?.len());
    }
    let row_h = max_lines as f64 * line_h;
    if pdf.y + row_h > pdf.page_break_trigger {
        pdf.add_page();
        if let Some(h) = header {
            pdf.set_font(Style::Bold, h.size);
            pdf.set_x(x_start);
            draw_row(pdf, x_start, h.values, widths, h.aligns, line_h)?;
            pdf.set_font(Style::Regular, h.size);
            pdf.set_x(x_start);
        }
    }
    draw_row(pdf, x_start, values, widths, aligns, line_h)
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// Halaman-halaman notulen (sebelum ditulis ke PDF). Dipisah dari `render` untuk test.
pub(crate) fn layout<'a>(assets: &'a PdfAssets, input: &NotulenPdfInput) -> anyhow::Result<Doc<'a>> {
    let mut pdf = Doc::new(&assets.fonts, 15.0);
    let title_upper = input.title.to_uppercase();
    pdf.running.title = title_upper.chars().take(60).collect();
    pdf.running.date = format!("Tanggal Pertemuan {}", date_slash(input.scheduled_at));
    pdf.running.label = input.version_label.clone();

    // ── SAMPUL ──
    pdf.add_page();
    if let Some(logo) = &assets.logo {
        let y0 = pdf.y;
        let l = pdf.l_margin;
        pdf.image(l, y0, 14.0, logo.width, logo.height);
        pdf.set_xy(l, y0 + 3.0);
        pdf.set_font(Style::Bold, 11.0);
        pdf.cell(0.0, 8.0, &input.org_name, Align::R, NewX::LMargin, NewY::Next);
        pdf.set_y(y0 + 18.0);
    } else {
        pdf.set_font(Style::Bold, 12.0);
        pdf.cell(0.0, 14.0, &input.org_name, Align::C, NewX::LMargin, NewY::Next);
    }
    full_rule(&mut pdf, 0.8);
    pdf.ln(Some(22.0));

    pdf.set_font(Style::BoldItalic, 18.0);
    pdf.multi_cell(0.0, 9.0, &title_upper, Align::C, NewX::LMargin, NewY::Next)?;
    pdf.ln(Some(5.0));
    pdf.set_font(Style::Bold, 13.0);
    pdf.cell(0.0, 8.0, "MINUTES OF MEETING", Align::C, NewX::LMargin, NewY::Next);
    pdf.ln(Some(6.0));
    full_rule(&mut pdf, 0.3);
    pdf.ln(Some(9.0));

    pdf.set_font(Style::Regular, 11.0);
    for line in [
        format!("Tanggal Pertemuan: {}", date_slash(input.scheduled_at)),
        format!("Lokasi Pertemuan: {}", or_dash(&input.location)),
        format!("Diinisiasi oleh: {}", input.organizer_name),
    ] {
        pdf.cell(0.0, 7.5, &line, Align::C, NewX::LMargin, NewY::Next);
    }
    if !input.version_label.is_empty() {
        pdf.set_font(Style::Bold, 11.0);
        pdf.cell(0.0, 7.5, &input.version_label, Align::C, NewX::LMargin, NewY::Next);
    }
    let bottom = pdf.h - 25.0;
    pdf.set_y(bottom);
    full_rule(&mut pdf, 0.8);

    // ── ISI ──
    pdf.add_page();
    let indent = pdf.l_margin + BODY_INDENT;

    section_heading(&mut pdf, "RINGKASAN");
    pdf.set_font(Style::Regular, 10.0);
    pdf.set_x(indent);
    let tldr = if input.tldr.is_empty() { "-" } else { &input.tldr };
    pdf.multi_cell(0.0, 6.0, tldr, Align::J, NewX::LMargin, NewY::Next)?;
    pdf.ln(Some(5.0));

    section_heading(&mut pdf, "1.  PESERTA");
    let widths = [10.0, 46.0, 34.0, 24.0, 24.0, 22.0, 20.0];
    let aligns = [Align::C, Align::L, Align::L, Align::L, Align::L, Align::L, Align::C];
    let head = strings(&["No", "Nama", "Jabatan", "Unit", "Telepon", "Status", "Paraf"]);
    let header = TableHeader { values: &head, aligns: &aligns, size: 8.5 };
    pdf.set_line_width(0.15);
    pdf.set_font(Style::Bold, 8.5);
    table_row(&mut pdf, indent, &head, &widths, &aligns, 6.5, None)?;
    pdf.set_font(Style::Regular, 8.5);
    for (i, p) in input.participants.iter().enumerate() {
        let row = vec![
            (i + 1).to_string(),
            p.name.clone(),
            or_dash(&p.job_title).to_string(),
            or_dash(&p.department).to_string(),
            String::new(),
            attendance_label(p.attendance.as_deref()).to_string(),
            String::new(),
        ];
        table_row(&mut pdf, indent, &row, &widths, &aligns, 6.5, Some(&header))?;
    }
    pdf.ln(Some(6.0));

    section_heading(&mut pdf, "2.  LOKASI PERTEMUAN");
    field(&mut pdf, "Gedung", or_dash(&input.location_building))?;
    field(&mut pdf, "Ruang", or_dash(&input.location_room))?;
    field(&mut pdf, "Instansi", &input.org_name)?;
    field(&mut pdf, "Kabupaten/Kota", or_dash(&input.location_city))?;
    pdf.ln(Some(4.0));

    let start = time_wib(input.scheduled_at);
    section_heading(&mut pdf, "3.  MULAI PERTEMUAN");
    field(&mut pdf, "Rencana Awal", &start)?;
    field(&mut pdf, "Aktual Pertemuan", &start)?;
    field(&mut pdf, "Notulen", &input.organizer_name)?;
    pdf.ln(Some(4.0));

    section_heading(&mut pdf, "4.  AGENDA PERTEMUAN");
    pdf.set_font(Style::Regular, 10.0);
    bullets(&mut pdf, indent, input.topics.iter().map(|t| format!("•  {t}")))?;
    pdf.ln(Some(4.0));

    let end = time_wib(input.scheduled_at + Duration::minutes(input.duration_minutes));
    section_heading(&mut pdf, "5.  SELESAI PERTEMUAN");
    field(&mut pdf, "Rencana Selesai", &end)?;
    field(&mut pdf, "Aktual Selesai", &end)?;
    pdf.ln(Some(4.0));

    section_heading(&mut pdf, "6.  RENCANA AKSI PASCA PERTEMUAN");
    let widths = [10.0, 82.0, 50.0, 40.0];
    let aligns = [Align::C, Align::L, Align::L, Align::L];
    let head = strings(&["No", "Aksi", "Ditugaskan ke-", "Batas Waktu"]);
    let header = TableHeader { values: &head, aligns: &aligns, size: 9.0 };
    pdf.set_line_width(0.15);
    pdf.set_font(Style::Bold, 9.0);
    table_row(&mut pdf, indent, &head, &widths, &aligns, 6.0, None)?;
    pdf.set_font(Style::Regular, 9.0);
    if input.action_items.is_empty() {
        pdf.set_x(indent);
        pdf.cell(0.0, 6.0, "-", Align::L, NewX::LMargin, NewY::Next);
    } else {
        for (i, ai) in input.action_items.iter().enumerate() {
            let row = vec![
                (i + 1).to_string(),
                ai.task.clone(),
                ai.assignee_name.clone().unwrap_or_else(|| "-".into()),
                date_short(ai.due_date),
            ];
            table_row(&mut pdf, indent, &row, &widths, &aligns, 6.0, Some(&header))?;
        }
    }
    pdf.ln(Some(6.0));

    section_heading(&mut pdf, "7.  KEPUTUSAN PERTEMUAN");
    pdf.set_font(Style::Regular, 10.0);
    bullets(&mut pdf, indent, input.decisions.iter().enumerate().map(|(i, d)| format!("{}. {d}", i + 1)))?;
    pdf.close();
    Ok(pdf)
}

/// Daftar bertitik/bernomor; kosong = satu `-`.
fn bullets(pdf: &mut Doc, indent: f64, items: impl Iterator<Item = String>) -> anyhow::Result<()> {
    let mut any = false;
    for item in items {
        any = true;
        pdf.set_x(indent);
        pdf.multi_cell(0.0, 6.0, &item, Align::J, NewX::LMargin, NewY::Next)?;
    }
    if !any {
        pdf.set_x(indent);
        pdf.cell(0.0, 6.0, "-", Align::L, NewX::LMargin, NewY::Next);
    }
    Ok(())
}

fn full_rule(pdf: &mut Doc, width: f64) {
    pdf.set_line_width(width);
    let (l, r, y) = (pdf.l_margin, pdf.w - pdf.r_margin, pdf.y);
    pdf.line(l, y, r, y);
}

/// PDF notulen lengkap. CPU-bound (subset font, kompresi): panggil lewat `spawn_blocking`.
pub fn render(assets: &PdfAssets, input: &NotulenPdfInput) -> anyhow::Result<Vec<u8>> {
    let doc = layout(assets, input)?;
    writer::write(&doc.pages, assets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::doc::Op;
    use crate::pdf::font::DEJAVU_DIR;

    fn input(participants: usize, items: usize) -> NotulenPdfInput {
        NotulenPdfInput {
            title: "Rapat Koordinasi Akreditasi".into(),
            scheduled_at: DateTime::parse_from_rfc3339("2026-12-04T17:30:00Z").unwrap().with_timezone(&Utc),
            duration_minutes: 90,
            location: Some("Ruang Rapat".into()),
            location_building: Some("Gedung H".into()),
            location_room: None,
            location_city: Some(String::new()),
            org_name: "UNIVERSITAS DIAN NUSWANTORO".into(),
            organizer_name: "Budi".into(),
            participants: (1..=participants)
                .map(|i| PdfParticipant { name: format!("Peserta {i}"), job_title: None, department: Some("TI".into()), attendance: Some("hadir".into()) })
                .collect(),
            tldr: "Ringkasan rapat.".into(),
            topics: vec!["Topik A".into()],
            decisions: vec![],
            action_items: (1..=items)
                .map(|i| PdfActionItem { task: format!("Tugas {i} https://drive.example.com/folder/AbCdEfGhIjKlMnOpQrStUvWxYz0123456789"), assignee_name: None, due_date: NaiveDate::from_ymd_opt(2026, 12, 9) })
                .collect(),
            version_label: "Versi 1".into(),
        }
    }

    fn texts(page: &[Op]) -> Vec<&str> {
        page.iter().filter_map(|op| if let Op::Text { text, .. } = op { Some(text.as_str()) } else { None }).collect()
    }

    #[test]
    fn render_long_notulen_paginates() {
        let assets = PdfAssets::load(DEJAVU_DIR, "").unwrap();
        let input = input(40, 30);
        let doc = layout(&assets, &input).unwrap();
        assert!(doc.pages.len() >= 3, "{}", doc.pages.len());
        // Tabel peserta berlanjut ke halaman berikutnya dengan header kolom diulang.
        let last_participant = doc.pages.iter().position(|p| texts(p).contains(&"Peserta 40")).unwrap();
        assert!(last_participant >= 2);
        assert!(texts(&doc.pages[last_participant]).contains(&"Nama"));
        // Header berjalan di halaman 2+, jam & tanggal dalam WIB.
        let page2 = texts(&doc.pages[1]);
        assert!(page2.contains(&"RAPAT KOORDINASI AKREDITASI") && page2.contains(&"Tanggal Pertemuan 05/12/2026"), "{page2:?}");
        assert!(doc.pages.iter().any(|p| texts(p).contains(&": 00:30 WIB")));
        assert!(texts(&doc.pages[1]).contains(&"Page 2/{nb}"));

        let pdf = render(&assets, &input).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(String::from_utf8_lossy(&pdf).contains(&format!("/Count {}", doc.pages.len())));
    }

    #[test]
    fn logo_is_embedded_with_alpha_mask() {
        let logo = concat!(env!("CARGO_MANIFEST_DIR"), "/../../backend/assets/logo.png");
        let assets = PdfAssets::load(DEJAVU_DIR, logo).unwrap();
        assert!(assets.logo.as_ref().unwrap().alpha.is_some());
        let pdf = render(&assets, &input(2, 0)).unwrap();
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.contains("/SMask") && s.contains("/I1"));
        assert!(PdfAssets::load(DEJAVU_DIR, "/tidak/ada.png").unwrap().logo.is_none());
    }
}

