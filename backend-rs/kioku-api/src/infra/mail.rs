//! Email yang dikirim gateway: verifikasi email (kelompok `auth`/`profile`), reset password
//! (kelompok `admin`) dan undangan rapat + QR (kelompok `meetings`), notulen + PDF (kelompok `notulen`). Transport, aturan MIME, dan template ada di `kioku_common::mail`.
//! Reset: error kirim tidak ditelan (pemanggil menjawab 500 tanpa audit log). Undangan: pemanggil
//! menelan error dan mencatat `email_logs.status = failed`, sama seperti Python.

use chrono::{DateTime, Utc};
use kioku_common::mail::{self, esc, Smtp, SmtpConfig};

use uuid::Uuid;

use super::qr::qr_png;
use crate::fastapi::ApiError;

#[derive(Clone)]
pub struct Mailer {
    smtp: Smtp,
    /// `_message_id_domain()`: bagian setelah `@` di SMTP_USER, atau `kioku.local`.
    msgid_domain: String,
    app_base_url: String,
    reset_minutes: i64,
    verify_minutes: i64,
}

/// `verification_validity_text` (services/email.py).
pub fn validity_text(minutes: i64) -> String {
    if minutes % 60 == 0 {
        format!("{} jam", minutes / 60)
    } else {
        format!("{minutes} menit")
    }
}

/// `send_email_verification_email`: isi HTML persis f-string Python.
pub fn verification_email_html(name: &str, url: &str, intro: &str, validity: &str) -> String {
    let name = esc(name);
    format!(
        "<html><body>\n<p>Yth. {name},</p>\n<p>{intro} Klik tautan berikut untuk memverifikasi alamat email ini — tautan berlaku {validity}:</p>\n\
<p><a href=\"{url}\" style=\"font-size:16px;font-weight:bold;\">Verifikasi Email Saya &rarr;</a></p>\n\
<p>Kalau Anda tidak merasa melakukan ini, abaikan email ini.</p>\n<p>Terima kasih.</p>\n</body></html>"
    )
}

/// Isi HTML persis f-string Python (termasuk baris baru dan entitas `&rarr;`).
pub fn reset_email_html(name: &str, reset_url: &str, minutes: i64) -> String {
    let name = esc(name);
    format!(
        "<html><body>\n<p>Yth. {name},</p>\n<p>Admin telah memicu reset password untuk akun Anda. Klik tautan berikut untuk membuat password baru sendiri\n\
— tautan ini cuma berlaku {minutes} menit dan cuma bisa dipakai sekali:</p>\n<p><a href=\"{reset_url}\" style=\"font-size:16px;font-weight:bold;\">Reset Password Saya &rarr;</a></p>\n\
<p>Kalau Anda tidak meminta ini, abaikan email ini — password Anda tidak akan berubah kecuali Anda membuka\ntautan di atas.</p>\n<p>Terima kasih.</p>\n</body></html>"
    )
}

impl Mailer {
    pub fn new(smtp: SmtpConfig, app_base_url: String, reset_minutes: i64, verify_minutes: i64) -> anyhow::Result<Self> {
        let msgid_domain = match smtp.user.split_once('@') {
            Some((_, d)) if !d.is_empty() => d.to_string(),
            _ => "kioku.local".to_string(),
        };
        let smtp = Smtp::new(
            smtp,
            "kelompok rute auth/profile/admin/meetings/notulen (email verifikasi, reset password, undangan & notulen) — atau keluarkan kelompok itu dari GATEWAY_RUST_ROUTES",
        )?;
        Ok(Mailer { smtp, msgid_domain, app_base_url, reset_minutes, verify_minutes })
    }

    /// Tautan verifikasi email; `intro` = kalimat pembuka sesuai jenis (register / ganti email).
    pub async fn send_email_verification(&self, to_email: &str, to_name: &str, token: &str, intro: &str) -> anyhow::Result<()> {
        let url = format!("{}/verify-email/{token}", self.app_base_url);
        let html = verification_email_html(to_name, &url, intro, &validity_text(self.verify_minutes));
        let msg = self.smtp.message(to_email, "Verifikasi Email Akun Kioku Anda", &html, vec![])?;
        self.smtp.send(msg).await
    }

    pub async fn send_password_reset(&self, to_email: &str, to_name: &str, token: &str) -> Result<(), ApiError> {
        let url = format!("{}/reset-password/{token}", self.app_base_url);
        let html = reset_email_html(to_name, &url, self.reset_minutes);
        let bad = |e: anyhow::Error| ApiError::internal(e.to_string());
        let msg = self.smtp.message(to_email, "Reset Password Akun Kioku Anda", &html, vec![]).map_err(bad)?;
        self.smtp.send(msg).await.map_err(bad)
    }

