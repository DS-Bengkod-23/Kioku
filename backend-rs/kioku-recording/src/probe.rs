//! Tiruan `mutagen.File(io.BytesIO(data))` (mutagen 1.48.1) seperti dipakai `store_recording_result`:
//! jenis file yang dipilih mutagen dan `info.length`-nya. Dicocokkan dengan mutagen asli lewat
//! korpus `parity/oracle/audio` (`oracle.json` → `mutagen`).
//!
//! Yang ditiru persis: pemilihan format lewat `score()` seluruh 24 format mutagen (tanpa nama
//! file, karena BytesIO tidak punya nama), dan pemuatan lengkap MP3 (ID3v2 header, sinkronisasi
//! frame MPEG, Xing/Info + LAME, VBRI, estimasi CBR), MP4 (atom, `hdlr`/`mdhd`/`mvhd`, entri
//! `stsd`) dan WAVE (chunk RIFF, `fmt `, `data`, chunk `id3`).
//!
//! Perbedaan disengaja (hanya file rusak yang sangat jarang): format selain MP3/MP4/WAVE yang
//! menang skor dianggap berhasil dimuat (Python bisa gagal memuat → "tidak dapat dibaca", Rust
//! "tidak sesuai"); isi frame ID3, tag `ilst`/bab MP4 dan atom `esds`/`alac`/`dac3` tidak diurai
//! (kerusakan di dalamnya membuat mutagen gagal, Rust tidak); quirk header ID3 extended yang
//! sebenarnya berisi frame tidak ditiru.

/// Sumber byte dengan akses acak; bacaan melewati akhir file dipotong (seperti `read()` Python).
pub trait Src {
    fn len(&self) -> u64;
    fn read_at(&self, off: u64, n: usize) -> Vec<u8>;
}

impl Src for &[u8] {
    fn len(&self) -> u64 {
        <[u8]>::len(self) as u64
    }
    fn read_at(&self, off: u64, n: usize) -> Vec<u8> {
        let start = usize::try_from(off).unwrap_or(usize::MAX).min(<[u8]>::len(self));
        let end = start.saturating_add(n).min(<[u8]>::len(self));
        self[start..end].to_vec()
    }
}

/// File di disk (upload di-spool ke disk, hasil ffmpeg): tidak dimuat utuh ke RAM.
pub struct FileSrc {
    file: std::fs::File,
    len: u64,
}

impl FileSrc {
    pub fn open(path: &std::path::Path) -> std::io::Result<FileSrc> {
        let file = std::fs::File::open(path)?;
        let len = file.metadata()?.len();
        Ok(FileSrc { file, len })
    }
}

