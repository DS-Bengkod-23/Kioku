//! Sync Google Calendar (push saja, Kioku → Google) untuk meeting yang ditulis kelompok `meetings`.
//! Meniru `tasks/calendar_sync.py` + `services/calendar.get_valid_access_token`:
//! - per peserta ber-akun yang kredensialnya `connected`; satu peserta gagal tidak menghentikan
//!   yang lain dan tidak pernah menggagalkan request (dijalankan di latar setelah commit);
//! - token masih berlaku > 60 dtk → dipakai; selain itu refresh (`invalid_grant` 400 atau tanpa
//!   refresh token → `connected=false`), access token baru disimpan terenkripsi Fernet;
//! - event sudah ada → PATCH (404 → baris dihapus lalu dibuat ulang), belum → POST;
//! - hapus: DELETE, 200/204/404/410 dianggap beres.
//! Tanpa retry, sama dengan task Celery Python (setting retry-nya tidak pernah terpakai).

use chrono::{DateTime, Duration, Utc};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::config::CalendarConfig;
use crate::fastapi::validate::PyDateTime;

pub struct CalendarSync {
    cfg: CalendarConfig,
    http: reqwest::Client,
    db: PgPool,
    /// Satu kunci per meeting: sync/hapus untuk meeting yang sama berjalan bergiliran. Tanpa ini dua
    /// PATCH beruntun sama-sama tidak melihat event lalu sama-sama POST → event dobel di Google.
    locks: std::sync::Mutex<std::collections::HashMap<Uuid, std::sync::Arc<tokio::sync::Mutex<()>>>>,
}

struct Cred {
    id: Uuid,
    access_token: Option<String>,
    refresh_token: Option<String>,
    token_expiry: Option<DateTime<Utc>>,
}

