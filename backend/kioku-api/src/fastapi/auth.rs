//! Dependency auth FastAPI: `HTTPBearer()` → `_decode_user_token` → peran
//! (`get_current_user`, `get_current_admin_user`, `get_current_superadmin_user` di `services/auth.py`).

use chrono::{DateTime, Utc};
use http::{header, HeaderMap, StatusCode};
use sqlx::PgPool;
use uuid::Uuid;

use super::error::ApiError;
use crate::security::jwt::{access_subject, decode_hs256, JwtError};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    User,
    Admin,
    Superadmin,
}

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "user" => Some(Role::User),
            "admin" => Some(Role::Admin),
            "superadmin" => Some(Role::Superadmin),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Admin => "admin",
            Role::Superadmin => "superadmin",
        }
    }

    /// `ROLE_RANK` di `models/user.py`.
    pub fn rank(&self) -> u8 {
        *self as u8
    }
}

/// Baris `users` yang dibutuhkan endpoint Rust.
#[derive(Clone, Debug)]
pub struct CurrentUser {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub password_hash: Option<String>,
    pub role: Role,
    pub suspended_at: Option<DateTime<Utc>>,
    /// NULL = email belum diverifikasi (akun tidak bisa login).
    pub email_verified_at: Option<DateTime<Utc>>,
    /// Email baru yang menunggu konfirmasi (`PATCH /auth/me`).
    pub pending_email: Option<String>,
    pub job_title: Option<String>,
    pub department: Option<String>,
    pub bio: Option<String>,
    pub avatar_object_key: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
}

pub const USER_COLUMNS: &str = "id, email, name, password_hash, role::text AS role, suspended_at, \
                                email_verified_at, pending_email, job_title, department, bio, avatar_object_key, created_at";