impl Src for FileSrc {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, off: u64, n: usize) -> Vec<u8> {
        use std::os::unix::fs::FileExt;
        if off >= self.len {
            return Vec::new();
        }
        let n = n.min((self.len - off) as usize);
        let mut buf = vec![0u8; n];
        let mut got = 0;
        while got < n {
            match self.file.read_at(&mut buf[got..], off + got as u64) {
                Ok(0) | Err(_) => break,
                Ok(k) => got += k,
            }
        }
        buf.truncate(got);
        buf
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mp3,
    Mp4,
    Wave,
    /// Format lain yang menang skor (nama kelas mutagen), dianggap berhasil dimuat.
    Other(&'static str),
}

impl Kind {
    /// Nama kelas mutagen (`type(audio).__name__`).
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Mp3 => "MP3",
            Kind::Mp4 => "MP4",
            Kind::Wave => "WAVE",
            Kind::Other(n) => n,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probed {
    pub kind: Kind,
    /// `info.length`; `None` untuk `Kind::Other` (tidak diurai).
    pub length: Option<f64>,
}

/// Hasil pemeriksaan untuk ekstensi yang diklaim, seperti urutan `store_recording_result`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Check {
    /// `File tidak dapat dibaca sebagai audio yang valid.`
    Unreadable,
    /// `Isi file tidak sesuai dengan ekstensi yang diklaim.`
    Mismatch,
    Ok(f64),
}

/// `_MUTAGEN_TYPE_BY_EXT` di services/recording.py.
pub fn expected_kind(ext: &str) -> Option<Kind> {
    match ext {
        "mp3" => Some(Kind::Mp3),
        "mp4" | "m4a" => Some(Kind::Mp4),
        "wav" => Some(Kind::Wave),
        _ => None,
    }
}

/// Ekstensi yang bisa diperiksa Rust (durasi format lain tidak diurai); gateway menolak start
/// kalau `ALLOWED_AUDIO_FORMATS` berisi yang lain.
pub const SUPPORTED_EXTS: &[&str] = &["mp3", "mp4", "m4a", "wav"];

pub fn check(src: &dyn Src, ext: &str) -> Check {
    let Some(p) = probe(src) else { return Check::Unreadable };
    match expected_kind(ext) {
        Some(k) if k != p.kind => Check::Mismatch,
        // Kind::Other hanya bisa lolos ke sini untuk ekstensi tak terdaftar, yang ditolak saat start.
        _ => p.length.map(Check::Ok).unwrap_or(Check::Mismatch),
    }
}

/// `mutagen.File(fileobj)`: None kalau tidak ada format dengan skor > 0 atau pemuatan gagal.
pub fn probe(src: &dyn Src) -> Option<Probed> {
    let header = src.read_at(0, 128);
    let footer = src.read_at(src.len().saturating_sub(160), 160);
    let winner = pick_kind(&header, &footer)?;
    let length = match winner {
        Kind::Mp3 => Some(mp3_length(src)?),
        Kind::Mp4 => Some(mp4_length(src)?),
        Kind::Wave => Some(wave_length(src)?),
        Kind::Other(_) => None,
    };
    Some(Probed { kind: winner, length })
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

const ASF_GUID: [u8; 16] = [0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C];

/// `score()` tiap format di urutan `options`, lalu `results.sort()` dan ambil yang terakhir:
/// skor tertinggi, seri → nama kelas terbesar.
fn pick_kind(h: &[u8], footer: &[u8]) -> Option<Kind> {
    let sw = |p: &[u8]| h.starts_with(p) as i32;
    let has = |p: &[u8]| contains(h, p) as i32;
    let ogg = sw(b"OggS");
    let id3 = sw(b"ID3");
    let scores: [(i32, &'static str); 24] = [
        ((h.starts_with(b"ID3") || h.starts_with(b"\xFF\xF2") || h.starts_with(b"\xFF\xF3") || h.starts_with(b"\xFF\xFA") || h.starts_with(b"\xFF\xFB")) as i32 * 2, "MP3"),
        (id3 + sw(b"TTA"), "TrueAudio"),
        (ogg * (has(b"\x80theora") + has(b"\x81theora")) * 2, "OggTheora"),
        (ogg * has(b"Speex   "), "OggSpeex"),
        (ogg * has(b"\x01vorbis"), "OggVorbis"),
        (ogg * (has(b"FLAC") + has(b"fLaC")), "OggFLAC"),
        (sw(b"fLaC"), "FLAC"),
        (sw(b"FORM") * 2, "AIFF"),
        (contains(footer, b"APETAGEX") as i32 - id3, "APEv2File"),
        (has(b"ftyp") + has(b"mp4"), "MP4"),
        (id3, "ID3FileType"),
        (sw(b"wvpk") * 2, "WavPack"),
        (sw(b"MP+") + sw(b"MPCK"), "Musepack"),
        (sw(b"MAC "), "MonkeysAudio"),
        (sw(b"OFR"), "OptimFROG"),
        (sw(&ASF_GUID) * 2, "ASF"),
        (ogg * has(b"OpusHead"), "OggOpus"),
        (has(b"ADIF"), "AAC"),
        (sw(b"\x0b\x77") * 2, "AC3"),
        // header MThd DAN nama .mid/.midi; tanpa nama file selalu 0
        (0, "SMF"),
        (sw(b"tBaK"), "TAK"),
        (sw(b"DSD ") * 2, "DSF"),
        (sw(b"FRM8") * 2, "DSDIFF"),
        (sw(b"RIFF") + (h.get(8..12) == Some(b"WAVE".as_slice())) as i32, "WAVE"),
    ];
    let (score, name) = scores.into_iter().max_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(b.1)))?;
    if score <= 0 {
        return None;
    }
    Some(match name {
        "MP3" => Kind::Mp3,
        "MP4" => Kind::Mp4,
        "WAVE" => Kind::Wave,
        other => Kind::Other(other),
    })
}

fn u16be(b: &[u8], at: usize) -> u64 {
    u16::from_be_bytes([b[at], b[at + 1]]) as u64
}
fn u32be(b: &[u8], at: usize) -> u64 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as u64
}
fn u64be(b: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(b[at..at + 8].try_into().unwrap())
}
fn u32le(b: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as u64
}
fn u16le(b: &[u8], at: usize) -> u64 {
    u16::from_le_bytes([b[at], b[at + 1]]) as u64
}

