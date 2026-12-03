//! Email reset password, sama dengan `send_password_reset_email` + `_smtp_connection` di
//! `backend/app/services/email.py`: `multipart/mixed` berisi satu bagian HTML UTF-8 (base64),
//! SMTP polos atau SMTP_SSL (`SMTP_USE_TLS`), login hanya kalau user & password terisi, tanpa
//! STARTTLS. Error kirim tidak ditelan (pemanggil menjawab 500 dan tidak menulis audit log).

use lettre::message::header::{ContentTransferEncoding, ContentType};
use lettre::message::{Body, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::config::SmtpConfig;
use crate::fastapi::ApiError;

pub struct Mailer {
    smtp: SmtpConfig,
    /// `SMTP_USER or "noreply@kioku.local"`, sudah divalidasi saat start.
    from: Mailbox,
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
    /// Python mengirim `From: <SMTP_USER>` apa adanya; lettre butuh alamat email yang sah. Kalau
    /// SMTP_USER bukan alamat (mis. "apikey"), gateway menolak start dengan pesan jelas daripada
    /// menjawab 500 di setiap reset password.
    pub fn new(smtp: SmtpConfig, app_base_url: String, reset_minutes: i64) -> anyhow::Result<Self> {
        let raw = if smtp.user.is_empty() { "noreply@kioku.local" } else { smtp.user.as_str() };
        let from = raw.parse::<Mailbox>().map_err(|e| {
            anyhow::anyhow!(
                "SMTP_USER={raw:?} bukan alamat email yang sah ({e}); kelompok rute admin butuh alamat pengirim yang valid untuk email reset password (atau keluarkan `admin` dari GATEWAY_RUST_ROUTES)"
            )
        })?;
        Ok(Mailer { smtp, from, app_base_url, reset_minutes })
    }

    fn transport(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>, ApiError> {
        let s = &self.smtp;
        let mut b = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&s.host).port(s.port);
        if s.use_tls {
            let params = TlsParameters::new(s.host.clone()).map_err(|e| ApiError::internal(e.to_string()))?;
            b = b.tls(Tls::Wrapper(params));
        }
        if !s.user.is_empty() && !s.password.is_empty() {
            b = b.credentials(Credentials::new(s.user.clone(), s.password.clone()));
        }
        Ok(b.build())
    }

    pub async fn send_password_reset(&self, to_email: &str, to_name: &str, token: &str) -> Result<(), ApiError> {
        let url = format!("{}/reset-password/{token}", self.app_base_url);
        let bad = |e: &dyn std::fmt::Display| ApiError::internal(e.to_string());
        // Byte mentah, bukan String: lettre mengubah akhir baris teks jadi CRLF sebelum base64,
        // sedangkan MIMEText Python meng-encode teks apa adanya (LF).
        let body = Body::new_with_encoding(reset_email_html(to_name, &url, self.reset_minutes).into_bytes(), ContentTransferEncoding::Base64)
            .map_err(|_| ApiError::internal("body email tidak bisa di-encode base64"))?;
        let html = SinglePart::builder().header(ContentType::TEXT_HTML).body(body);
        let msg = Message::builder()
            .from(self.from.clone())
            .to(to_email.parse().map_err(|e| bad(&e))?)
            .subject("Reset Password Akun Kioku Anda")
            .multipart(MultiPart::mixed().singlepart(html))
            .map_err(|e| bad(&e))?;
        self.transport()?.send(msg).await.map_err(|e| bad(&e))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smtp(user: &str) -> SmtpConfig {
        SmtpConfig { host: "mailhog".into(), port: 1025, user: user.into(), password: "x".into(), use_tls: false }
    }

    /// SMTP_USER yang bukan alamat email (mis. "apikey") tidak bisa jadi pengirim di lettre:
    /// gateway menolak start, bukan menjawab 500 di setiap reset password.
    #[test]
    fn sender_address_checked_at_startup() {
        let err = Mailer::new(smtp("apikey"), "http://app.test".into(), 30).err().expect("harus ditolak");
        assert!(err.to_string().contains("SMTP_USER"), "{err}");
        assert!(Mailer::new(smtp(""), "http://app.test".into(), 30).is_ok(), "kosong → noreply@kioku.local");
        assert!(Mailer::new(smtp("kioku@example.com"), "http://app.test".into(), 30).is_ok());
    }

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
