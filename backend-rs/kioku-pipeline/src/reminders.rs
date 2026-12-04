//! Pengingat action item harian (rewrite Tahap 4), pengganti `send_action_item_reminders_task`
//! (Celery beat). Aktif hanya bila `REMINDER_ENGINE=rust`; task Python menjadi no-op saat itu.
//!
//! Tiap hari jam `ACTION_ITEM_REMINDER_HOUR_UTC`:00 UTC: action item `open` dengan
//! `due_date = besok (UTC)`, belum diingatkan (`reminder_sent_at IS NULL`), punya assignee, dan
//! notulennya `published`. Satu email per item; sukses → `reminder_sent_at` diisi (tidak dikirim
//! lagi), gagal → tetap NULL (dicoba lagi hari berikutnya). Item diklaim dengan
//! `FOR UPDATE SKIP LOCKED`, jadi dua proses yang kebetulan jalan bersamaan tidak mengirim dobel.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use kioku_common::env::Env;
use kioku_common::mail::{reminder_html, reminder_subject, strftime_dby, Smtp, SmtpConfig};
use sqlx::{PgPool, Row};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::config::DEFAULTS;

const ENV: Env = Env { defaults: DEFAULTS };

#[derive(Clone, Debug)]
pub struct ReminderConfig {
    pub database_url: String,
    pub hour_utc: u32,
    pub smtp: SmtpConfig,
    pub app_base_url: String,
    pub db_max_connections: u32,
}

/// `None` bila `REMINDER_ENGINE=python` (Celery beat yang mengirim).
pub fn config_from_env() -> Result<Option<ReminderConfig>> {
    let engine = ENV.required("REMINDER_ENGINE")?;
    match engine.as_str() {
        "python" => return Ok(None),
        "rust" => {}
        other => return Err(anyhow!("REMINDER_ENGINE={other:?} harus 'python' atau 'rust'")),
    }
    let hour_utc: u32 = ENV.parse("ACTION_ITEM_REMINDER_HOUR_UTC")?;
    if hour_utc > 23 {
        return Err(anyhow!("ACTION_ITEM_REMINDER_HOUR_UTC={hour_utc} harus 0-23"));
    }
    Ok(Some(ReminderConfig {
        database_url: ENV.required("DATABASE_URL")?,
        hour_utc,
        smtp: SmtpConfig {
            host: ENV.required("SMTP_HOST")?,
            port: ENV.parse("SMTP_PORT")?,
            user: ENV.required("SMTP_USER")?,
            password: ENV.required("SMTP_PASSWORD")?,
            use_tls: ENV.parse_bool("SMTP_USE_TLS")?,
        },
        app_base_url: ENV.required("APP_BASE_URL")?,
        db_max_connections: ENV.parse("REMINDER_DB_MAX_CONNECTIONS")?,
    }))
}

