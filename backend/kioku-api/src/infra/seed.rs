//! Auto-seeder akun admin & superadmin dari environment saat server API start.
//!
//! Port langsung dari `backend/app/services/seed.py`:
//! - `SUPERADMIN_EMAIL` / `SUPERADMIN_PASSWORD` diproses lebih dulu (`role=superadmin`, nama `"Super Admin"`),
//!   lalu `ADMIN_EMAIL` / `ADMIN_PASSWORD` (`role=admin`, nama `"Admin"`).
//! - Pasangan kosong dilewati; pasangan terisi sebelah dilewati dengan peringatan ke stderr.
//! - Email belum ada → akun dibuat (`auth_provider='local'`, bcrypt cost 12, `email_verified_at=now()`).
//! - Email sudah ada → password, nama, dan `email_verified_at` TIDAK PERNAH ditimpa.
//! - Role existing < target → dinaikkan + dicatat ke `audit_logs` (`actor_id = NULL`, `action = 'promote_user'`).
//! - Role existing >= target → dibiarkan (tidak pernah menurunkan role).
//! - Error tak terduga di seeder dicatat ke stderr dan tidak pernah memblokir startup server.

use anyhow::{anyhow, Result};
use chrono::Utc;
use kioku_common::pycompat::py_strip;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::security::password::hash_password;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeedRole {
    User,
    Admin,
    Superadmin,
}