/// `BitPaddedInt(bytes)`: 7 bit per byte, big-endian.
fn bitpadded(b: &[u8]) -> u64 {
    b.iter().fold(0u64, |acc, x| (acc << 7) | (x & 0x7f) as u64)
}
fn synchsafe(b: &[u8]) -> bool {
    b.iter().all(|x| x & 0x80 == 0)
}

// ------------------------------------------------------------------------------------ ID3

/// `find_id3v1` menemukan tag (dipakai saat header ID3v2 tidak ada / versinya tak didukung).
fn has_id3v1(src: &dyn Src) -> bool {
    let extra = 3u64; // b"APETAGEX".index(b"TAG")
    let data = src.read_at(src.len().saturating_sub(128 + extra), (128 + extra) as usize);
    let Some(idx) = data.windows(3).position(|w| w == b"TAG") else { return false };
    if let Some(ape) = data.windows(8).position(|w| w == b"APETAGEX") {
        if idx == ape + extra as usize {
            return false;
        }
    }
    (124..=128).contains(&(data.len() - idx))
}

/// `ID3(fileobj)` mulai dari `at`: Ok(Some(ukuran tag)) kalau ada header v2, Ok(None) kalau tidak
/// ada tag (atau hanya v1 → offset 0, setara), Err kalau mutagen melempar error.
fn id3v2_size(src: &dyn Src, at: u64) -> Result<Option<u64>, ()> {
    let h = src.read_at(at, 10);
    if h.len() != 10 || &h[..3] != b"ID3" {
        return Ok(None);
    }
    let (vmaj, flags) = (h[3], h[4]);
    if !(2..=4).contains(&vmaj) {
        // ID3UnsupportedVersionError: hanya selamat kalau ada tag ID3v1.
        return if has_id3v1(src) { Ok(None) } else { Err(()) };
    }
    if !synchsafe(&h[6..10]) {
        return Err(());
    }
    if (vmaj == 4 && flags & 0x0f != 0) || (vmaj == 3 && flags & 0x1f != 0) {
        return Err(());
    }
    let size = bitpadded(&h[6..10]) + 10;
    let need = if flags & 0x40 != 0 {
        let ext = src.read_at(at + 10, 4);
        if ext.len() != 4 {
            return Err(());
        }
        let extsize: i64 = if vmaj == 4 {
            if !synchsafe(&ext) {
                return Err(());
            }
            bitpadded(&ext) as i64 - 4
        } else {
            u32be(&ext, 0) as i64
        };
        if extsize < 0 {
            return Err(());
        }
        let data = size as i64 - 10 - 4 - extsize;
        if data < 0 {
            return Err(());
        }
        14 + extsize as u64 + data as u64
    } else {
        size
    };
    if at + need > src.len() {
        return Err(()); // read_full: not enough data
    }
    Ok(Some(size))
}

// ------------------------------------------------------------------------------------ MP3

#[derive(Clone)]
struct Frame {
    offset: u64,
    next: u64,
    bitrate: u64,
    length: Option<f64>,
    sketchy: bool,
}