impl CalendarSync {
    pub fn new(cfg: CalendarConfig, db: PgPool) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(cfg.timeout_seconds)).build()?;
        Ok(CalendarSync { cfg, http, db, locks: Default::default() })
    }

    /// Jalankan `f` sambil memegang kunci meeting itu; entri peta dibuang bila tidak ada yang menunggu.
    async fn serialized<F: std::future::Future<Output = ()>>(&self, meeting_id: Uuid, f: F) {
        let lock = self.locks.lock().unwrap_or_else(|e| e.into_inner()).entry(meeting_id).or_default().clone();
        {
            let _guard = lock.lock().await;
            f.await;
        }
        let mut map = self.locks.lock().unwrap_or_else(|e| e.into_inner());
        if std::sync::Arc::strong_count(&lock) == 2 {
            map.remove(&meeting_id);
        }
    }

    fn fernet(&self) -> anyhow::Result<fernet::Fernet> {
        if self.cfg.encryption_key.is_empty() {
            anyhow::bail!("GOOGLE_TOKEN_ENCRYPTION_KEY belum di-set di .env");
        }
        fernet::Fernet::new(&self.cfg.encryption_key).ok_or_else(|| anyhow::anyhow!("GOOGLE_TOKEN_ENCRYPTION_KEY bukan kunci Fernet"))
    }

    fn decrypt(&self, cipher: &str) -> anyhow::Result<String> {
        let plain = self.fernet()?.decrypt(cipher).map_err(|_| anyhow::anyhow!("token Fernet tidak valid"))?;
        Ok(String::from_utf8(plain)?)
    }

    fn events_url(&self) -> String {
        format!("{}/calendars/primary/events", self.cfg.api_base_url)
    }

    async fn connected_cred(&self, user_id: Uuid) -> anyhow::Result<Option<Cred>> {
        let row = sqlx::query(
            "SELECT id, access_token, refresh_token, token_expiry FROM google_calendar_credentials \
             WHERE user_id = $1 AND connected IS TRUE LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(&self.db)
        .await?;
        Ok(match row {
            Some(r) => Some(Cred {
                id: r.try_get("id")?,
                access_token: r.try_get("access_token")?,
                refresh_token: r.try_get("refresh_token")?,
                token_expiry: r.try_get("token_expiry")?,
            }),
            None => None,
        })
    }

    async fn disconnect(&self, cred: &Cred) -> anyhow::Result<()> {
        sqlx::query("UPDATE google_calendar_credentials SET connected = false, updated_at = $2 WHERE id = $1")
            .bind(cred.id)
            .bind(Utc::now())
            .execute(&self.db)
            .await?;
        Ok(())
    }

    /// `get_valid_access_token`: `None` = kredensial diputus (lewati, jangan dicoba ulang).
    async fn access_token(&self, cred: &Cred) -> anyhow::Result<Option<String>> {
        if cred.token_expiry.is_some_and(|e| e > Utc::now() + Duration::seconds(60)) {
            let cipher = cred.access_token.as_deref().ok_or_else(|| anyhow::anyhow!("access_token kosong"))?;
            return Ok(Some(self.decrypt(cipher)?));
        }
        let Some(refresh_cipher) = cred.refresh_token.as_deref().filter(|t| !t.is_empty()) else {
            self.disconnect(cred).await?;
            return Ok(None);
        };
        let refresh = self.decrypt(refresh_cipher)?;
        let resp = self
            .http
            .post(&self.cfg.token_url)
            .form(&[
                ("refresh_token", refresh.as_str()),
                ("client_id", self.cfg.client_id.as_str()),
                ("client_secret", self.cfg.client_secret.as_str()),
                ("grant_type", "refresh_token"),
            ])
            .send()
            .await?;
        let status = resp.status();
        let body = resp.bytes().await?;
        if status == reqwest::StatusCode::BAD_REQUEST {
            let v: serde_json::Value = serde_json::from_slice(&body)?;
            if v.get("error").and_then(|e| e.as_str()) == Some("invalid_grant") {
                tracing::warn!("Google Calendar refresh token invalid_grant, kredensial {} diputus", cred.id);
                self.disconnect(cred).await?;
                return Ok(None);
            }
        }
        if !status.is_success() {
            anyhow::bail!("refresh token Google gagal: HTTP {status}");
        }
        let v: serde_json::Value = serde_json::from_slice(&body)?;
        let token = v.get("access_token").and_then(|t| t.as_str()).ok_or_else(|| anyhow::anyhow!("respons token tanpa access_token"))?;
        let expires_in = v.get("expires_in").and_then(|e| e.as_i64()).unwrap_or(3600);
        let now = Utc::now();
        let expiry = token_expiry(now, expires_in)?;
        sqlx::query("UPDATE google_calendar_credentials SET access_token = $2, token_expiry = $3, updated_at = $4 WHERE id = $1")
            .bind(cred.id)
            .bind(self.fernet()?.encrypt(token.as_bytes()))
            .bind(expiry)
            .bind(now)
            .execute(&self.db)
            .await?;
        Ok(Some(token.to_string()))
    }

    async fn send_json(&self, method: reqwest::Method, url: String, token: &str, body: &serde_json::Value) -> anyhow::Result<reqwest::Response> {
        Ok(self
            .http
            .request(method, url)
            .bearer_auth(token)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(body)?)
            .send()
            .await?)
    }

    /// `sync_meeting_calendar_task(meeting_id)`.
    pub async fn sync_meeting(&self, meeting_id: Uuid) {
        self.serialized(meeting_id, async {
            if let Err(e) = self.sync_meeting_inner(meeting_id).await {
                tracing::error!("sync Calendar meeting {meeting_id} gagal: {e:#}");
            }
        })
        .await
    }

    async fn sync_meeting_inner(&self, meeting_id: Uuid) -> anyhow::Result<()> {
        let Some(m) = sqlx::query("SELECT title, scheduled_at, duration_minutes, location FROM meetings WHERE id = $1")
            .bind(meeting_id)
            .fetch_optional(&self.db)
            .await?
        else {
            return Ok(());
        };
        let start: DateTime<Utc> = m.try_get("scheduled_at")?;
        let end = start + Duration::minutes(m.try_get::<i32, _>("duration_minutes")? as i64);
        let iso = |d: DateTime<Utc>| PyDateTime { local: d.naive_utc(), offset: Some(0) }.isoformat();
        let body = serde_json::json!({
            "summary": m.try_get::<String, _>("title")?,
            // Hanya logistik (waktu/lokasi); agenda & deskripsi sengaja tidak dikirim (privasi).
            "location": m.try_get::<Option<String>, _>("location")?.unwrap_or_default(),
            "start": {"dateTime": iso(start)},
            "end": {"dateTime": iso(end)},
        });
        let participants = sqlx::query("SELECT id, user_id FROM meeting_participants WHERE meeting_id = $1 AND user_id IS NOT NULL ORDER BY ctid")
            .bind(meeting_id)
            .fetch_all(&self.db)
            .await?;
        for p in participants {
            let (pid, uid): (Uuid, Uuid) = (p.try_get("id")?, p.try_get("user_id")?);
            let Some(cred) = self.connected_cred(uid).await? else { continue };
            if let Err(e) = self.sync_one(pid, &cred, &body).await {
                tracing::error!("Gagal sync event Calendar meeting {meeting_id} untuk user {uid}: {e:#}");
            }
        }
        Ok(())
    }

    async fn sync_one(&self, participant_id: Uuid, cred: &Cred, body: &serde_json::Value) -> anyhow::Result<()> {
        let Some(token) = self.access_token(cred).await? else { return Ok(()) };
        let existing = sqlx::query("SELECT id, google_event_id FROM calendar_sync_events WHERE meeting_participant_id = $1")
            .bind(participant_id)
            .fetch_optional(&self.db)
            .await?;
        if let Some(ev) = existing {
            let event_id: String = ev.try_get("google_event_id")?;
            let resp = self.send_json(reqwest::Method::PATCH, format!("{}/{event_id}", self.events_url()), &token, body).await?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                // Event dihapus manual dari Google Calendar → buat ulang.
                sqlx::query("DELETE FROM calendar_sync_events WHERE id = $1").bind(ev.try_get::<Uuid, _>("id")?).execute(&self.db).await?;
            } else {
                resp.error_for_status()?;
                return Ok(());
            }
        }
        let resp = self.send_json(reqwest::Method::POST, self.events_url(), &token, body).await?.error_for_status()?;
        let v: serde_json::Value = serde_json::from_slice(&resp.bytes().await?)?;
        let event_id = v.get("id").and_then(|i| i.as_str()).ok_or_else(|| anyhow::anyhow!("respons event tanpa id"))?;
        let saved = sqlx::query("INSERT INTO calendar_sync_events (id, meeting_participant_id, google_event_id, created_at) VALUES ($1, $2, $3, $4)")
            .bind(Uuid::new_v4())
            .bind(participant_id)
            .bind(event_id)
            .bind(Utc::now())
            .execute(&self.db)
            .await;
        if let Err(e) = saved {
            // Event sudah dibuat di Google tapi tidak bisa dicatat (mis. peserta/meeting baru saja dihapus):
            // hapus lagi supaya tidak tertinggal tanpa jejak di kalender peserta.
            let _ = self.http.delete(format!("{}/{event_id}", self.events_url())).bearer_auth(&token).send().await;
            return Err(e.into());
        }
        Ok(())
    }

    /// `delete_meeting_calendar_events_task(events)`, bergiliran dengan sync meeting yang sama.
    pub async fn delete_events(&self, meeting_id: Uuid, events: Vec<(Uuid, String)>) {
        self.serialized(meeting_id, self.delete_events_inner(events)).await
    }

    async fn delete_events_inner(&self, events: Vec<(Uuid, String)>) {
        for (uid, event_id) in events {
            let result = async {
                let Some(cred) = self.connected_cred(uid).await? else { return Ok(()) };
                let Some(token) = self.access_token(&cred).await? else { return Ok(()) };
                let resp = self.http.delete(format!("{}/{event_id}", self.events_url())).bearer_auth(token).send().await?;
                if ![200, 204, 404, 410].contains(&resp.status().as_u16()) {
                    resp.error_for_status()?;
                }
                anyhow::Ok(())
            }
            .await;
            if let Err(e) = result {
                tracing::error!("Gagal hapus event Calendar {event_id}: {e:#}");
            }
        }
    }
}

