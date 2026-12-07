//! Suite test regresi end-to-end backend Kioku di Rust (tanpa FastAPI/Celery/Python).
//!
//! Berjalan terhadap database `meetmate_test` (dibuat & dimigrasi otomatis), MinIO (`kioku-test`),
//! Mailhog, dan server tiruan in-process `MockGoogle`. Menolak jalan bila `TEST_DATABASE_URL`
//! tidak berakhiran `_test` supaya database dev tidak pernah tersentuh.

mod mock_google;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use kioku_api::config::{
    ApiConfig, CalendarConfig, CalendarOAuthConfig, PublicConfig, RecordingConfig, S3Config, SmtpConfig,
};
use kioku_api::infra::{
    db,
    seed::{seed_accounts, SeedAccount, SeedRole},
};
use kioku_api::state::ApiState;
use kioku_recording::store::StoreLimits;
use mock_google::MockGoogle;
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tokio::net::TcpListener;
use tokio_util::task::TaskTracker;
use uuid::Uuid;

/// Kunci Fernet 32-byte urlsafe base64 khusus test.
const TEST_FERNET_KEY: &str = "cGFyaXR5LWZlcm5ldC1rZXktMzItYnl0ZXMtbG9uZyE=";
const TEST_GOOGLE_CLIENT_ID: &str = "parity-client.apps.googleusercontent.com";

struct TestEnv {
    base: String,
    pool: PgPool,
    mock: MockGoogle,
    client: reqwest::Client,
    minio_endpoint: String,
    minio_access: String,
    minio_secret: String,
    bucket: String,
}