const BR_V1: [[u64; 15]; 3] = [
    [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
    [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
    [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
];
const BR_V2: [[u64; 15]; 2] = [
    [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
    [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
];

/// `MPEGFrame(fileobj)` di posisi `off`; None = HeaderNotFoundError.
fn mpeg_frame(src: &dyn Src, off: u64) -> Option<Frame> {
    let b = src.read_at(off, 4);
    if b.len() < 4 || b[0] != 0xff || b[1] & 0xe0 != 0xe0 {
        return None;
    }
    let version = (b[1] >> 3) & 3;
    let layer_bits = (b[1] >> 1) & 3;
    let bitrate_idx = (b[2] >> 4) as usize;
    let sr_idx = ((b[2] >> 2) & 3) as usize;
    let padding = ((b[2] >> 1) & 1) as u64;
    let mode = (b[3] >> 6) & 3;
    if version == 1 || layer_bits == 0 || sr_idx == 3 || bitrate_idx == 15 || bitrate_idx == 0 {
        return None;
    }
    // version: [2.5, None, 2, 1][bits] → 25 / 20 / 10 (kali 10, supaya bisa dibandingkan)
    let v10 = [25, 0, 20, 10][version as usize];
    let layer = 4 - layer_bits as u64;
    let kbps = if v10 == 10 { BR_V1[layer as usize - 1][bitrate_idx] } else { BR_V2[(layer != 1) as usize][bitrate_idx] };
    let bitrate = kbps * 1000;
    let sample_rate = match v10 {
        10 => [44100, 48000, 32000][sr_idx],
        20 => [22050, 24000, 16000][sr_idx],
        _ => [11025, 12000, 8000][sr_idx],
    };
    let (frame_size, slot) = if layer == 1 {
        (384u64, 4u64)
    } else if v10 >= 20 && layer == 3 {
        (576, 1)
    } else {
        (1152, 1)
    };
    let frame_length = ((frame_size / 8 * bitrate) / sample_rate + padding) * slot;
    let mut frame = Frame { offset: off, next: off + frame_length, bitrate, length: None, sketchy: true };
    if layer == 3 {
        let xing_off = match (v10 == 10, mode != 3) {
            (true, true) => 36,
            (true, false) => 21,
            (false, true) => 21,
            (false, false) => 13,
        };
        if let Some((frames, lame_delay)) = xing(src, off + xing_off) {
            frame.sketchy = false;
            if let Some(frames) = frames {
                let mut samples = (frame_size * frames) as i64;
                if let Some((start, end)) = lame_delay {
                    samples -= start as i64 + end as i64;
                }
                frame.length = Some(samples.max(0) as f64 / sample_rate as f64);
            }
        } else if let Some(vbri_frames) = vbri(src, off + 36) {
            frame.sketchy = false;
            frame.length = Some((frame_size * vbri_frames) as f64 / sample_rate as f64);
        }
    }
    Some(frame)
}

/// `XingHeader(fileobj)`: Some((frames atau None kalau -1, (delay, padding) LAME kalau ada)).
#[allow(clippy::type_complexity)]
fn xing(src: &dyn Src, at: u64) -> Option<(Option<u64>, Option<(u64, u64)>)> {
    let d = src.read_at(at, 8);
    if d.len() != 8 || !(&d[..4] == b"Xing" || &d[..4] == b"Info") {
        return None;
    }
    let flags = u32be(&d, 4);
    let mut pos = at + 8;
    let mut frames = None;
    let mut field = |len: usize| -> Option<Vec<u8>> {
        let v = src.read_at(pos, len);
        pos += len as u64;
        (v.len() == len).then_some(v)
    };
    if flags & 1 != 0 {
        frames = Some(u32be(&field(4)?, 0));
    }
    if flags & 2 != 0 {
        field(4)?;
    }
    if flags & 4 != 0 {
        field(100)?;
    }
    if flags & 8 != 0 {
        field(4)?;
    }
    Some((frames, lame_delays(src, pos)))
}

/// `LAMEHeader.parse_version` + `LAMEHeader(...)`: (encoder_delay_start, encoder_padding_end).
fn lame_delays(src: &dyn Src, at: u64) -> Option<(u64, u64)> {
    let data = src.read_at(at, 20);
    if data.len() != 20 || !(data.starts_with(b"LAME") || data.starts_with(b"L3.99")) {
        return None;
    }
    let rest: &[u8] = {
        let i = data.iter().position(|c| !b"EMAL".contains(c)).unwrap_or(data.len());
        &data[i..]
    };
    let major = rest.first()?;
    let after_major = &rest[1..];
    let after_dots = &after_major[after_major.iter().position(|c| *c != b'.').unwrap_or(after_major.len())..];
    let ndig = after_dots.iter().take_while(|c| c.is_ascii_digit()).count();
    if !major.is_ascii_digit() || ndig == 0 {
        return None; // int() ValueError → LAMEError
    }
    let major = (major - b'0') as u64;
    let minor: u64 = std::str::from_utf8(&after_dots[..ndig]).ok()?.parse().ok()?;
    let tail = &after_dots[ndig..];
    let old = (major, minor) < (3, 90)
        || ((major, minor) == (3, 90) && tail.len() >= 11 && tail.get(tail.len() - 11..tail.len() - 10) == Some(b"(".as_slice()));
    if old || tail.len() < 11 {
        return None; // tanpa header LAME (atau LAMEError)
    }
    let p = src.read_at(at + 20 - 11, 27);
    if p.len() != 27 || p[0] >> 4 != 0 {
        return None;
    }
    // byte 12..15 payload: encoder_delay_start (12 bit) + encoder_padding_end (12 bit)
    let delay = ((p[12] as u64) << 4) | (p[13] as u64 >> 4);
    let pad = (((p[13] & 0x0f) as u64) << 8) | p[14] as u64;
    Some((delay, pad))
}

/// `VBRIHeader(fileobj)`: jumlah frame.
fn vbri(src: &dyn Src, at: u64) -> Option<u64> {
    let d = src.read_at(at, 26);
    if d.len() != 26 || !d.starts_with(b"VBRI") || u16be(&d, 4) != 1 {
        return None;
    }
    let frames = u32be(&d, 14);
    let (num, entry) = (u16be(&d, 18), u16be(&d, 22));
    let toc = (entry * num) as usize;
    if src.read_at(at + 26, toc).len() != toc || !(entry == 2 || entry == 4) {
        return None;
    }
    Some(frames)
}

/// `skip_id3`: lewati semua tag ID3v2 bertumpuk.
fn skip_id3(src: &dyn Src, mut pos: u64) -> u64 {
    loop {
        let d = src.read_at(pos, 10);
        if d.len() == 10 && &d[..3] == b"ID3" {
            let size = bitpadded(&d[6..10]);
            if size > 0 {
                pos += 10 + size;
                continue;
            }
        }
        return pos;
    }
}

/// `MP3(fileobj)` → `info.length`.
fn mp3_length(src: &dyn Src) -> Option<f64> {
    let offset = id3v2_size(src, 0).ok()?.unwrap_or(0);
    let start = skip_id3(src, offset);
    const MAX_READ: usize = 1024 * 1024;
    let window = src.read_at(start, MAX_READ);
    let mut max_syncs = 1500;
    let mut first: Option<Frame> = None;
    for i in 0..window.len().saturating_sub(1) {
        if window[i] != 0xff || window[i + 1] & 0xe0 != 0xe0 {
            continue;
        }
        max_syncs -= 1;
        if max_syncs <= 0 {
            break;
        }
        let mut frames: Vec<Frame> = Vec::new();
        let mut cur = start + i as u64;
        for _ in 0..4 {
            let Some(f) = mpeg_frame(src, cur) else { break };
            cur = f.next;
            let done = !f.sketchy;
            frames.push(f);
            if done {
                break;
            }
        }
        // Simpan frame pertama kalau minimal 2 frame berurutan, untuk jaga-jaga.
        if frames.len() >= 2 && first.is_none() {
            first = Some(frames[0].clone());
        }
        // Frame terakhir punya header VBR yang valid → pakai itu.
        if frames.last().is_some_and(|f| !f.sketchy) {
            first = frames.pop();
            break;
        }
        // Cukup banyak frame valid → pakai yang pertama.
        if frames.len() >= 4 {
            first = Some(frames.swap_remove(0));
            break;
        }
    }
    let f = first?;
    Some(match f.length {
        Some(l) => l,
        None => (8 * (src.len() - f.offset)) as f64 / f.bitrate as f64,
    })
}

// ------------------------------------------------------------------------------------ MP4

const CONTAINERS: &[&[u8]] = &[b"moov", b"udta", b"trak", b"mdia", b"meta", b"ilst", b"stbl", b"minf", b"moof", b"traf"];

struct Atom {
    name: [u8; 4],
    offset: u64,
    length: u64,
    data_offset: u64,
    children: Option<Vec<Atom>>,
}

impl Atom {
    fn data_len(&self) -> u64 {
        self.length - (self.data_offset - self.offset)
    }
    /// `Atom.read`: (lengkap?, payload).
    fn read(&self, src: &dyn Src) -> (bool, Vec<u8>) {
        let n = self.data_len() as usize;
        let d = src.read_at(self.data_offset, n);
        (d.len() == n, d)
    }
    fn child(&self, path: &[&[u8]]) -> Option<&Atom> {
        let Some((first, rest)) = path.split_first() else { return Some(self) };
        self.children.as_ref()?.iter().find(|c| &c.name == *first)?.child(rest)
    }
}

/// `Atom(fileobj, level)` di `off` dalam sumber sepanjang `end`; mengembalikan atom dan posisi
/// file setelahnya (untuk container: setelah anak terakhir, bisa melewati akhir atom).
fn parse_atom(src: &dyn Src, off: u64, end: u64, level: u32) -> Result<(Atom, u64), ()> {
    let h = src.read_at(off, 8);
    if h.len() < 8 {
        return Err(());
    }
    let mut length = u32be(&h, 0);
    let name: [u8; 4] = h[4..8].try_into().unwrap();
    let mut data_offset = off + 8;
    if length == 1 {
        let l = src.read_at(off + 8, 8);
        if l.len() < 8 {
            return Err(());
        }
        length = u64be(&l, 0);
        data_offset += 8;
        if length < 16 {
            return Err(());
        }
    } else if length == 0 {
        if level != 0 {
            return Err(());
        }
        length = end - off;
    } else if length < 8 {
        return Err(());
    }
    let mut atom = Atom { name, offset: off, length, data_offset, children: None };
    if CONTAINERS.contains(&name.as_slice()) {
        let mut pos = data_offset + if &name == b"meta" { 4 } else { 0 };
        let mut children = Vec::new();
        while pos < off + length {
            let (c, next) = parse_atom(src, pos, end, level + 1)?;
            children.push(c);
            pos = next;
        }
        atom.children = Some(children);
        Ok((atom, pos))
    } else {
        Ok((atom, off + length))
    }
}

/// `parse_full_atom`: (versi, payload setelah 4 byte versi+flags).
fn full_atom(d: &[u8]) -> Option<(u8, &[u8])> {
    (d.len() >= 4).then(|| (d[0], &d[4..]))
}

/// `MP4(fileobj)` → `info.length`.
fn mp4_length(src: &dyn Src) -> Option<f64> {
    let end = src.len();
    let mut atoms = Vec::new();
    let mut pos = 0;
    while pos + 8 <= end {
        let (a, next) = parse_atom(src, pos, end, 0).ok()?;
        atoms.push(a);
        pos = next;
    }
    let moov = atoms.iter().find(|a| &a.name == b"moov")?;
    let mut sound = None;
    for trak in moov.children.iter().flatten().filter(|a| &a.name == b"trak") {
        let hdlr = trak.child(&[b"mdia", b"hdlr"])?; // KeyError → gagal
        let (ok, data) = hdlr.read(src);
        if !ok {
            return None;
        }
        if data.get(8..12) == Some(b"soun".as_slice()) {
            sound = Some(trak);
            break;
        }
    }
    let Some(trak) = sound else {
        // Tanpa trek audio: panjang dari mvhd, atau 0.0 kalau mvhd juga tidak ada (MP4NoTrackError).
        let Some(mvhd) = moov.child(&[b"mvhd"]) else { return Some(0.0) };
        let (ok, data) = mvhd.read(src);
        let (version, d) = full_atom(&data).filter(|_| ok)?;
        let (timescale, duration) = match version {
            0 => (u32be(d.get(8..16)?, 0), u32be(d.get(8..16)?, 4)),
            1 => (u32be(d.get(16..28)?, 0), u64be(d.get(16..28)?, 4)),
            _ => return Some(0.0),
        };
        if timescale == 0 {
            return None; // ZeroDivisionError
        }
        return Some(duration as f64 / timescale as f64);
    };
    let mdhd = trak.child(&[b"mdia", b"mdhd"])?;
    let (ok, data) = mdhd.read(src);
    let (version, d) = full_atom(&data).filter(|_| ok)?;
    let (unit, length) = match version {
        0 => {
            let f = d.get(8..16)?;
            (u32be(f, 0), u32be(f, 4))
        }
        1 => {
            let f = d.get(16..28)?;
            (u32be(f, 0), u64be(f, 4))
        }
        _ => return None,
    };
    let result = if unit == 0 { 0.0 } else { length as f64 / unit as f64 };
    if let Some(stsd) = trak.child(&[b"mdia", b"minf", b"stbl", b"stsd"]) {
        stsd_ok(src, stsd)?;
    }
    Some(result)
}

/// `_parse_stsd` + kerangka `AudioSampleEntry` (tanpa esds/alac/dac3).
fn stsd_ok(src: &dyn Src, stsd: &Atom) -> Option<()> {
    let (ok, data) = stsd.read(src);
    let (version, d) = full_atom(&data).filter(|_| ok)?;
    if version != 0 || d.len() < 4 {
        return None;
    }
    if u32be(d, 0) == 0 {
        return Some(());
    }
    let entries: &[u8] = &d[4..];
    let (entry, _) = parse_atom(&entries, 0, entries.len() as u64, 0).ok()?;
    let (ok, payload) = entry.read(&entries);
    if !ok || payload.len() < 28 {
        return None;
    }
    let extra: &[u8] = &payload[28..];
    parse_atom(&extra, 0, extra.len() as u64, 0).ok()?;
    Some(())
}

// ------------------------------------------------------------------------------------ WAVE

struct Chunk {
    id: String,
    offset: u64,
    data_offset: u64,
    data_size: u64,
}

impl Chunk {
    fn size(&self) -> u64 {
        8 + self.data_size + self.data_size % 2
    }
}

enum ChunkErr {
    /// EmptyChunk / InvalidChunk: daftar subchunk berhenti di sini.
    Stop,
    /// `error` lain: pemuatan gagal.
    Fatal,
}

/// `str.rstrip()` untuk teks ASCII.
fn rstrip_ascii(s: &str) -> &str {
    s.trim_end_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r', '\x1c', '\x1d', '\x1e', '\x1f'])
}

/// `RiffChunk.parse` di `off`; untuk RIFF/LIST juga membaca nama container (4 byte).
fn parse_chunk(src: &dyn Src, off: u64) -> Result<(Chunk, Option<String>), ChunkErr> {
    let h = src.read_at(off, 8);
    if h.len() < 8 {
        return Err(ChunkErr::Stop);
    }
    if !h[..4].is_ascii() {
        return Err(ChunkErr::Stop);
    }
    let id = rstrip_ascii(std::str::from_utf8(&h[..4]).unwrap()).to_string();
    let valid = !id.is_empty() && id.len() <= 4 && id.bytes().all(|c| (b' '..=b'~').contains(&c));
    if !valid {
        return Err(ChunkErr::Stop);
    }
    let chunk = Chunk { id, offset: off, data_offset: off + 8, data_size: u32le(&h, 4) };
    if chunk.id == "RIFF" || chunk.id == "LIST" {
        if chunk.data_size < 4 {
            return Err(ChunkErr::Stop);
        }
        let name = src.read_at(off + 8, 4);
        if !name.is_ascii() {
            return Err(ChunkErr::Fatal);
        }
        return Ok((chunk, Some(String::from_utf8(name).unwrap())));
    }
    Ok((chunk, None))
}

/// `WAVE(fileobj)` → `info.length`.
fn wave_length(src: &dyn Src) -> Option<f64> {
    let (root, name) = parse_chunk(src, 0).ok()?;
    if root.id != "RIFF" || name.as_deref() != Some("WAVE") {
        return None;
    }
    let mut chunks = Vec::new();
    let mut next = root.data_offset + 4;
    while next < root.offset + root.size() {
        match parse_chunk(src, next) {
            Ok((c, _)) => {
                next = c.offset + c.size();
                chunks.push(c);
            }
            Err(ChunkErr::Stop) => break,
            Err(ChunkErr::Fatal) => return None,
        }
    }
    let find = |id: &str| chunks.iter().find(|c| c.id == id);
    let fmt = find("fmt")?;
    let data = src.read_at(fmt.data_offset, fmt.data_size as usize);
    if data.len() < 16 {
        return None;
    }
    // struct '<HHLLHH': audio_format, channels, sample_rate, byte_rate, block_align, bits_per_sample
    let (sample_rate, block_align) = (u32le(&data, 4), u16le(&data, 12));
    let mut samples = 0.0;
    if block_align > 0 {
        if let Some(d) = find("data") {
            samples = d.data_size as f64 / block_align as f64;
        }
    }
    let length = if sample_rate > 0 { samples / sample_rate as f64 } else { 0.0 };
    // Tag ID3 di chunk `id3`/`ID3`: header rusak membuat mutagen gagal memuat.
    if let Some(id3) = chunks.iter().find(|c| c.id == "id3" || c.id == "ID3") {
        id3v2_size(src, id3.data_offset).ok()?;
    }
    Some(length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kioku_common::pyjson::float_repr;

    #[test]
    fn matches_mutagen_on_corpus() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle");
        let oracle: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(format!("{dir}/oracle.json")).unwrap()).unwrap();
        let cases = oracle["mutagen"].as_object().expect("mutagen di oracle.json");
        assert!(cases.len() >= 20);
        for (name, want) in cases {
            let src = FileSrc::open(std::path::Path::new(&format!("{dir}/audio/{name}"))).unwrap();
            let got = probe(&src);
            match want["kind"].as_str() {
                None => assert!(got.is_none(), "{name}: mutagen None, Rust {got:?}"),
                Some(kind) => {
                    let got = got.unwrap_or_else(|| panic!("{name}: mutagen {kind}, Rust None"));
                    if matches!(kind, "MP3" | "MP4" | "WAVE") {
                        assert_eq!(got.kind.name(), kind, "{name}");
                        assert_eq!(float_repr(got.length.unwrap()), want["length"].as_str().unwrap(), "{name}");
                    } else {
                        assert_eq!(got.kind, Kind::Other(match kind {
                            "FLAC" => "FLAC",
                            "OggVorbis" => "OggVorbis",
                            other => panic!("{name}: jenis {other} belum ada di tes"),
                        }), "{name}");
                    }
                }
            }
        }
    }

    #[test]
    fn check_maps_extension_like_store_recording_result() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/audio");
        let open = |n: &str| FileSrc::open(std::path::Path::new(&format!("{dir}/{n}"))).unwrap();
        assert!(matches!(check(&open("pcm16.wav"), "wav"), Check::Ok(l) if l == 1.5));
        assert_eq!(check(&open("pcm16.wav"), "mp3"), Check::Mismatch);
        assert_eq!(check(&open("audio.flac"), "mp3"), Check::Mismatch);
        assert_eq!(check(&open("not_audio.txt"), "m4a"), Check::Unreadable);
        assert!(matches!(check(&open("aac.m4a"), "mp4"), Check::Ok(_)));
    }
}