impl SeedRole {
    pub fn as_str(self) -> &'static str {
        match self {
            SeedRole::User => "user",
            SeedRole::Admin => "admin",
            SeedRole::Superadmin => "superadmin",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            SeedRole::User => 0,
            SeedRole::Admin => 1,
            SeedRole::Superadmin => 2,
        }
    }

    fn from_db(s: &str) -> Result<Self> {
        match s {
            "user" => Ok(SeedRole::User),
            "admin" => Ok(SeedRole::Admin),
            "superadmin" => Ok(SeedRole::Superadmin),
            other => Err(anyhow!("role user tidak dikenal di DB: {other:?}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeedAccount {
    pub email: String,
    pub password: String,
    pub role: SeedRole,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSeeds {
    pub accounts: Vec<SeedAccount>,
    pub warnings: Vec<String>,
}

/// Bangun daftar akun dari pasangan env `(SUPERADMIN_*, ADMIN_*)`.
/// Superadmin selalu lebih dulu: jika email-nya sama dengan admin, superadmin menang.
pub fn parse_seed_env(super_email: &str, super_pw: &str, admin_email: &str, admin_pw: &str) -> ParsedSeeds {
    let pairs = [
        ("SUPERADMIN", super_email, super_pw, SeedRole::Superadmin, "Super Admin"),
        ("ADMIN", admin_email, admin_pw, SeedRole::Admin, "Admin"),
    ];
    let mut accounts = Vec::new();
    let mut warnings = Vec::new();

    for (prefix, raw_email, raw_pw, role, name) in pairs {
        let email = py_strip(raw_email).to_lowercase();
        let password = py_strip(raw_pw).to_string();

        if email.is_empty() && password.is_empty() {
            continue;
        }
        if email.is_empty() || password.is_empty() {
            warnings.push(format!(
                "[seed] {prefix} dilewati: {prefix}_EMAIL dan {prefix}_PASSWORD harus diisi dua-duanya."
            ));
            continue;
        }
        accounts.push(SeedAccount { email, password, role, name: name.to_string() });
    }

    ParsedSeeds { accounts, warnings }
}

pub async fn seed_accounts(pool: &PgPool, accounts: &[SeedAccount]) -> Result<()> {
    for account in accounts {
        let existing = sqlx::query("SELECT id, role::text AS role FROM users WHERE email = $1")
            .bind(&account.email)
            .fetch_optional(pool)
            .await?;

        let Some(row) = existing else {
            let pw_hash = hash_password(account.password.clone())
                .await
                .map_err(|e| anyhow!("gagal membuat hash password untuk {}: {:?}", account.email, e))?;
            let now = Utc::now();
            sqlx::query(
                "INSERT INTO users (id, email, name, password_hash, role, auth_provider, created_at, email_verified_at) \
                 VALUES ($1, $2, $3, $4, $5::userrole, 'local'::authprovider, $6, $6)",
            )
            .bind(Uuid::new_v4())
            .bind(&account.email)
            .bind(&account.name)
            .bind(pw_hash)
            .bind(account.role.as_str())
            .bind(now)
            .execute(pool)
            .await?;
            tracing::info!("[seed] dibuat: {} (role={})", account.email, account.role.as_str());
            continue;
        };

        let user_id: Uuid = row.try_get("id")?;
        let old_role_str: String = row.try_get("role")?;
        let old_role = SeedRole::from_db(&old_role_str)?;

        if old_role.rank() >= account.role.rank() {
            tracing::info!(
                "[seed] dilewati: {} sudah ada (role={}, password tidak ditimpa)",
                account.email,
                old_role.as_str()
            );
            continue;
        }

        let mut tx = pool.begin().await?;
        sqlx::query("UPDATE users SET role = $1::userrole WHERE id = $2")
            .bind(account.role.as_str())
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        let reason = format!(
            "auto-seed from env: role changed from {} to {}",
            old_role.as_str(),
            account.role.as_str()
        );
        sqlx::query(
            "INSERT INTO audit_logs (id, actor_id, action, target_type, target_id, reason, created_at) \
             VALUES ($1, NULL, 'promote_user'::auditaction, 'user', $2, $3, $4)",
        )
        .bind(Uuid::new_v4())
        .bind(user_id)
        .bind(reason)
        .bind(Utc::now())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(
            "[seed] dinaikkan: {} {} -> {} (password tidak ditimpa)",
            account.email,
            old_role.as_str(),
            account.role.as_str()
        );
    }
    Ok(())
}

/// Baca `SUPERADMIN_*` / `ADMIN_*` dari env proses dan jalankan seeder secara non-fatal.
pub async fn run_seed_from_env(pool: &PgPool) {
    let super_email = std::env::var("SUPERADMIN_EMAIL").unwrap_or_default();
    let super_pw = std::env::var("SUPERADMIN_PASSWORD").unwrap_or_default();
    let admin_email = std::env::var("ADMIN_EMAIL").unwrap_or_default();
    let admin_pw = std::env::var("ADMIN_PASSWORD").unwrap_or_default();

    let parsed = parse_seed_env(&super_email, &super_pw, &admin_email, &admin_pw);
    for w in &parsed.warnings {
        eprintln!("{w}");
    }
    if parsed.accounts.is_empty() {
        tracing::info!("[seed] SUPERADMIN_*/ADMIN_* kosong — tidak ada akun yang di-seed.");
        return;
    }
    if let Err(e) = seed_accounts(pool, &parsed.accounts).await {
        eprintln!("[seed] DILEWATI karena error tak terduga: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_superadmin_and_admin_with_strip_and_lowercase() {
        let p = parse_seed_env("  Super@Example.COM ", "  pw1  ", "admin@example.com", "p|a;ss w0rd");
        assert!(p.warnings.is_empty());
        assert_eq!(
            p.accounts,
            vec![
                SeedAccount {
                    email: "super@example.com".into(),
                    password: "pw1".into(),
                    role: SeedRole::Superadmin,
                    name: "Super Admin".into(),
                },
                SeedAccount {
                    email: "admin@example.com".into(),
                    password: "p|a;ss w0rd".into(),
                    role: SeedRole::Admin,
                    name: "Admin".into(),
                },
            ]
        );
    }

    #[test]
    fn blank_and_half_filled_pairs_are_skipped_safely() {
        let blank = parse_seed_env("", "", "   ", "\t");
        assert!(blank.accounts.is_empty() && blank.warnings.is_empty());

        let half = parse_seed_env("super@example.com", "", "admin@example.com", "pw");
        assert_eq!(half.accounts.len(), 1);
        assert_eq!(half.accounts[0].role, SeedRole::Admin);
        assert_eq!(half.warnings.len(), 1);
        assert!(half.warnings[0].contains("SUPERADMIN dilewati"), "{:?}", half.warnings);
    }

    /// Verifikasi migrasi dari database kosong (`*_test`) dan seluruh aturan idempotensi auto-seeder.
    #[tokio::test]
    #[ignore]
    async fn migrate_and_seed_rules_on_fresh_db() {
        use crate::security::password::verify_password_blocking;
        use sqlx::postgres::PgPoolOptions;

        let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL wajib diset ke database *_test");
        let (base, db_name) = url.rsplit_once('/').expect("DATABASE_URL valid");
        assert!(db_name.ends_with("_test"), "hanya boleh jalan di database *_test (bukan {db_name})");

        let maint = PgPoolOptions::new().max_connections(1).connect(&format!("{base}/postgres")).await.unwrap();
        sqlx::query(&format!(r#"DROP DATABASE IF EXISTS "{db_name}" WITH (FORCE)"#)).execute(&maint).await.unwrap();
        sqlx::query(&format!(r#"CREATE DATABASE "{db_name}""#)).execute(&maint).await.unwrap();
        maint.close().await;

        let pool = PgPoolOptions::new().max_connections(2).connect(&url).await.unwrap();
        crate::infra::db::migrate(&pool).await.unwrap();
        // Idempoten bila dijalankan ulang
        crate::infra::db::migrate(&pool).await.unwrap();

        let table_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.tables \
             WHERE table_schema = 'public' AND table_name <> '_sqlx_migrations'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(table_count, 15, "harus 15 tabel bisnis");

        let enum_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace \
             WHERE n.nspname = 'public' AND t.typtype = 'e'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(enum_count, 15, "harus 15 enum PostgreSQL");

        // 1. Buat baru + email sama di kedua pasangan -> superadmin menang, tanpa AuditLog
        let same = parse_seed_env("same@example.com", "pw-awal", "same@example.com", "pw-admin");
        seed_accounts(&pool, &same.accounts).await.unwrap();
        let row = sqlx::query("SELECT name, password_hash, role::text AS role, email_verified_at IS NOT NULL AS verified FROM users WHERE email = 'same@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row.get::<String, _>("role"), "superadmin");
        assert_eq!(row.get::<String, _>("name"), "Super Admin");
        assert!(row.get::<bool, _>("verified"));
        assert!(verify_password_blocking("pw-awal", &row.get::<String, _>("password_hash")).unwrap());
        let logs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_logs").fetch_one(&pool).await.unwrap();
        assert_eq!(logs, 0);

        // 2. Akun unverified user dinaikkan ke admin -> password, nama, dan status unverified tetap; AuditLog tercatat dengan actor_id = NULL
        let uid = Uuid::new_v4();
        let hash_lama = hash_password("rahasia-lama".into()).await.unwrap();
        sqlx::query(
            "INSERT INTO users (id, email, name, password_hash, role, auth_provider, created_at, email_verified_at) \
             VALUES ($1, 'calon@example.com', 'Nama Asli', $2, 'user', 'local', now(), NULL)",
        )
        .bind(uid)
        .bind(&hash_lama)
        .execute(&pool)
        .await
        .unwrap();

        seed_accounts(
            &pool,
            &[SeedAccount {
                email: "calon@example.com".into(),
                password: "password-baru-diabaikan".into(),
                role: SeedRole::Admin,
                name: "Admin".into(),
            }],
        )
        .await
        .unwrap();

        let promoted = sqlx::query("SELECT name, password_hash, role::text AS role, email_verified_at IS NULL AS still_unverified FROM users WHERE id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(promoted.get::<String, _>("role"), "admin");
        assert_eq!(promoted.get::<String, _>("name"), "Nama Asli");
        assert!(promoted.get::<bool, _>("still_unverified"), "akun unverified tidak boleh diverifikasi otomatis oleh seeder");
        assert!(verify_password_blocking("rahasia-lama", &promoted.get::<String, _>("password_hash")).unwrap());

        let log = sqlx::query("SELECT actor_id, action::text AS action, reason FROM audit_logs WHERE target_id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(log.get::<Option<Uuid>, _>("actor_id").is_none());
        assert_eq!(log.get::<String, _>("action"), "promote_user");
        assert_eq!(log.get::<String, _>("reason"), "auto-seed from env: role changed from user to admin");

        // 3. Tidak pernah menurunkan role & idempoten pada run ulang
        seed_accounts(
            &pool,
            &[SeedAccount {
                email: "same@example.com".into(),
                password: "x".into(),
                role: SeedRole::User,
                name: "User".into(),
            }],
        )
        .await
        .unwrap();
        let role_after: String = sqlx::query_scalar("SELECT role::text FROM users WHERE email = 'same@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(role_after, "superadmin");
        let total_logs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_logs").fetch_one(&pool).await.unwrap();
        assert_eq!(total_logs, 1);

        pool.close().await;
    }
}
