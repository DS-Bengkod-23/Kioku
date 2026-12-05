//! Email Kioku yang dikirim Rust, meniru `backend/app/services/email.py`:
//! - transport `_smtp_connection`: SMTP polos atau SMTP_SSL (`SMTP_USE_TLS`), login hanya kalau
//!   user & password terisi, tanpa STARTTLS;
//! - pengirim `SMTP_USER or "noreply@kioku.local"`;
//! - bagian HTML dengan aturan charset `MIMEText(body, "html")`: teks ASCII → `us-ascii` + `7bit`,
//!   selain itu `utf-8` + `base64`;
//! - template HTML persis f-string Python; teks dari pengguna (nama, judul, lokasi, tugas) di-escape
//!   seperti `html.escape` (`_esc` di Python).
//!
//! Diuji terhadap email asli Python di `parity/oracle/oracle.json` (`mail`, `reset_email`).

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, Timelike, Utc};

pub use crate::pycompat::py_html_escape as esc;
use lettre::message::header::{ContentTransferEncoding, ContentType};
use lettre::message::{Attachment, Body, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

pub use lettre;

#[derive(Clone, Debug)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub use_tls: bool,
}

/// Koneksi SMTP + alamat pengirim yang sudah divalidasi.
#[derive(Clone)]
pub struct Smtp {
    cfg: SmtpConfig,
    from: Mailbox,
}

impl Smtp {
    /// Python mengirim `From: <SMTP_USER>` apa adanya; lettre butuh alamat email yang sah, jadi
    /// SMTP_USER yang bukan alamat (mis. "apikey") ditolak di sini (saat start), dengan pesan jelas.
    pub fn new(cfg: SmtpConfig, needed_for: &str) -> anyhow::Result<Self> {
        let raw = if cfg.user.is_empty() { "noreply@kioku.local" } else { cfg.user.as_str() };
        let from = raw.parse::<Mailbox>().map_err(|e| {
            anyhow::anyhow!("SMTP_USER={raw:?} bukan alamat email yang sah ({e}); {needed_for} butuh alamat pengirim yang valid")
        })?;
        Ok(Smtp { cfg, from })
    }

    pub fn from(&self) -> Mailbox {
        self.from.clone()
    }

    fn transport(&self) -> anyhow::Result<AsyncSmtpTransport<Tokio1Executor>> {
        let s = &self.cfg;
        let mut b = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&s.host).port(s.port);
        if s.use_tls {
            b = b.tls(Tls::Wrapper(TlsParameters::new(s.host.clone())?));
        }
        if !s.user.is_empty() && !s.password.is_empty() {
            b = b.credentials(Credentials::new(s.user.clone(), s.password.clone()));
        }
        Ok(b.build())
    }

    /// Satu koneksi per email, seperti `with _smtp_connection() as conn` di Python.
    pub async fn send(&self, msg: Message) -> anyhow::Result<()> {
        self.transport()?.send(msg).await?;
        Ok(())
    }

    /// Seperti `message`, dengan header thread email notulen: `Message-ID` tetap (v1) atau acak +
    /// `In-Reply-To`/`References` ke ID v1 (v≥2).
    pub fn message_threaded(
        &self,
        to: &str,
        subject: &str,
        html: &str,
        attachments: Vec<SinglePart>,
        message_id: String,
        reply_to_root: Option<String>,
    ) -> anyhow::Result<Message> {
        let mut mp = MultiPart::mixed().singlepart(html_part(html)?);
        for a in attachments {
            mp = mp.singlepart(a);
        }
        let mut b = Message::builder().from(self.from()).to(to.parse()?).subject(subject).message_id(Some(message_id));
        if let Some(root) = reply_to_root {
            b = b.in_reply_to(root.clone()).references(root);
        }
        Ok(b.multipart(mp)?)
    }

    /// Kerangka pesan: From/To/Subject + `multipart/mixed` berisi bagian HTML (+ lampiran).
    pub fn message(&self, to: &str, subject: &str, html: &str, attachments: Vec<SinglePart>) -> anyhow::Result<Message> {
        let mut mp = MultiPart::mixed().singlepart(html_part(html)?);
        for a in attachments {
            mp = mp.singlepart(a);
        }
        Ok(Message::builder().from(self.from()).to(to.parse()?).subject(subject).multipart(mp)?)
    }
}