impl CurrentUser {
    pub fn from_row(row: &sqlx::postgres::PgRow) -> Result<CurrentUser, ApiError> {
        use sqlx::Row;
        let role: String = row.try_get("role")?;
        Ok(CurrentUser {
            id: row.try_get("id")?,
            email: row.try_get("email")?,
            name: row.try_get("name")?,
            password_hash: row.try_get("password_hash")?,
            role: Role::parse(&role).ok_or_else(|| ApiError::internal(format!("role tak dikenal: {role}")))?,
            suspended_at: row.try_get("suspended_at")?,
            email_verified_at: row.try_get("email_verified_at")?,
            pending_email: row.try_get("pending_email")?,
            job_title: row.try_get("job_title")?,
            department: row.try_get("department")?,
            bio: row.try_get("bio")?,
            avatar_object_key: row.try_get("avatar_object_key")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

/// Sumber data user; dipisah supaya urutan cek auth bisa diuji tanpa Postgres.
pub trait UserLookup {
    fn user_by_id(&self, id: Uuid) -> impl std::future::Future<Output = Result<Option<CurrentUser>, ApiError>> + Send;
}

impl UserLookup for PgPool {
    async fn user_by_id(&self, id: Uuid) -> Result<Option<CurrentUser>, ApiError> {
        let row = sqlx::query(&format!("SELECT {USER_COLUMNS} FROM users WHERE id = $1")).bind(id).fetch_optional(self).await?;
        row.as_ref().map(CurrentUser::from_row).transpose()
    }
}

fn forbidden(detail: &str) -> ApiError {
    ApiError::detail(StatusCode::FORBIDDEN, detail)
}

fn unauthorized(detail: &str) -> ApiError {
    ApiError::Detail { status: StatusCode::UNAUTHORIZED, detail: detail.into(), bearer_challenge: true }
}

/// Header `Authorization` pertama, di-decode latin-1 seperti Starlette.
fn authorization(headers: &HeaderMap) -> Option<String> {
    headers.get(header::AUTHORIZATION).map(|v| v.as_bytes().iter().map(|&b| b as char).collect())
}

/// `HTTPBearer()` FastAPI 0.115: `partition(" ")`; tanpa header/scheme/kredensial → 403 "Not
/// authenticated"; scheme bukan bearer (tak peka huruf) → 403 "Invalid authentication credentials".
pub fn bearer_token(headers: &HeaderMap) -> Result<String, ApiError> {
    let value = authorization(headers).unwrap_or_default();
    let (scheme, credentials) = value.split_once(' ').unwrap_or((&value, ""));
    if value.is_empty() || scheme.is_empty() || credentials.is_empty() {
        return Err(forbidden("Not authenticated"));
    }
    if scheme.to_lowercase() != "bearer" {
        return Err(forbidden("Invalid authentication credentials"));
    }
    Ok(credentials.to_string())
}

pub const INVALID_TOKEN: &str = "Token tidak valid atau sudah expired";

/// `get_current_user`: HTTPBearer lalu `_decode_user_token` (termasuk perbaikan klaim `purpose`
/// dan cek suspend di setiap request).
pub async fn bearer_user<L: UserLookup>(lookup: &L, secret: &str, headers: &HeaderMap, now: i64) -> Result<CurrentUser, ApiError> {
    let token = bearer_token(headers)?;
    token_user(lookup, secret, &token, now).await
}

/// `get_current_user_from_cookie`: cookie `access_token` (navigasi browser penuh tidak membawa
/// header Authorization). Tidak ada/kosong → 401 "Belum login" tanpa `WWW-Authenticate`.
pub async fn cookie_user<L: UserLookup>(lookup: &L, secret: &str, headers: &HeaderMap, now: i64) -> Result<CurrentUser, ApiError> {
    let token = super::cookies::get(headers, "access_token").filter(|t| !t.is_empty());
    let token = token.ok_or_else(|| ApiError::detail(StatusCode::UNAUTHORIZED, "Belum login"))?;
    token_user(lookup, secret, &token, now).await
}

/// `_decode_user_token(token, db)`.
async fn token_user<L: UserLookup>(lookup: &L, secret: &str, token: &str, now: i64) -> Result<CurrentUser, ApiError> {
    let claims = match decode_hs256(token, secret, now) {
        Ok(c) => c,
        Err(JwtError::Fatal) => return Err(ApiError::internal("klaim token tidak bisa dibaca")),
        Err(_) => return Err(unauthorized(INVALID_TOKEN)),
    };
    let id = access_subject(&claims).ok_or_else(|| unauthorized(INVALID_TOKEN))?;
    let user = lookup.user_by_id(id).await?.ok_or_else(|| unauthorized(INVALID_TOKEN))?;
    if user.suspended_at.is_some() {
        return Err(unauthorized("Akun ini disuspend"));
    }
    Ok(user)
}

pub fn require_admin(u: &CurrentUser) -> Result<(), ApiError> {
    match u.role {
        Role::Admin | Role::Superadmin => Ok(()),
        Role::User => Err(forbidden("Akses admin diperlukan")),
    }
}

pub fn require_superadmin(u: &CurrentUser) -> Result<(), ApiError> {
    match u.role {
        Role::Superadmin => Ok(()),
        _ => Err(forbidden("Akses superadmin diperlukan")),
    }
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::jwt::{access_token, password_reset_token};
    use http::HeaderValue;

    struct Mock(Option<CurrentUser>);

    impl UserLookup for Mock {
        async fn user_by_id(&self, id: Uuid) -> Result<Option<CurrentUser>, ApiError> {
            Ok(self.0.clone().filter(|u| u.id == id))
        }
    }

    fn user(id: Uuid, suspended: bool) -> CurrentUser {
        CurrentUser {
            id,
            email: "a@b.c".into(),
            name: "A".into(),
            password_hash: None,
            role: Role::User,
            suspended_at: suspended.then(Utc::now),
            email_verified_at: None,
            pending_email: None,
            job_title: None,
            department: None,
            bio: None,
            avatar_object_key: None,
            created_at: None,
        }
    }

    async fn status_detail(lookup: &Mock, auth: Option<&str>) -> (u16, String, bool) {
        let mut h = HeaderMap::new();
        if let Some(a) = auth {
            h.insert(header::AUTHORIZATION, HeaderValue::from_str(a).unwrap());
        }
        match bearer_user(lookup, "s", &h, now_secs()).await {
            Ok(_) => (200, String::new(), false),
            Err(ApiError::Detail { status, detail, bearer_challenge }) => (status.as_u16(), detail, bearer_challenge),
            Err(e) => panic!("{e:?}"),
        }
    }

    #[tokio::test]
    async fn bearer_matrix() {
        let id = Uuid::new_v4();
        let ok = access_token(id, "s", 10, now_secs());
        let db = Mock(Some(user(id, false)));
        let cases: Vec<(Option<String>, (u16, &str, bool))> = vec![
            (None, (403, "Not authenticated", false)),
            (Some("".into()), (403, "Not authenticated", false)),
            (Some("Bearer".into()), (403, "Not authenticated", false)),
            (Some("Bearer ".into()), (403, "Not authenticated", false)),
            (Some("Basic x".into()), (403, "Invalid authentication credentials", false)),
            (Some(format!("bearer {ok}")), (200, "", false)),
            (Some(format!("BEARER {ok}")), (200, "", false)),
            (Some(format!("Bearer  {ok}")), (401, INVALID_TOKEN, true)),
            (Some(format!("Bearer {ok}x")), (401, INVALID_TOKEN, true)),
            (Some(format!("Bearer {}", password_reset_token(id, "h", "s", 10, now_secs()))), (401, INVALID_TOKEN, true)),
            (Some(format!("Bearer {}", access_token(id, "s", -10, now_secs()))), (401, INVALID_TOKEN, true)),
            (Some(format!("Bearer {}", access_token(Uuid::new_v4(), "s", 10, now_secs()))), (401, INVALID_TOKEN, true)),
        ];
        for (auth, (status, detail, challenge)) in cases {
            assert_eq!(status_detail(&db, auth.as_deref()).await, (status, detail.to_string(), challenge), "{auth:?}");
        }
        let suspended = Mock(Some(user(id, true)));
        assert_eq!(status_detail(&suspended, Some(&format!("Bearer {ok}"))).await, (401, "Akun ini disuspend".into(), true));
    }

    #[test]
    fn roles() {
        let mut u = user(Uuid::new_v4(), false);
        assert!(require_admin(&u).is_err());
        u.role = Role::Admin;
        assert!(require_admin(&u).is_ok());
        assert!(require_superadmin(&u).is_err());
        assert!(Role::Superadmin.rank() > Role::Admin.rank() && Role::Admin.rank() > Role::User.rank());
    }
}