impl TestEnv {
    async fn boot() -> Self {
        let db_url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL wajib diset ke database *_test");
        let (pg_base, db_name) = db_url.rsplit_once('/').expect("DATABASE_URL valid");
        assert!(db_name.ends_with("_test"), "hanya boleh jalan di database *_test (bukan {db_name})");

        let maint = PgPoolOptions::new().max_connections(1).connect(&format!("{pg_base}/postgres")).await.unwrap();
        let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM pg_database WHERE datname = $1")
            .bind(db_name)
            .fetch_optional(&maint)
            .await
            .unwrap();
        if exists.is_none() {
            sqlx::query(&format!(r#"CREATE DATABASE "{db_name}""#)).execute(&maint).await.unwrap();
        }
        maint.close().await;

        let pool = PgPoolOptions::new().max_connections(5).connect(&db_url).await.unwrap();
        db::migrate(&pool).await.unwrap();

        let minio_endpoint = std::env::var("MINIO_ENDPOINT").unwrap_or_else(|_| "minio:9000".into());
        let minio_access = std::env::var("MINIO_ACCESS_KEY").unwrap_or_else(|_| "minioadmin".into());
        let minio_secret = std::env::var("MINIO_SECRET_KEY").unwrap_or_else(|_| "minioadmin".into());
        let bucket = "kioku-test".to_string();

        let smtp_host = std::env::var("SMTP_HOST").unwrap_or_else(|_| "mailhog".into());
        let smtp_port: u16 = std::env::var("SMTP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(1025);

        let mock = MockGoogle::start().await;

        let cfg = ApiConfig {
            app_env: "test".into(),
            cors_origins: vec!["http://allowed.test".into()],
            trusted_proxies: vec![],
            public: PublicConfig {
                max_upload_size_mb: 200,
                allowed_audio_formats: vec!["mp3".into(), "mp4".into(), "wav".into(), "m4a".into()],
                avatar_max_size_mb: 5,
                recording_poll_interval_seconds: 3,
                recording_poll_max_minutes: 60,
                recording_chunk_seconds: 10,
                max_audio_duration_hours: 2,
                recording_audio_retention_days: 30,
            },
            database_url: db_url,
            db_max_connections: 5,
            jwt_secret: "test-jwt-secret".into(),
            jwt_expire_minutes: 1440,
            password_reset_expire_minutes: 30,
            email_verification_expire_minutes: 1440,
            auth_rate_limit_per_minute: 100,
            google_sso_enabled: true,
            google_client_id: TEST_GOOGLE_CLIENT_ID.into(),
            google_certs_url: mock.certs_url(),
            google_certs_timeout: Duration::from_secs(5),
            app_base_url: "http://app.test".into(),
            avatar_max_size_mb: 5,
            smtp: SmtpConfig {
                host: smtp_host,
                port: smtp_port,
                user: String::new(),
                password: String::new(),
                use_tls: false,
            },
            s3: S3Config {
                endpoint: minio_endpoint.clone(),
                access_key: minio_access.clone(),
                secret_key: minio_secret.clone(),
                bucket: bucket.clone(),
                secure: false,
                public_endpoint: "localhost:9000".into(),
            },
            recordings: RecordingConfig {
                allowed_formats: vec!["mp3".into(), "mp4".into(), "wav".into(), "m4a".into()],
                limits: StoreLimits { max_upload_size_mb: 200, max_audio_duration_hours: 2 },
                chunk_seconds: 10,
                chunk_max_size_mb: 5,
                chunk_count_tolerance_percent: 10,
                audio_retention_days: 30,
            },
            checkin_rate_limit_per_minute: 100,
            checkin_token_expire_hours: 24,
            calendar: Some(CalendarConfig {
                client_id: TEST_GOOGLE_CLIENT_ID.into(),
                client_secret: "test-secret".into(),
                encryption_key: TEST_FERNET_KEY.into(),
                api_base_url: mock.calendar_base_url(),
                token_url: mock.token_url(),
                timeout_seconds: 5,
            }),
            org_name: "Universitas Dian Nuswantoro".into(),
            org_logo_path: concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/logo.png").into(),
            calendar_oauth: CalendarOAuthConfig {
                sync_enabled: true,
                client_id: TEST_GOOGLE_CLIENT_ID.into(),
                client_secret: "test-secret".into(),
                redirect_uri: "http://api.test/api/v1/auth/google/calendar/callback".into(),
                encryption_key: TEST_FERNET_KEY.into(),
                token_url: mock.token_url(),
                timeout_seconds: 5,
            },
        };

        let state = Arc::new(ApiState::with_pool(cfg, pool.clone()).unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = kioku_api::http::app(state);
        tokio::spawn(async move {
            axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
        });

        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        TestEnv {
            base: format!("http://{addr}"),
            pool,
            mock,
            client,
            minio_endpoint,
            minio_access,
            minio_secret,
            bucket,
        }
    }
}

async fn mailhog_search(to: &str) -> Vec<Value> {
    let host = std::env::var("MAILHOG_HTTP").unwrap_or_else(|_| "http://mailhog:8025".into());
    let url = format!("{host}/api/v2/search?kind=to&query={to}");
    let v: Value = reqwest::get(url).await.unwrap().json().await.unwrap();
    v["items"].as_array().cloned().unwrap_or_default()
}

fn decode_mail_body(msg: &Value) -> String {
    if let Some(parts) = msg["MIME"]["Parts"].as_array() {
        for p in parts {
            let ct = p["Headers"]["Content-Type"].as_array().and_then(|a| a.first()).and_then(Value::as_str).unwrap_or("");
            if ct.contains("text/html") {
                let b = p["Body"].as_str().unwrap_or_default();
                let enc = p["Headers"]["Content-Transfer-Encoding"].as_array().and_then(|a| a.first()).and_then(Value::as_str).unwrap_or("");
                if enc.eq_ignore_ascii_case("base64") {
                    let cleaned: String = b.chars().filter(|c| !c.is_whitespace()).collect();
                    if let Ok(bytes) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, cleaned) {
                        return String::from_utf8_lossy(&bytes).into_owned();
                    }
                }
                return b.to_string();
            }
        }
    }
    let raw = msg["Content"]["Body"].as_str().unwrap_or_default();
    if let Some((_, after)) = raw.split_once("Content-Transfer-Encoding: base64") {
        let block = after.trim_start().split("\r\n--").next().unwrap_or(after).split("\n--").next().unwrap_or(after);
        let cleaned: String = block.chars().filter(|c| !c.is_whitespace()).collect();
        if let Ok(bytes) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, cleaned) {
            return String::from_utf8_lossy(&bytes).into_owned();
        }
    }
    raw.to_string()
}

fn extract_link_token(html: &str, prefix: &str) -> String {
    let idx = html.find(prefix).unwrap_or_else(|| panic!("tautan {prefix} tidak ditemukan di email: {html}"));
    let rest = &html[idx + prefix.len()..];
    let end = rest.find(|c: char| c == '"' || c == '\'' || c == '<' || c.is_whitespace()).unwrap_or(rest.len());
    rest[..end].to_string()
}

/// PNG 1x1 transparan yang sah (lolos verifikasi Pillow/Rust).
fn tiny_png() -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, 1, 1);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&[255, 0, 0, 255]).unwrap();
    }
    buf
}