    /// `send_invitation_email`: `scheduled_at` = instan UTC jadwal rapat, dicetak dalam WIB
    /// (`services/datefmt.py::fmt_long_wib`).
    pub async fn send_invitation(
        &self,
        to_email: &str,
        to_name: &str,
        meeting_title: &str,
        scheduled_at: DateTime<Utc>,
        location: &str,
        checkin_token: &str,
    ) -> anyhow::Result<()> {
        let url = format!("{}/check-in/{checkin_token}", self.app_base_url);
        let html = mail::invitation_html(to_name, meeting_title, &mail::wib_long(scheduled_at), location, &url);
        let qr = mail::png_attachment("qr-checkin.png", qr_png(&url)?)?;
        let msg = self.smtp.message(to_email, &mail::invitation_subject(meeting_title), &html, vec![qr])?;
        self.smtp.send(msg).await
    }

    /// `notulen_root_message_id`: Message-ID email notulen versi 1 untuk satu peserta.
    pub fn notulen_root_id(&self, meeting_id: Uuid, participant_id: Uuid) -> String {
        format!("<notulen-{meeting_id}-{participant_id}@{}>", self.msgid_domain)
    }

    /// `send_notulen_email` tanpa bagian `email_logs` (pemanggil yang mencatat).
    #[allow(clippy::too_many_arguments)]
    pub async fn send_notulen(
        &self,
        to_email: &str,
        to_name: &str,
        meeting_title: &str,
        scheduled_at: DateTime<Utc>,
        checkin_token: &str,
        pdf: Vec<u8>,
        meeting_id: Uuid,
        participant_id: Uuid,
        version: i32,
    ) -> anyhow::Result<()> {
        let url = format!("{}/check-in/{checkin_token}", self.app_base_url);
        let html = mail::notulen_html(to_name, meeting_title, &mail::wib_long(scheduled_at), &url, version);
        let att = mail::octet_attachment(&format!("notulen-{}.pdf", mail::safe_title(meeting_title)), pdf)?;
        let root = self.notulen_root_id(meeting_id, participant_id);
        let (id, reply) = if version <= 1 {
            (root, None)
        } else {
            (format!("<{}@{}>", Uuid::new_v4().simple(), self.msgid_domain), Some(root))
        };
        let msg = self.smtp.message_threaded(to_email, &mail::notulen_subject(meeting_title), &html, vec![att], id, reply)?;
        self.smtp.send(msg).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_matches_python_template() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity/oracle/oracle.json");
        let o: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let c = &o["reset_email"];
        let url = format!("{}/reset-password/{}", c["app_base_url"].as_str().unwrap(), c["token"].as_str().unwrap());
        let got = reset_email_html(c["name"].as_str().unwrap(), &url, c["minutes"].as_i64().unwrap());
        assert_eq!(got, c["html"].as_str().unwrap());
        assert_eq!(c["subject"], "Reset Password Akun Kioku Anda");
        assert_eq!((c["content_type"].as_str(), c["part_type"].as_str()), (Some("multipart/mixed"), Some("text/html")));
        assert_eq!((c["part_charset"].as_str(), c["part_cte"].as_str()), (Some("utf-8"), Some("base64")));
    }

    #[test]
    fn verification_html_matches_python_template() {
        // Salinan literal f-string `send_email_verification_email` (services/email.py); nama di-escape
        // seperti `html.escape` Python.
        let want = "<html><body>\n<p>Yth. Budi &lt;/p&gt;&#x27;&amp;&quot;,</p>\n<p>Terima kasih telah mendaftar di Kioku. Klik tautan berikut untuk memverifikasi alamat email ini — tautan berlaku 24 jam:</p>\n<p><a href=\"http://app/verify-email/T\" style=\"font-size:16px;font-weight:bold;\">Verifikasi Email Saya &rarr;</a></p>\n<p>Kalau Anda tidak merasa melakukan ini, abaikan email ini.</p>\n<p>Terima kasih.</p>\n</body></html>";
        let got = verification_email_html("Budi </p>'&\"", "http://app/verify-email/T", "Terima kasih telah mendaftar di Kioku.", &validity_text(1440));
        assert_eq!(got, want);
        assert_eq!(validity_text(90), "90 menit");
    }
}
