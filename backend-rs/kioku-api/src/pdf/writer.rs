//! Operasi halaman (`doc::Op`) → byte PDF. Font: Type0/CIDFontType2 `Identity-H` dengan subset
//! TrueType (`subsetter`), lebar dari `cw` fpdf2, dan `ToUnicode` supaya teks bisa diekstrak
//! (pembanding paritas membaca teks per halaman). Alias `{nb}` diganti jumlah halaman di sini.

use std::collections::BTreeMap;
use std::io::Write as _;

use anyhow::anyhow;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Filter, Finish, Name, Pdf, Rect, Ref, Str};
use subsetter::GlyphRemapper;

use super::doc::{Op, NB_ALIAS};
use super::font::{Font, Style};
use super::PdfAssets;

pub(crate) fn deflate(data: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data).expect("tulis ke Vec tidak gagal");
    enc.finish().expect("tulis ke Vec tidak gagal")
}

/// Nomor font `/F{i}` mengikuti urutan `add_font` di `services/pdf.py`.
fn font_index(style: Style) -> usize {
    match style {
        Style::Regular => 1,
        Style::Bold => 2,
        Style::Italic => 3,
        Style::BoldItalic => 4,
    }
}

struct UsedFont {
    remapper: GlyphRemapper,
    /// glyph baru → karakter (untuk ToUnicode) dan lebar `cw`
    glyphs: BTreeMap<u16, (char, u32)>,
}

pub fn write(pages: &[Vec<Op>], assets: &PdfAssets) -> anyhow::Result<Vec<u8>> {
    let nb = pages.len().to_string();
    let mut used: BTreeMap<usize, (Style, UsedFont)> = BTreeMap::new();
    let mut contents: Vec<(Vec<u8>, Vec<usize>, bool)> = Vec::with_capacity(pages.len());
    for ops in pages {
        let mut buf = String::new();
        let mut fonts_on_page = Vec::new();
        let mut image = false;
        for op in ops {
            match op {
                Op::Raw(s) => {
                    image |= s.ends_with("/I1 Do Q");
                    buf.push_str(s);
                }
                Op::Font(style, size) => {
                    let i = font_index(*style);
                    if !fonts_on_page.contains(&i) {
                        fonts_on_page.push(i);
                    }
                    buf.push_str(&format!("BT /F{i} {size:.2} Tf ET"));
                }
                Op::Text { x, y, style, text, tj } => {
                    let font = assets.fonts.get(*style);
                    let entry = used.entry(font_index(*style)).or_insert_with(|| {
                        let mut remapper = GlyphRemapper::new();
                        remapper.remap(0);
                        (*style, UsedFont { remapper, glyphs: BTreeMap::new() })
                    });
                    let text = text.replace(NB_ALIAS, &nb);
                    // Kata-kata dipisah di spasi (untuk TJ); karakter tanpa glyph dilewati seperti fpdf2.
                    let mut words = vec![String::new()];
                    for c in text.chars() {
                        if let Some(g) = font.glyph(c) {
                            let new = entry.1.remapper.remap(g);
                            entry.1.glyphs.entry(new).or_insert((c, font.cw(c)));
                            if c == ' ' && tj.is_some() {
                                words.push(String::new());
                            }
                            words.last_mut().expect("minimal satu kata").push_str(&format!("{new:04X}"));
                        }
                    }
                    match tj {
                        Some(adj) => {
                            let parts: Vec<String> = words
                                .iter()
                                .enumerate()
                                .map(|(i, w)| if i == 0 { format!("<{w}>") } else { format!("{adj:.3}<{w}>") })
                                .collect();
                            buf.push_str(&format!("BT {x:.2} {y:.2} Td [{}] TJ ET", parts.join(" ")));
                        }
                        None => buf.push_str(&format!("BT {x:.2} {y:.2} Td <{}> Tj ET", words.concat())),
                    }
                }
            }
            buf.push('\n');
        }
        contents.push((deflate(buf.as_bytes()), fonts_on_page, image));
    }

    let mut pdf = Pdf::new();
    let mut next = 1;
    let mut alloc = || {
        let r = Ref::new(next);
        next += 1;
        r
    };
    let catalog = alloc();
    let tree = alloc();
    let mut referenced: Vec<usize> = contents.iter().flat_map(|c| c.1.iter().copied()).chain(used.keys().copied()).collect();
    referenced.sort_unstable();
    referenced.dedup();
    let font_refs: BTreeMap<usize, Ref> = referenced.into_iter().map(|i| (i, alloc())).collect();
    let image_ref = assets.logo.as_ref().map(|_| (alloc(), alloc()));
    let page_refs: Vec<(Ref, Ref)> = pages.iter().map(|_| (alloc(), alloc())).collect();

    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree).kids(page_refs.iter().map(|p| p.0)).count(pages.len() as i32);
    for ((page_ref, content_ref), (data, fonts_on_page, image)) in page_refs.iter().zip(&contents) {
        let mut page = pdf.page(*page_ref);
        page.media_box(Rect::new(0.0, 0.0, 595.28, 841.89)).parent(tree).contents(*content_ref);
        let mut res = page.resources();
        let mut fonts = res.fonts();
        // Font yang dipilih di halaman (Tf) ditambah yang dipakai teksnya; fpdf2 juga mendaftarkan per halaman.
        for (i, r) in &font_refs {
            if fonts_on_page.contains(i) || used.contains_key(i) {
                fonts.pair(Name(format!("F{i}").as_bytes()), *r);
            }
        }
        fonts.finish();
        if let (true, Some((img, _))) = (*image, image_ref) {
            res.x_objects().pair(Name(b"I1"), img);
        }
        res.finish();
        page.finish();
        pdf.stream(*content_ref, data).filter(Filter::FlateDecode);
    }

    for (i, font_ref) in &font_refs {
        let style = match used.get(i) {
            Some((s, _)) => *s,
            None => [Style::Regular, Style::Bold, Style::Italic, Style::BoldItalic][i - 1],
        };
        let font = assets.fonts.get(style);
        let empty = UsedFont { remapper: GlyphRemapper::new(), glyphs: BTreeMap::new() };
        let u = used.get(i).map(|(_, u)| u).unwrap_or(&empty);
        write_font(&mut pdf, &mut alloc, *font_ref, font, u)?;
    }

    if let (Some(logo), Some((img, mask))) = (&assets.logo, image_ref) {
        let mut x = pdf.image_xobject(img, &logo.rgb);
        x.filter(Filter::FlateDecode);
        x.width(logo.width as i32).height(logo.height as i32).bits_per_component(8);
        x.color_space().device_rgb();
        if logo.alpha.is_some() {
            x.s_mask(mask);
        }
        x.finish();
        if let Some(alpha) = &logo.alpha {
            let mut m = pdf.image_xobject(mask, alpha);
            m.filter(Filter::FlateDecode);
            m.width(logo.width as i32).height(logo.height as i32).bits_per_component(8);
            m.color_space().device_gray();
            m.finish();
        }
    }
    Ok(pdf.finish())
}