fn multipart_file(filename: &str, content_type: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----KiokuTestBoundary7MA4YWxkTrZu0gW";
    let mut body = Vec::with_capacity(bytes.len() + 256);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
#[ignore]
async fn auth_verification_profile_sso_and_admin_flow() {
    let env = TestEnv::boot().await;
    let tag = Uuid::new_v4().simple().to_string()[..8].to_string();
    let email = format!("user-{tag}@kioku.test");
    let super_email = format!("super-{tag}@kioku.test");

    // 1. Register -> belum verifikasi tidak bisa login (403)
    let r = env
        .client
        .post(format!("{}/api/v1/auth/register", env.base))
        .json(&json!({"name": "Rina", "email": email, "password": "password123"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201, "{}", r.text().await.unwrap());

    let r = env
        .client
        .post(format!("{}/api/v1/auth/login", env.base))
        .json(&json!({"email": email, "password": "password123"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    assert_eq!(r.json::<Value>().await.unwrap()["detail"], "Email belum diverifikasi");

    // 2. Konfirmasi verifikasi wajib password yang benar
    let mails = mailhog_search(&email).await;
    assert!(!mails.is_empty(), "email verifikasi harus masuk Mailhog");
    let vtoken = extract_link_token(&decode_mail_body(&mails[0]), "/verify-email/");

    let r = env
        .client
        .post(format!("{}/api/v1/auth/verify-email/confirm", env.base))
        .json(&json!({"token": vtoken, "password": "salah"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);

    let r = env
        .client
        .post(format!("{}/api/v1/auth/verify-email/confirm", env.base))
        .json(&json!({"token": vtoken, "password": "password123"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);

    // 3. Login + profil + upload/hapus avatar
    let r = env
        .client
        .post(format!("{}/api/v1/auth/login", env.base))
        .json(&json!({"email": email, "password": "password123"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let user_jwt = r.json::<Value>().await.unwrap()["access_token"].as_str().unwrap().to_string();

    let r = env
        .client
        .patch(format!("{}/api/v1/auth/me", env.base))
        .bearer_auth(&user_jwt)
        .json(&json!({"job_title": "Engineer", "department": "R&D"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let me: Value = r.json().await.unwrap();
    assert_eq!(me["job_title"], "Engineer");

    let (ct, mp_body) = multipart_file("avatar.png", "image/png", &tiny_png());
    let r = env
        .client
        .post(format!("{}/api/v1/auth/me/avatar", env.base))
        .bearer_auth(&user_jwt)
        .header("content-type", ct)
        .body(mp_body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.json::<Value>().await.unwrap()["avatar_url"].as_str().unwrap().contains("avatars/"));

    let r = env
        .client
        .delete(format!("{}/api/v1/auth/me/avatar", env.base))
        .bearer_auth(&user_jwt)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.json::<Value>().await.unwrap()["avatar_url"].is_null());

    // 4. Google SSO (token RS256 valid dari oracle.json, diverifikasi terhadap MockGoogle certs)
    sqlx::query("DELETE FROM users WHERE email = 'a@b.c' OR google_sub = '1234567890'")
        .execute(&env.pool)
        .await
        .unwrap();
    let oracle: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../testdata/oracle/oracle.json")).unwrap(),
    )
    .unwrap();
    let gtoken = oracle["google"]["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "valid")
        .unwrap()["token"]
        .as_str()
        .unwrap();
    let r = env
        .client
        .post(format!("{}/api/v1/auth/google", env.base))
        .json(&json!({"id_token": gtoken}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.json::<Value>().await.unwrap()["email"], "a@b.c");

    // 5. Superadmin: promote, suspend (langsung menendang token aktif), reset password sekali pakai, proteksi superadmin terakhir
    // Bersihkan superadmin lain supaya cek "superadmin terakhir" deterministik
    sqlx::query("UPDATE users SET role = 'user' WHERE role = 'superadmin'").execute(&env.pool).await.unwrap();
    seed_accounts(
        &env.pool,
        &[SeedAccount {
            email: super_email.clone(),
            password: "superpassword".into(),
            role: SeedRole::Superadmin,
            name: "Super Admin".into(),
        }],
    )
    .await
    .unwrap();
    let super_jwt = env
        .client
        .post(format!("{}/api/v1/auth/login", env.base))
        .json(&json!({"email": super_email, "password": "superpassword"}))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["access_token"]
        .as_str()
        .unwrap()
        .to_string();

    let super_me: Value = env
        .client
        .get(format!("{}/api/v1/auth/me", env.base))
        .bearer_auth(&super_jwt)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let super_id = super_me["id"].as_str().unwrap();

    // Superadmin terakhir tidak boleh diturunkan rolenya (403 Forbidden)
    let r = env
        .client
        .patch(format!("{}/api/v1/admin/users/{super_id}/role", env.base))
        .bearer_auth(&super_jwt)
        .json(&json!({"role": "admin"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);

    let user_id = me["id"].as_str().unwrap();
    // Suspend menendang token aktif seketika
    let r = env
        .client
        .patch(format!("{}/api/v1/admin/users/{user_id}/suspend", env.base))
        .bearer_auth(&super_jwt)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let kicked = env.client.get(format!("{}/api/v1/auth/me", env.base)).bearer_auth(&user_jwt).send().await.unwrap();
    assert_eq!(kicked.status(), 401);

    env.client
        .patch(format!("{}/api/v1/admin/users/{user_id}/unsuspend", env.base))
        .bearer_auth(&super_jwt)
        .send()
        .await
        .unwrap();

    // Reset password sekali pakai
    let r = env
        .client
        .post(format!("{}/api/v1/admin/users/{user_id}/reset-password", env.base))
        .bearer_auth(&super_jwt)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 202);
    let user_mails = mailhog_search(&email).await;
    let reset_html = user_mails
        .iter()
        .map(decode_mail_body)
        .find(|b| b.contains("/reset-password/"))
        .expect("email reset password ada");
    let rtoken = extract_link_token(&reset_html, "/reset-password/");

    let r = env
        .client
        .post(format!("{}/api/v1/auth/reset-password/confirm", env.base))
        .json(&json!({"token": rtoken, "new_password": "passwordbaru123"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    // Pemakaian kedua ditolak (single-use fingerprint `pwd`)
    let r2 = env
        .client
        .post(format!("{}/api/v1/auth/reset-password/confirm", env.base))
        .json(&json!({"token": rtoken, "new_password": "passwordketiga123"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r2.status(), 400);
}

#[tokio::test]
#[ignore]
async fn meetings_slashless_checkin_action_items_and_calendar_oauth_flow() {
    let env = TestEnv::boot().await;
    env.mock.clear_gcal();
    let tag = Uuid::new_v4().simple().to_string()[..8].to_string();
    let org_email = format!("org-{tag}@kioku.test");
    let other_email = format!("other-{tag}@kioku.test");
    let guest_email = format!("guest-{tag}@kioku.test");

    seed_accounts(
        &env.pool,
        &[
            SeedAccount { email: org_email.clone(), password: "pw1".into(), role: SeedRole::User, name: "Org".into() },
            SeedAccount { email: other_email.clone(), password: "pw2".into(), role: SeedRole::User, name: "Other".into() },
        ],
    )
    .await
    .unwrap();

    let login = |em: String, pw: &'static str| {
        let c = env.client.clone();
        let base = env.base.clone();
        async move {
            c.post(format!("{base}/api/v1/auth/login"))
                .json(&json!({"email": em, "password": pw}))
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()["access_token"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    let org_jwt = login(org_email.clone(), "pw1").await;
    let other_jwt = login(other_email.clone(), "pw2").await;

    // 1. Calendar OAuth: connect -> callback tolak cookie user lain (CSRF) -> callback sukses dengan cookie pemilik
    let r = env
        .client
        .get(format!("{}/api/v1/auth/google/calendar/connect", env.base))
        .header("cookie", format!("access_token={org_jwt}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 307);
    let loc = r.headers()["location"].to_str().unwrap();
    let query = loc.split_once('?').unwrap().1;
    let state_param = kioku_common::pycompat::parse_qsl(query)
        .into_iter()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1;

    let csrf = env
        .client
        .get(format!("{}/api/v1/auth/google/calendar/callback", env.base))
        .query(&[("code", "ok1"), ("state", state_param.as_str())])
        .header("cookie", format!("access_token={other_jwt}"))
        .send()
        .await
        .unwrap();
    assert_eq!(csrf.status(), 307);
    assert!(csrf.headers()["location"].to_str().unwrap().ends_with("?calendar=error"));

    let ok_cb = env
        .client
        .get(format!("{}/api/v1/auth/google/calendar/callback", env.base))
        .query(&[("code", "ok1"), ("state", state_param.as_str())])
        .header("cookie", format!("access_token={org_jwt}"))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_cb.status(), 307);
    assert!(ok_cb.headers()["location"].to_str().unwrap().ends_with("?calendar=connected"));

    let st: Value = env
        .client
        .get(format!("{}/api/v1/me/calendar-status", env.base))
        .bearer_auth(&org_jwt)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(st["connected"], true);

    // 2. Buat & daftar meeting lewat `/api/v1/meetings` TANPA trailing slash (jalur frontend)
    let now_iso = chrono::Utc::now().to_rfc3339();
    let created: Value = env
        .client
        .post(format!("{}/api/v1/meetings", env.base))
        .bearer_auth(&org_jwt)
        .json(&json!({
            "title": format!("Rapat Sprint {tag}"),
            "scheduled_at": now_iso,
            "duration_minutes": 120,
            "location": "Ruang H.3.1",
            "participant_emails": [guest_email]
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let meeting_id = created["id"].as_str().unwrap().to_string();

    let list_resp = env
        .client
        .get(format!("{}/api/v1/meetings", env.base))
        .bearer_auth(&org_jwt)
        .send()
        .await
        .unwrap();
    assert_eq!(list_resp.status(), 200);
    let list_json: Value = list_resp.json().await.unwrap();
    assert!(list_json["items"].as_array().unwrap().iter().any(|m| m["id"] == meeting_id));

    // Tunggu sync Calendar latar selesai
    for _ in 0..30 {
        if env.mock.gcal_requests().iter().any(|r| r["method"] == "POST" && r["path"].as_str().unwrap_or("").contains("/events")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        env.mock.gcal_requests().iter().any(|r| r["method"] == "POST" && r["path"].as_str().unwrap_or("").contains("/events")),
        "event Google Calendar harus dibuat di latar"
    );

    // 3. Undangan email + portal check-in publik + action item
    let token: String = sqlx::query_scalar(
        "SELECT i.token FROM invitations i JOIN meeting_participants mp ON mp.id = i.participant_id \
         WHERE mp.meeting_id = $1::uuid AND mp.email = $2",
    )
    .bind(&meeting_id)
    .bind(&guest_email)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert!(!mailhog_search(&guest_email).await.is_empty(), "email undangan harus terkirim");

    let page = env.client.get(format!("{}/api/v1/check-in/{token}", env.base)).send().await.unwrap();
    assert_eq!(page.status(), 200);
    let conf = env.client.post(format!("{}/api/v1/check-in/{token}/confirm", env.base)).send().await.unwrap();
    assert_eq!(conf.status(), 200);
    assert_eq!(conf.json::<Value>().await.unwrap()["message"], "Kehadiran berhasil dikonfirmasi");

    let guest_pid = created["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["email"] == guest_email)
        .unwrap()["id"]
        .as_str()
        .unwrap();

    let ai: Value = env
        .client
        .post(format!("{}/api/v1/meetings/{meeting_id}/action-items", env.base))
        .bearer_auth(&org_jwt)
        .json(&json!({"task": "Kirim materi demo", "assignee_participant_id": guest_pid}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ai_id = ai["id"].as_str().unwrap();

    // Sebelum notulen dipublikasikan, portal check-in menyembunyikan action item (404)
    let hidden = env
        .client
        .patch(format!("{}/api/v1/check-in/{token}/action-items/{ai_id}", env.base))
        .json(&json!({"status": "done"}))
        .send()
        .await
        .unwrap();
    assert_eq!(hidden.status(), 404);

    sqlx::query("UPDATE meetings SET notulen_status = 'published' WHERE id = $1::uuid")
        .bind(&meeting_id)
        .execute(&env.pool)
        .await
        .unwrap();

    let done = env
        .client
        .patch(format!("{}/api/v1/check-in/{token}/action-items/{ai_id}", env.base))
        .json(&json!({"status": "done"}))
        .send()
        .await
        .unwrap();
    assert_eq!(done.status(), 200);
    assert_eq!(done.json::<Value>().await.unwrap()["status"], "done");

    // 4. Hapus meeting -> 204 + event Calendar ikut dihapus
    let del = env
        .client
        .delete(format!("{}/api/v1/meetings/{meeting_id}", env.base))
        .bearer_auth(&org_jwt)
        .send()
        .await
        .unwrap();
    assert_eq!(del.status(), 204);
    for _ in 0..30 {
        if env.mock.gcal_requests().iter().any(|r| r["method"] == "DELETE") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(env.mock.gcal_requests().iter().any(|r| r["method"] == "DELETE"));
}

#[tokio::test]
#[ignore]
async fn recordings_pipeline_notulen_pdf_and_audio_retention_flow() {
    let env = TestEnv::boot().await;
    let tag = Uuid::new_v4().simple().to_string()[..8].to_string();
    let org_email = format!("recorg-{tag}@kioku.test");
    let guest_email = format!("recguest-{tag}@kioku.test");

    // Bersihkan antrean rekaman queued sisa test lain
    sqlx::query("UPDATE recordings SET processing_status = 'failed' WHERE processing_status = 'queued'")
        .execute(&env.pool)
        .await
        .unwrap();

    seed_accounts(
        &env.pool,
        &[SeedAccount { email: org_email.clone(), password: "pw1".into(), role: SeedRole::User, name: "Budi".into() }],
    )
    .await
    .unwrap();
    let org_jwt = env
        .client
        .post(format!("{}/api/v1/auth/login", env.base))
        .json(&json!({"email": org_email, "password": "pw1"}))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["access_token"]
        .as_str()
        .unwrap()
        .to_string();

    let created: Value = env
        .client
        .post(format!("{}/api/v1/meetings", env.base))
        .bearer_auth(&org_jwt)
        .json(&json!({
            "title": format!("Rapat Evaluasi {tag}"),
            "scheduled_at": chrono::Utc::now().to_rfc3339(),
            "duration_minutes": 60,
            "participant_emails": [guest_email]
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let meeting_id = created["id"].as_str().unwrap().to_string();

    // 1. Sesi rekam langsung (start + chunk + get) lalu batalkan di DB supaya bisa uji upload manual
    let s = env
        .client
        .post(format!("{}/api/v1/meetings/{meeting_id}/recording/sessions", env.base))
        .bearer_auth(&org_jwt)
        .json(&json!({"mime_type": "audio/webm"}))
        .send()
        .await
        .unwrap();
    assert_eq!(s.status(), 201);
    let sid = s.json::<Value>().await.unwrap()["session_id"].as_str().unwrap().to_string();
    let ch = env
        .client
        .put(format!("{}/api/v1/meetings/{meeting_id}/recording/sessions/{sid}/chunks/0", env.base))
        .bearer_auth(&org_jwt)
        .header("content-type", "audio/webm")
        .body(vec![0x1a, 0x45, 0xdf, 0xa3, 1, 2, 3, 4])
        .send()
        .await
        .unwrap();
    assert_eq!(ch.status(), 200);
    assert_eq!(ch.json::<Value>().await.unwrap()["chunk_count"], 1);
    sqlx::query("UPDATE recording_sessions SET status = 'abandoned' WHERE id = $1::uuid")
        .bind(&sid)
        .execute(&env.pool)
        .await
        .unwrap();

    // 2. Upload rekaman manual -> diproses oleh kioku-pipeline terhadap MockGoogle sampai `completed`
    let wav_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../testdata/oracle/audio/pcm16.wav")).unwrap();
    let (ct, mp_body) = multipart_file("rapat.wav", "audio/wav", &wav_bytes);
    let up = env
        .client
        .post(format!("{}/api/v1/meetings/{meeting_id}/recording", env.base))
        .bearer_auth(&org_jwt)
        .header("content-type", ct)
        .body(mp_body)
        .send()
        .await
        .unwrap();
    assert_eq!(up.status(), 202);

    env.mock.set_gemini_scenario(
        r#"[{"speaker":"SPEAKER_00","text":"Selamat pagi semua, kita bahas anggaran."},{"speaker":"SPEAKER_01","text":"Budi akan menyiapkan laporan anggaran."}]"#,
        r#"{"tldr":"Membahas laporan anggaran kuartal.","decisions":["Menyiapkan laporan anggaran"],"topics":["Anggaran"]}"#,
        r#"{"action_items":[{"task":"Siapkan laporan anggaran","assignee_name":"Budi","due_date_text":"2026-12-20"}]}"#,
    );

    let pcfg = kioku_pipeline::config::Config {
        database_url: String::new(),
        minio_endpoint: env.minio_endpoint.clone(),
        minio_access_key: env.minio_access.clone(),
        minio_secret_key: env.minio_secret.clone(),
        minio_bucket: env.bucket.clone(),
        minio_secure: false,
        gemini_api_key: "test-gemini-key".into(),
        gemini_model: "test-model".into(),
        gemini_base_url: env.mock.base_url(),
        file_processing_timeout: Duration::from_secs(10),
        file_poll_interval: Duration::from_secs(1),
        upload_status_retries: 2,
        transcribe_timeout: Duration::from_secs(10),
        extract_timeout: Duration::from_secs(10),
        max_retries: 2,
        retry_backoff_seconds: 1,
        retry_backoff_max_seconds: 2,
        time_limit: Duration::from_secs(60),
        max_concurrent: 1,
        db_max_connections: 3,
        lease_seconds: 60,
        poll_interval: Duration::from_secs(1),
        heartbeat: Duration::from_secs(10),
        prompts_dir: concat!(env!("CARGO_MANIFEST_DIR"), "/../prompts").into(),
    };
    let pctx = kioku_pipeline::pipeline::Ctx {
        storage: kioku_pipeline::storage::Storage::new(&pcfg),
        gemini: kioku_pipeline::gemini::Gemini::new(&pcfg.gemini_base_url, &pcfg.gemini_api_key, &pcfg.gemini_model, 2),
        prompts: kioku_pipeline::pipeline::Prompts::load(&pcfg.prompts_dir).unwrap(),
        pool: env.pool.clone(),
        cfg: pcfg,
        cleanup: TaskTracker::new(),
    };

    let job = kioku_pipeline::db::claim(&env.pool, 60, 2).await.unwrap().expect("rekaman queued diklaim");
    assert_eq!(job.meeting_id.to_string(), meeting_id);
    kioku_pipeline::pipeline::run_attempt(&pctx, &job).await.unwrap();
    kioku_pipeline::db::release(&env.pool, &job).await.unwrap();
    pctx.cleanup.close();
    pctx.cleanup.wait().await;

    let st: Value = env
        .client
        .get(format!("{}/api/v1/meetings/{meeting_id}/recording/status", env.base))
        .bearer_auth(&org_jwt)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(st["processing_status"], "completed");

    // 3. Edit ringkasan, ganti speaker, publish (serentak kedua -> 409), unduh PDF & cek email distribusi
    let r = env
        .client
        .patch(format!("{}/api/v1/meetings/{meeting_id}/transcript/speakers", env.base))
        .bearer_auth(&org_jwt)
        .json(&json!({"renames": {"SPEAKER_00": "Budi"}}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);

    let r = env
        .client
        .patch(format!("{}/api/v1/meetings/{meeting_id}/summary", env.base))
        .bearer_auth(&org_jwt)
        .json(&json!({"tldr": "Ringkasan final hasil review organizer."}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);

    let pub1 = env
        .client
        .post(format!("{}/api/v1/meetings/{meeting_id}/notulen/publish", env.base))
        .bearer_auth(&org_jwt)
        .send()
        .await
        .unwrap();
    assert_eq!(pub1.status(), 200);

    let pub_dup = env
        .client
        .post(format!("{}/api/v1/meetings/{meeting_id}/notulen/publish", env.base))
        .bearer_auth(&org_jwt)
        .send()
        .await
        .unwrap();
    assert_eq!(pub_dup.status(), 409);

    for _ in 0..40 {
        let sent: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM email_logs WHERE meeting_id = $1::uuid AND type = 'distribution' AND status = 'sent'",
        )
        .bind(&meeting_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
        if sent >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let pdf_resp = env
        .client
        .get(format!("{}/api/v1/meetings/{meeting_id}/notulen.pdf", env.base))
        .bearer_auth(&org_jwt)
        .send()
        .await
        .unwrap();
    assert_eq!(pdf_resp.status(), 200);
    let pdf_bytes = pdf_resp.bytes().await.unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-"), "harus file PDF valid");

    // 4. Audio masih bisa diunduh (200), lalu setelah kadaluwarsa 31 hari & sweep jalan menjadi 410 Gone
    let audio_ok = env
        .client
        .get(format!("{}/api/v1/meetings/{meeting_id}/recording/audio", env.base))
        .bearer_auth(&org_jwt)
        .send()
        .await
        .unwrap();
    assert_eq!(audio_ok.status(), 200);
    assert_eq!(audio_ok.bytes().await.unwrap().as_ref(), wav_bytes.as_slice());

    sqlx::query("UPDATE recordings SET uploaded_at = now() - interval '31 days' WHERE meeting_id = $1::uuid")
        .bind(&meeting_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let rec_storage = kioku_recording::storage::RecStorage::new(
        &env.minio_endpoint,
        false,
        &env.minio_access,
        &env.minio_secret,
        &env.bucket,
    );
    let rcfg = kioku_pipeline::recordings::RecConfig {
        database_url: String::new(),
        db_max_connections: 2,
        minio_endpoint: env.minio_endpoint.clone(),
        minio_access_key: env.minio_access.clone(),
        minio_secret_key: env.minio_secret.clone(),
        minio_bucket: env.bucket.clone(),
        minio_secure: false,
        limits: StoreLimits { max_upload_size_mb: 200, max_audio_duration_hours: 2 },
        sample_rate: 16000,
        bitrate_kbps: 48,
        lease: Duration::from_secs(60),
        heartbeat: Duration::from_secs(10),
        abandon: chrono::Duration::minutes(10),
        failed_retention: chrono::Duration::hours(24),
        sweep_interval: Duration::from_secs(60),
        audio_retention_days: 30,
        time_limit: Duration::from_secs(60),
        poll_interval: Duration::from_secs(1),
    };
    let stats = kioku_pipeline::recordings::sweep(&env.pool, &rec_storage, &rcfg, chrono::Utc::now()).await;
    assert!(stats.audio_deleted >= 1, "sweep harus menghapus audio kedaluwarsa: {stats:?}");

    let audio_gone = env
        .client
        .get(format!("{}/api/v1/meetings/{meeting_id}/recording/audio", env.base))
        .bearer_auth(&org_jwt)
        .send()
        .await
        .unwrap();
    assert_eq!(audio_gone.status(), 410);
}