/// Bagian `text/html` dengan aturan charset `MIMEText` Python. Byte mentah (bukan `String`) supaya
/// lettre tidak mengubah akhir baris sebelum base64, sama seperti Python yang meng-encode apa adanya.
pub fn html_part(html: &str) -> anyhow::Result<SinglePart> {
    // Python mengirim teks ASCII sebagai 7bit berapa pun panjang barisnya; lettre hanya memilih 7bit
    // untuk baris ≤ 78 karakter, jadi body disusun sendiri. Batas keras SMTP (998 byte per baris) tetap
    // dihormati: lewat dari itu → base64 (hanya untuk judul/nama yang luar biasa panjang).
    if html.is_ascii() && html.lines().all(|l| l.len() <= 998) {
        // 7bit wajib CRLF (smtplib Python juga mengubah LF → CRLF saat `sendmail`).
        let crlf = html.replace("\r\n", "\n").replace('\n', "\r\n");
        let body = Body::dangerous_pre_encoded(crlf.into_bytes(), ContentTransferEncoding::SevenBit);
        return Ok(SinglePart::builder().header(ContentType::parse("text/html; charset=us-ascii")?).body(body));
    }
    let body = Body::new_with_encoding(html.as_bytes().to_vec(), ContentTransferEncoding::Base64)
        .map_err(|_| anyhow::anyhow!("body email tidak bisa di-encode base64"))?;
    Ok(SinglePart::builder().header(ContentType::TEXT_HTML).body(body))
}

/// `MIMEImage(png, "png")` + `Content-Disposition: attachment; filename="..."`.
pub fn png_attachment(filename: &str, png: Vec<u8>) -> anyhow::Result<SinglePart> {
    // MIMEImage selalu base64; lettre sendiri bisa memilih 7bit/QP tergantung isi.
    let body = Body::new_with_encoding(png, ContentTransferEncoding::Base64).map_err(|_| anyhow::anyhow!("PNG tidak bisa di-encode base64"))?;
    Ok(Attachment::new(filename.to_string()).body(body, ContentType::parse("image/png")?))
}

/// `services/datefmt.py::BULAN` (indeks = nomor bulan).
pub const BULAN: [&str; 13] = [
    "", "Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November",
    "Desember",
];

/// `to_wib`: WIB = UTC+7 tetap (Indonesia tanpa DST).
pub fn to_wib(dt: DateTime<Utc>) -> DateTime<FixedOffset> {
    dt.with_timezone(&FixedOffset::east_opt(7 * 3600).expect("offset WIB valid"))
}

/// `fmt_long_wib`: `05 Desember 2026 21:00 WIB` (jam rapat di email).
pub fn wib_long(dt: DateTime<Utc>) -> String {
    let d = to_wib(dt);
    format!("{:02} {} {} {:02}:{:02} WIB", d.day(), BULAN[d.month() as usize], d.year(), d.hour(), d.minute())
}

/// `date.strftime("%d %B %Y")`.
pub fn strftime_dby(d: NaiveDate) -> String {
    d.format("%d %B %Y").to_string()
}

pub fn invitation_subject(meeting_title: &str) -> String {
    format!("Undangan Rapat: {meeting_title}")
}

/// `send_invitation_email`: `location` kosong ditulis `-`.
pub fn invitation_html(recipient_name: &str, meeting_title: &str, scheduled_str: &str, location: &str, checkin_url: &str) -> String {
    let location_str = if location.is_empty() { "-" } else { location };
    let (recipient_name, meeting_title, location_str) = (esc(recipient_name), esc(meeting_title), esc(location_str));
    format!(
        "<html><body>\n<p>Yth. {recipient_name},</p>\n<p>Anda diundang untuk menghadiri rapat berikut:</p>\n<ul>\n  \
<li><b>Judul:</b> {meeting_title}</li>\n  <li><b>Waktu:</b> {scheduled_str}</li>\n  <li><b>Lokasi:</b> {location_str}</li>\n\
</ul>\n<p>Konfirmasi kehadiran Anda melalui tautan berikut:<br>\n<a href=\"{checkin_url}\">{checkin_url}</a></p>\n\
<p>Atau scan QR code yang terlampir pada email ini.</p>\n<p>Terima kasih.</p>\n</body></html>"
    )
}

/// `send_notulen_email`: subjek.
pub fn notulen_subject(meeting_title: &str) -> String {
    format!("Notulen Rapat: {meeting_title}")
}