fn token_expiry(now: DateTime<Utc>, expires_in: i64) -> anyhow::Result<DateTime<Utc>> {
    Duration::try_seconds(expires_in)
        .and_then(|d| now.checked_add_signed(d))
        .filter(|t| (1..=9999).contains(&chrono::Datelike::year(t)))
        .ok_or_else(|| anyhow::anyhow!("expires_in di luar jangkauan datetime"))
}

#[cfg(test)]
mod tests {
    use super::token_expiry;
    use chrono::Utc;

    #[test]
    fn token_expiry_rejects_extreme_values_without_panic() {
        let now = Utc::now();
        assert!(token_expiry(now, 3600).is_ok());
        assert!(token_expiry(now, i64::MAX).is_err());
        assert!(token_expiry(now, -100_000_000_000).is_err());
    }

    #[test]
    fn decrypts_python_fernet_tokens() {
        use base64::Engine;
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../testdata/oracle/oracle.json");
        let o: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let c = &o["fernet"];
        let key = base64::engine::general_purpose::URL_SAFE.encode(c["key_plain"].as_str().unwrap().as_bytes());
        let f = fernet::Fernet::new(&key).unwrap();
        assert_eq!(f.decrypt(c["token"].as_str().unwrap()).unwrap(), c["plain"].as_str().unwrap().as_bytes());
        let ours = f.encrypt(b"x");
        assert_eq!(f.decrypt(&ours).unwrap(), b"x");
    }
}
