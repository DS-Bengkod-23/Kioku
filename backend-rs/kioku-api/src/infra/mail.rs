//! Email yang dikirim gateway: reset password (kelompok `admin`) dan undangan rapat + QR
//! (kelompok `meetings`). Transport, aturan MIME, dan template ada di `kioku_common::mail`.
//! Reset: error kirim tidak ditelan (pemanggil menjawab 500 tanpa audit log). Undangan: pemanggil
//! menelan error dan mencatat `email_logs.status = failed`, sama seperti Python.

use chrono::NaiveDateTime;
use kioku_common::mail::{self, Smtp, SmtpConfig};

use super::qr::qr_png;
use crate::fastapi::ApiError;

pub struct Mailer {
    smtp: Smtp,
    app_base_url: String,
    reset_minutes: i64,
}

/// Isi HTML persis f-string Python (termasuk baris baru dan entitas `&rarr;`).
pub fn reset_email_html(name: &str, reset_url: &str, minutes: i64) -> String {
    format!(
        "<html><body>\n<p>Yth. {name},</p>\n<p>Admin telah memicu reset password untuk akun Anda. Klik tautan berikut untuk membuat password baru sendiri\n\
— tautan ini cuma berlaku {minutes} menit dan cuma bisa dipakai sekali:</p>\n<p><a href=\"{reset_url}\" style=\"font-size:16px;font-weight:bold;\">Reset Password Saya &rarr;</a></p>\n\
<p>Kalau Anda tidak meminta ini, abaikan email ini — password Anda tidak akan berubah kecuali Anda membuka\ntautan di atas.</p>\n<p>Terima kasih.</p>\n</body></html>"
    )
}

impl Mailer {
    pub fn new(smtp: SmtpConfig, app_base_url: String, reset_minutes: i64) -> anyhow::Result<Self> {
        let smtp = Smtp::new(
            smtp,
            "kelompok rute admin/meetings (email reset password & undangan) — atau keluarkan kelompok itu dari GATEWAY_RUST_ROUTES",
        )?;
        Ok(Mailer { smtp, app_base_url, reset_minutes })
    }

    pub async fn send_password_reset(&self, to_email: &str, to_name: &str, token: &str) -> Result<(), ApiError> {
        let url = format!("{}/reset-password/{token}", self.app_base_url);
        let html = reset_email_html(to_name, &url, self.reset_minutes);
        let bad = |e: anyhow::Error| ApiError::internal(e.to_string());
        let msg = self.smtp.message(to_email, "Reset Password Akun Kioku Anda", &html, vec![]).map_err(bad)?;
        self.smtp.send(msg).await.map_err(bad)
    }

    /// `send_invitation_email`: `scheduled_at` = waktu yang dipegang Python saat itu (UTC dari DB, atau
    /// nilai request apa adanya bila jadwal ikut diubah di PATCH yang sama).
    pub async fn send_invitation(
        &self,
        to_email: &str,
        to_name: &str,
        meeting_title: &str,
        scheduled_at: NaiveDateTime,
        location: &str,
        checkin_token: &str,
    ) -> anyhow::Result<()> {
        let url = format!("{}/check-in/{checkin_token}", self.app_base_url);
        let html = mail::invitation_html(to_name, meeting_title, &mail::strftime_dbyhm(scheduled_at), location, &url);
        let qr = mail::png_attachment("qr-checkin.png", qr_png(&url)?)?;
        let msg = self.smtp.message(to_email, &mail::invitation_subject(meeting_title), &html, vec![qr])?;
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
}