/// `send_notulen_email`: body HTML; versi ≥ 2 diawali pemberitahuan pengganti.
pub fn notulen_html(recipient_name: &str, meeting_title: &str, scheduled_str: &str, checkin_url: &str, version: i32) -> String {
    let notice = if version >= 2 {
        format!("<p><b>Versi {version}</b> — versi ini menggantikan notulen sebelumnya.</p>\n")
    } else {
        String::new()
    };
    let (recipient_name, meeting_title) = (esc(recipient_name), esc(meeting_title));
    format!(
        "<html><body>\n{notice}<p>Yth. {recipient_name},</p>\n\
<p>Rapat <b>{meeting_title}</b> pada {scheduled_str} telah selesai diproses.</p>\n\
<p>Notulen lengkap (ringkasan, keputusan, dan action item Anda) tersedia di portal peserta:</p>\n\
<p><a href=\"{checkin_url}\" style=\"font-size:16px;font-weight:bold;\">Buka Portal Saya &rarr;</a></p>\n\
<p>Notulen PDF terlampir pada email ini.</p>\n<p>Terima kasih.</p>\n</body></html>"
    )
}

/// `safe_title` nama lampiran PDF: karakter selain `isalnum()`, spasi, `_` dan `-` jadi `_`.
pub fn safe_title(meeting_title: &str) -> String {
    meeting_title.chars().map(|c| if crate::pycompat::py_isalnum(c) || " _-".contains(c) { c } else { '_' }).collect()
}

/// `MIMEBase("application", "octet-stream")` + base64 + `Content-Disposition: attachment; filename="..."`.
pub fn octet_attachment(filename: &str, data: Vec<u8>) -> anyhow::Result<SinglePart> {
    let body = Body::new_with_encoding(data, ContentTransferEncoding::Base64).map_err(|_| anyhow::anyhow!("lampiran tidak bisa di-encode base64"))?;
    Ok(Attachment::new(filename.to_string()).body(body, ContentType::parse("application/octet-stream")?))
}

pub fn reminder_subject(task: &str) -> String {
    format!("Pengingat: Tugas Anda jatuh tempo besok - {task}")
}