fn write_font(pdf: &mut Pdf, alloc: &mut impl FnMut() -> Ref, type0: Ref, font: &Font, used: &UsedFont) -> anyhow::Result<()> {
    let (cid, desc, file, cmap) = (alloc(), alloc(), alloc(), alloc());
    let base = format!("KIOKU+{}", font.name);
    let base_name = Name(base.as_bytes());
    let system = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"UCS"), supplement: 0 };

    pdf.type0_font(type0).base_font(base_name).encoding_predefined(Name(b"Identity-H")).descendant_font(cid).to_unicode(cmap);

    let mut c = pdf.cid_font(cid);
    c.subtype(CidFontType::Type2).base_font(base_name).system_info(system).font_descriptor(desc);
    c.default_width(font.default_width as f32);
    let mut w = c.widths();
    for (gid, (_, cw)) in &used.glyphs {
        w.consecutive(*gid, [*cw as f32]);
    }
    w.finish();
    c.cid_to_gid_map_predefined(Name(b"Identity"));
    c.finish();

    let d = &font.desc;
    let mut fd = pdf.font_descriptor(desc);
    fd.name(base_name)
        .flags(FontFlags::from_bits_truncate(d.flags))
        .bbox(Rect::new(d.bbox[0] as f32, d.bbox[1] as f32, d.bbox[2] as f32, d.bbox[3] as f32))
        .italic_angle(d.italic_angle)
        .ascent(d.ascent as f32)
        .descent(d.descent as f32)
        .cap_height(d.cap_height as f32)
        .stem_v(d.stem_v as f32)
        .missing_width(font.default_width as f32)
        .font_file2(file);
    fd.finish();

    let subset = subsetter::subset(&font.data, 0, &used.remapper).map_err(|e| anyhow!("subset font {}: {e:?}", font.name))?;
    pdf.stream(file, &deflate(&subset)).filter(Filter::FlateDecode);

    let mut map = UnicodeCmap::new(Name(b"Kioku-UCS"), system);
    for (gid, (ch, _)) in &used.glyphs {
        map.pair(*gid, *ch);
    }
    pdf.cmap(cmap, &map.finish());
    Ok(())
}