/// Jadwal berikutnya (`crontab(hour=H, minute=0)` UTC) yang lebih besar dari `now`.
pub fn next_run_after(now: DateTime<Utc>, hour_utc: u32) -> DateTime<Utc> {
    let today = now.date_naive().and_hms_opt(hour_utc, 0, 0).expect("jam 0-23").and_utc();
    if today > now {
        today
    } else {
        today + Duration::days(1)
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct RunStats {
    pub sent: usize,
    pub failed: usize,
}

/// Satu putaran pengingat untuk tanggal `now + 1 hari` (UTC).
pub async fn run_once(pool: &PgPool, smtp: &Smtp, app_base_url: &str, now: DateTime<Utc>) -> Result<RunStats> {
    let tomorrow: NaiveDate = (now + Duration::days(1)).date_naive();
    let ids: Vec<Uuid> = sqlx::query(
        "SELECT ai.id FROM action_items ai JOIN meetings m ON m.id = ai.meeting_id \
         WHERE m.notulen_status = 'published' AND ai.due_date = $1 AND ai.status = 'open' \
           AND ai.reminder_sent_at IS NULL AND ai.assignee_participant_id IS NOT NULL ORDER BY ai.ctid",
    )
    .bind(tomorrow)
    .fetch_all(pool)
    .await?
    .iter()
    .map(|r| r.try_get("id"))
    .collect::<Result<_, _>>()?;
    let mut stats = RunStats::default();
    for id in ids {
        match remind_one(pool, smtp, app_base_url, id, tomorrow).await {
            Ok(true) => stats.sent += 1,
            Ok(false) => {}
            Err(e) => {
                // Satu email gagal tidak boleh menghentikan yang lain; item dicoba lagi besok.
                stats.failed += 1;
                tracing::error!("Gagal mengirim reminder action item {id}: {e:#}");
            }
        }
    }
    Ok(stats)
}

/// `Ok(false)` = item sudah diambil proses lain / tidak memenuhi syarat lagi.
async fn remind_one(pool: &PgPool, smtp: &Smtp, base: &str, id: Uuid, tomorrow: NaiveDate) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let Some(r) = sqlx::query(
        "SELECT ai.task, ai.due_date, m.title, p.email AS p_email, u.email AS u_email, u.name AS u_name, \
           (SELECT i.token FROM invitations i WHERE i.participant_id = p.id LIMIT 1) AS token \
         FROM action_items ai JOIN meetings m ON m.id = ai.meeting_id \
         JOIN meeting_participants p ON p.id = ai.assignee_participant_id LEFT JOIN users u ON u.id = p.user_id \
         WHERE ai.id = $1 AND ai.reminder_sent_at IS NULL AND ai.status = 'open' AND ai.due_date = $2 \
           AND m.notulen_status = 'published' \
         FOR UPDATE OF ai SKIP LOCKED",
    )
    .bind(id)
    .bind(tomorrow)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let p_email: String = r.try_get("p_email")?;
    let to = r.try_get::<Option<String>, _>("u_email")?.unwrap_or_else(|| p_email.clone());
    let name = r.try_get::<Option<String>, _>("u_name")?.unwrap_or(p_email);
    let url = match r.try_get::<Option<String>, _>("token")?.filter(|t| !t.is_empty()) {
        Some(token) => format!("{base}/check-in/{token}"),
        None => format!("{base}/action-items"),
    };
    let task: String = r.try_get("task")?;
    let due: NaiveDate = r.try_get("due_date")?;
    let html = reminder_html(&name, &task, &strftime_dby(due), &r.try_get::<String, _>("title")?, &url);
    smtp.send(smtp.message(&to, &reminder_subject(&task), &html, vec![])?).await?;
    sqlx::query("UPDATE action_items SET reminder_sent_at = $2 WHERE id = $1").bind(id).bind(Utc::now()).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(true)
}

/// Loop harian sampai `stop`.
pub async fn run_loop(cfg: ReminderConfig, stop: CancellationToken) -> Result<()> {
    let smtp = Smtp::new(cfg.smtp.clone(), "REMINDER_ENGINE=rust (email pengingat action item)")?;
    let pool = sqlx::postgres::PgPoolOptions::new().max_connections(cfg.db_max_connections).connect_lazy(&cfg.database_url)?;
    tracing::info!(jam_utc = cfg.hour_utc, "pengingat action item aktif di worker Rust");
    loop {
        let next = next_run_after(Utc::now(), cfg.hour_utc);
        let wait = (next - Utc::now()).to_std().unwrap_or_default();
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = stop.cancelled() => return Ok(()),
        }
        match run_once(&pool, &smtp, &cfg.app_base_url, Utc::now()).await {
            Ok(s) => tracing::info!(terkirim = s.sent, gagal = s.failed, "putaran pengingat selesai"),
            Err(e) => tracing::error!("putaran pengingat gagal: {e:#}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn next_run_is_the_coming_hour_in_utc() {
        let at = |h, m| Utc.with_ymd_and_hms(2026, 12, 4, h, m, 0).unwrap();
        assert_eq!(next_run_after(at(7, 59), 8), at(8, 0));
        assert_eq!(next_run_after(at(8, 0), 8), at(8, 0) + Duration::days(1));
        assert_eq!(next_run_after(at(23, 0), 8), at(8, 0) + Duration::days(1));
    }

    /// Database `*_parity` + Mailhog (jalankan di jaringan compose, lihat CLAUDE.md "Tests").
    async fn test_pool() -> PgPool {
        let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL belum diset");
        assert!(url.rsplit('/').next().unwrap_or_default().ends_with("_parity"), "hanya boleh database *_parity");
        PgPool::connect(&url).await.unwrap()
    }

    fn smtp(port: u16) -> Smtp {
        let cfg = SmtpConfig { host: "mailhog".into(), port, user: String::new(), password: String::new(), use_tls: false };
        Smtp::new(cfg, "test").unwrap()
    }

    async fn exec(pool: &PgPool, sql: &str, binds: &[Uuid]) {
        let mut q = sqlx::query(sql);
        for b in binds {
            q = q.bind(*b);
        }
        q.execute(pool).await.unwrap();
    }

    /// Skenario sama dengan `backend/tests/test_reminders.py`; alamat unik per run.
    async fn scenario(pool: &PgPool, tag: &str) -> (Uuid, String, String) {
        // `run_once` bekerja global: item sisa test lain (mis. yang sengaja gagal kirim) dinetralkan dulu.
        sqlx::query("UPDATE action_items SET reminder_sent_at = now() WHERE reminder_sent_at IS NULL").execute(pool).await.unwrap();
        let (org, member, meeting) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (p_org, p_member, p_guest) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let member_mail = format!("member-{tag}@reminder.test");
        let guest_mail = format!("tamu-{tag}@reminder.test");
        for (id, mail, name) in [(org, format!("org-{tag}@reminder.test"), "Org"), (member, member_mail.clone(), "Budi Member")] {
            sqlx::query("INSERT INTO users (id, email, name, auth_provider, role, created_at) VALUES ($1, $2, $3, 'local', 'user', now())")
                .bind(id).bind(mail).bind(name).execute(pool).await.unwrap();
        }
        exec(pool, "INSERT INTO meetings (id, organizer_id, title, scheduled_at, status, created_at, duration_minutes, attendance_locked, notulen_status) \
             VALUES ($1, $2, 'Rapat Pengingat', now(), 'completed', now(), 60, true, 'published')", &[meeting, org]).await;
        exec(pool, "INSERT INTO meeting_participants (id, meeting_id, user_id, email, role) VALUES ($1, $2, $3, 'o@x.test', 'organizer')", &[p_org, meeting, org]).await;
        sqlx::query("INSERT INTO meeting_participants (id, meeting_id, user_id, email, role) VALUES ($1, $2, $3, $4, 'peserta')")
            .bind(p_member).bind(meeting).bind(member).bind(&member_mail).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO meeting_participants (id, meeting_id, user_id, email, role) VALUES ($1, $2, NULL, $3, 'peserta')")
            .bind(p_guest).bind(meeting).bind(&guest_mail).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO invitations (id, participant_id, token, expires_at) VALUES ($1, $2, $3, now())")
            .bind(Uuid::new_v4()).bind(p_member).bind(format!("tok-{tag}")).execute(pool).await.unwrap();
        let item = |task: &str, assignee: Option<Uuid>, days: i64, status: &str, sent: bool| {
            sqlx::query(
                "INSERT INTO action_items (id, meeting_id, task, assignee_participant_id, due_date, status, source, reminder_sent_at) \
                 VALUES ($1, $2, $3, $4, (now() AT TIME ZONE 'UTC')::date + $5::int, $6::actionitemstatus, 'manual', \
                 CASE WHEN $7 THEN now() ELSE NULL END)",
            )
            .bind(Uuid::new_v4()).bind(meeting).bind(format!("{task}-{tag}")).bind(assignee).bind(days as i32).bind(status.to_string()).bind(sent)
        };
        for q in [
            item("kirim-member", Some(p_member), 1, "open", false),
            item("kirim-tamu", Some(p_guest), 1, "open", false),
            item("lusa", Some(p_member), 2, "open", false),
            item("sudah-selesai", Some(p_member), 1, "done", false),
            item("sudah-diingatkan", Some(p_member), 1, "open", true),
            item("tanpa-assignee", None, 1, "open", false),
        ] {
            q.execute(pool).await.unwrap();
        }
        (meeting, member_mail, guest_mail)
    }

    async fn reminded(pool: &PgPool, meeting: Uuid) -> Vec<String> {
        let rows = sqlx::query("SELECT task FROM action_items WHERE meeting_id = $1 AND reminder_sent_at IS NOT NULL ORDER BY task")
            .bind(meeting).fetch_all(pool).await.unwrap();
        rows.iter().map(|r| r.get::<String, _>("task")).collect()
    }

    async fn mailbox(to: &str) -> Vec<serde_json::Value> {
        let url = format!("http://mailhog:8025/api/v2/search?kind=to&query={to}");
        let v: serde_json::Value = reqwest::get(url).await.unwrap().json().await.unwrap();
        v["items"].as_array().cloned().unwrap_or_default()
    }

    #[tokio::test]
    #[ignore = "butuh Postgres (TEST_DATABASE_URL) dan Mailhog"]
    async fn sends_once_and_marks_reminder_sent_at() {
        let pool = test_pool().await;
        let tag = Uuid::new_v4().simple().to_string()[..8].to_string();
        let (meeting, member_mail, guest_mail) = scenario(&pool, &tag).await;
        let base = "http://app.test";

        let first = run_once(&pool, &smtp(1025), base, Utc::now()).await.unwrap();
        assert_eq!(first, RunStats { sent: 2, failed: 0 });
        assert_eq!(reminded(&pool, meeting).await, [format!("kirim-member-{tag}"), format!("kirim-tamu-{tag}"), format!("sudah-diingatkan-{tag}")]);
        let second = run_once(&pool, &smtp(1025), base, Utc::now()).await.unwrap();
        assert_eq!(second, RunStats::default(), "jalan kedua tidak boleh mengirim lagi");

        let member = mailbox(&member_mail).await;
        assert_eq!(member.len(), 1);
        let raw = member[0]["Raw"]["Data"].as_str().unwrap();
        assert!(raw.contains(&format!("http://app.test/check-in/tok-{tag}")), "{raw}");
        assert!(raw.contains("Yth. Budi Member,"), "{raw}");
        let guest = mailbox(&guest_mail).await;
        assert_eq!(guest.len(), 1);
        let raw = guest[0]["Raw"]["Data"].as_str().unwrap();
        assert!(raw.contains("http://app.test/action-items") && raw.contains(&format!("Yth. {guest_mail},")), "{raw}");
    }

    #[tokio::test]
    #[ignore = "butuh Postgres (TEST_DATABASE_URL) dan Mailhog"]
    async fn failed_send_keeps_item_for_next_day() {
        let pool = test_pool().await;
        let tag = Uuid::new_v4().simple().to_string()[..8].to_string();
        let (meeting, _, _) = scenario(&pool, &tag).await;
        let stats = run_once(&pool, &smtp(1), "http://app.test", Utc::now()).await.unwrap();
        assert_eq!(stats, RunStats { sent: 0, failed: 2 });
        assert_eq!(reminded(&pool, meeting).await, [format!("sudah-diingatkan-{tag}")]);
    }
}