/// `send_action_item_reminder_email`.
pub fn reminder_html(recipient_name: &str, task: &str, due_str: &str, meeting_title: &str, action_url: &str) -> String {
    let (recipient_name, task, meeting_title) = (esc(recipient_name), esc(task), esc(meeting_title));
    format!(
        "<html><body>\n<p>Yth. {recipient_name},</p>\n<p>Ini pengingat bahwa tugas berikut jatuh tempo <b>besok, {due_str}</b>:</p>\n\
<ul>\n  <li><b>Tugas:</b> {task}</li>\n  <li><b>Rapat:</b> {meeting_title}</li>\n</ul>\n\
<p><a href=\"{action_url}\" style=\"font-size:16px;font-weight:bold;\">Buka &rarr;</a></p>\n<p>Terima kasih.</p>\n</body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn oracle() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn html_of(c: &Value) -> &str {
        c["parts"][0]["text"].as_str().unwrap()
    }

    /// Bagian HTML dari lettre: charset & CTE sesuai aturan MIMEText.
    fn part_headers(html: &str) -> String {
        String::from_utf8(html_part(html).unwrap().formatted()).unwrap()
    }

    #[test]
    fn invitation_email_matches_python() {
        for c in oracle()["mail"]["invitations"].as_array().unwrap() {
            let at = chrono::DateTime::parse_from_rfc3339(c["scheduled_at"].as_str().unwrap()).unwrap().with_timezone(&chrono::Utc);
            let url = format!("http://app.test/check-in/{}", c["token"].as_str().unwrap());
            let html = invitation_html(c["name"].as_str().unwrap(), c["title"].as_str().unwrap(), &wib_long(at), c["location"].as_str().unwrap(), &url);
            assert_eq!(html, html_of(c));
            assert_eq!(invitation_subject(c["title"].as_str().unwrap()), c["subject"].as_str().unwrap());
            let part = &c["parts"][0];
            let h = part_headers(&html);
            assert!(h.contains(&format!("charset={}", part["charset"].as_str().unwrap())), "{h}");
            assert!(h.contains(&format!("Content-Transfer-Encoding: {}", part["cte"].as_str().unwrap())), "{h}");
            let att = &c["parts"][1];
            assert_eq!((att["type"].as_str(), att["cte"].as_str()), (Some("image/png"), Some("base64")));
            assert_eq!(att["disposition"], "attachment; filename=\"qr-checkin.png\"");
            let a = String::from_utf8(png_attachment("qr-checkin.png", vec![1, 2, 3]).unwrap().formatted()).unwrap();
            assert!(a.contains("Content-Disposition: attachment; filename=\"qr-checkin.png\""), "{a}");
            assert!(a.contains("Content-Type: image/png") && a.contains("Content-Transfer-Encoding: base64"), "{a}");
        }
    }

    #[test]
    fn reminder_email_matches_python() {
        for c in oracle()["mail"]["reminders"].as_array().unwrap() {
            let due = NaiveDate::parse_from_str(c["due_date"].as_str().unwrap(), "%Y-%m-%d").unwrap();
            let html = reminder_html(
                c["name"].as_str().unwrap(),
                c["task"].as_str().unwrap(),
                &strftime_dby(due),
                c["meeting_title"].as_str().unwrap(),
                c["action_url"].as_str().unwrap(),
            );
            assert_eq!(html, html_of(c));
            assert_eq!(reminder_subject(c["task"].as_str().unwrap()), c["subject"].as_str().unwrap());
            let h = part_headers(&html);
            assert!(h.contains(&format!("charset={}", c["parts"][0]["charset"].as_str().unwrap())), "{h}");
        }
    }

    #[test]
    fn wib_long_rolls_over_to_the_wib_day() {
        let at = chrono::DateTime::parse_from_rfc3339("2026-12-04T17:30:00Z").unwrap().with_timezone(&chrono::Utc);
        assert_eq!(wib_long(at), "05 Desember 2026 00:30 WIB");
        assert_eq!(to_wib(at).format("%d/%m/%Y %H:%M").to_string(), "05/12/2026 00:30");
        assert_eq!((BULAN[1], BULAN[12]), ("Januari", "Desember"));
    }

    #[test]
    fn strftime_matches_python() {
        for c in oracle()["mail"]["strftime"].as_array().unwrap() {
            let dt = chrono::NaiveDateTime::parse_from_str(c[0].as_str().unwrap(), "%Y-%m-%dT%H:%M:%S").unwrap();
            assert_eq!(wib_long(dt.and_utc()), c[1].as_str().unwrap());
            assert_eq!(strftime_dby(dt.date()), c[2].as_str().unwrap());
        }
    }

    #[test]
    fn sender_must_be_an_address() {
        let cfg = |user: &str| SmtpConfig { host: "mailhog".into(), port: 1025, user: user.into(), password: "x".into(), use_tls: false };
        assert!(Smtp::new(cfg("apikey"), "x").is_err());
        assert_eq!(Smtp::new(cfg(""), "x").unwrap().from().to_string(), "noreply@kioku.local");
        assert!(Smtp::new(cfg("kioku@example.com"), "x").is_ok());
    }
}

#[cfg(test)]
mod notulen_tests {
    use super::*;

    #[test]
    fn notulen_html_matches_python_fstring() {
        // Disalin dari f-string `send_notulen_email` (services/email.py).
        let v1 = "<html><body>\n<p>Yth. Budi &amp; Co,</p>\n<p>Rapat <b>Rapat &lt;Q4&gt;</b> pada 05 Desember 2026 00:30 WIB telah selesai diproses.</p>\n<p>Notulen lengkap (ringkasan, keputusan, dan action item Anda) tersedia di portal peserta:</p>\n<p><a href=\"http://app/check-in/T\" style=\"font-size:16px;font-weight:bold;\">Buka Portal Saya &rarr;</a></p>\n<p>Notulen PDF terlampir pada email ini.</p>\n<p>Terima kasih.</p>\n</body></html>";
        assert_eq!(notulen_html("Budi & Co", "Rapat <Q4>", "05 Desember 2026 00:30 WIB", "http://app/check-in/T", 1), v1);
        let v2 = notulen_html("Budi & Co", "Rapat <Q4>", "05 Desember 2026 00:30 WIB", "http://app/check-in/T", 2);
        assert_eq!(v2, v1.replacen("<html><body>\n", "<html><body>\n<p><b>Versi 2</b> — versi ini menggantikan notulen sebelumnya.</p>\n", 1));
        assert_eq!(notulen_subject("Rapat <Q4>"), "Notulen Rapat: Rapat <Q4>");
    }

    #[test]
    fn safe_title_keeps_alnum_space_dash_underscore() {
        assert_eq!(safe_title("Rapat/Q4: é_x-y"), "Rapat_Q4_ é_x-y");
        assert_eq!(safe_title("Rapat 日本"), "Rapat 日本");
    }
}
