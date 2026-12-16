//! Local users, argon2 password hashing, session cookies and long-lived API tokens.

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::{anyhow, bail, Result};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::Serialize;
use sqlx::Row;

use crate::db::Db;
use crate::util::{hex, now_ms, random_token, sha256};

pub const SESSION_COOKIE: &str = "h2_session";
pub const SESSION_TTL_MS: i64 = 30 * 24 * 3600 * 1000;
const CACHE_TTL_MS: i64 = 60_000;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub is_admin: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiToken {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

/// Argon2id with a modest memory cost (7 MiB, t=5): OWASP-recommended
/// parameters that don't spike RAM on a Pi Zero.
fn argon2() -> Argon2<'static> {
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(7 * 1024, 5, 1, None).expect("valid params"))
}

pub async fn hash_password(password: &str) -> Result<String> {
    let pw = password.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut salt = [0u8; 16];
        getrandom::getrandom(&mut salt)?;
        let salt = SaltString::encode_b64(&salt).map_err(|e| anyhow!("{e}"))?;
        Ok(argon2().hash_password(pw.as_bytes(), &salt).map_err(|e| anyhow!("{e}"))?.to_string())
    })
    .await?
}

pub async fn verify_password(password: &str, hash: &str) -> bool {
    let (pw, hash) = (password.to_owned(), hash.to_owned());
    tokio::task::spawn_blocking(move || {
        PasswordHash::new(&hash).map(|h| argon2().verify_password(pw.as_bytes(), &h).is_ok()).unwrap_or(false)
    })
    .await
    .unwrap_or(false)
}

pub fn validate_password(pw: &str) -> Result<()> {
    if pw.chars().count() < 8 {
        bail!("password must be at least 8 characters");
    }
    Ok(())
}

pub struct Auth {
    db: Db,
    /// token hash -> (user, session expiry, cached at)
    cache: Mutex<HashMap<Vec<u8>, (User, i64, i64)>>,
    /// Dummy hash so failed lookups take as long as real ones.
    dummy_hash: String,
}

impl Auth {
    pub async fn new(db: Db) -> Result<Self> {
        Ok(Self { db, cache: Mutex::new(HashMap::new()), dummy_hash: hash_password("not-a-real-password").await? })
    }

    pub async fn user_count(&self) -> Result<i64> {
        Ok(sqlx::query_scalar("SELECT count(*) FROM users").fetch_one(&self.db).await?)
    }

    pub async fn create_user(&self, username: &str, display_name: &str, password: &str, is_admin: bool) -> Result<User> {
        let username = username.trim();
        if username.is_empty() || username.len() > 64 {
            bail!("username must be 1-64 characters");
        }
        validate_password(password)?;
        let hash = hash_password(password).await?;
        let display = if display_name.trim().is_empty() { username } else { display_name.trim() };
        let id = sqlx::query("INSERT INTO users (username, display_name, password_hash, is_admin, created_at) VALUES (?, ?, ?, ?, ?)")
            .bind(username)
            .bind(display)
            .bind(&hash)
            .bind(is_admin)
            .bind(now_ms())
            .execute(&self.db)
            .await
            .map_err(|e| match e {
                sqlx::Error::Database(d) if d.is_unique_violation() => anyhow!("username already taken"),
                e => e.into(),
            })?
            .last_insert_rowid();
        Ok(User { id, username: username.to_string(), display_name: display.to_string(), is_admin })
    }

    pub async fn users(&self) -> Result<Vec<User>> {
        Ok(sqlx::query("SELECT id, username, display_name, is_admin FROM users ORDER BY id")
            .fetch_all(&self.db)
            .await?
            .into_iter()
            .map(|r| User { id: r.get(0), username: r.get(1), display_name: r.get(2), is_admin: r.get(3) })
            .collect())
    }

    async fn check_credentials(&self, username: &str, password: &str) -> Result<Option<User>> {
        let row = sqlx::query("SELECT id, username, display_name, is_admin, password_hash FROM users WHERE username = ?")
            .bind(username.trim())
            .fetch_optional(&self.db)
            .await?;
        match row {
            Some(r) => {
                let hash: String = r.get(4);
                if verify_password(password, &hash).await {
                    Ok(Some(User { id: r.get(0), username: r.get(1), display_name: r.get(2), is_admin: r.get(3) }))
                } else {
                    Ok(None)
                }
            }
            None => {
                verify_password(password, &self.dummy_hash).await;
                Ok(None)
            }
        }
    }

    /// Verify credentials and open a session. Returns the session token.
    pub async fn login(&self, username: &str, password: &str) -> Result<Option<(String, User)>> {
        let Some(user) = self.check_credentials(username, password).await? else { return Ok(None) };
        let token = self.create_session(user.id).await?;
        Ok(Some((token, user)))
    }

    pub async fn create_session(&self, user_id: i64) -> Result<String> {
        let token = random_token();
        let now = now_ms();
        sqlx::query("INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?, ?, ?, ?)")
            .bind(sha256(token.as_bytes()))
            .bind(user_id)
            .bind(now)
            .bind(now + SESSION_TTL_MS)
            .execute(&self.db)
            .await?;
        // Opportunistic cleanup of expired sessions.
        sqlx::query("DELETE FROM sessions WHERE expires_at < ?").bind(now).execute(&self.db).await?;
        Ok(token)
    }

    pub async fn logout(&self, token: &str) -> Result<()> {
        let h = sha256(token.as_bytes());
        self.cache.lock().unwrap().remove(&h);
        sqlx::query("DELETE FROM sessions WHERE token_hash = ?").bind(h).execute(&self.db).await?;
        Ok(())
    }

    /// Resolve a session cookie or API token to a user.
    pub async fn authenticate(&self, token: &str) -> Result<Option<User>> {
        let h = sha256(token.as_bytes());
        let now = now_ms();
        if let Some((u, exp, at)) = self.cache.lock().unwrap().get(&h) {
            if *exp > now && now - *at < CACHE_TTL_MS {
                return Ok(Some(u.clone()));
            }
        }
        let user_cols = "u.id, u.username, u.display_name, u.is_admin";
        let found = if token.starts_with("h2_") {
            let row = sqlx::query(&format!("SELECT {user_cols}, t.id FROM api_tokens t JOIN users u ON u.id = t.user_id WHERE t.token_hash = ?"))
                .bind(&h)
                .fetch_optional(&self.db)
                .await?;
            match row {
                Some(r) => {
                    let tid: i64 = r.get(4);
                    sqlx::query("UPDATE api_tokens SET last_used_at = ? WHERE id = ?").bind(now).bind(tid).execute(&self.db).await?;
                    Some((User { id: r.get(0), username: r.get(1), display_name: r.get(2), is_admin: r.get(3) }, i64::MAX))
                }
                None => None,
            }
        } else {
            sqlx::query(&format!(
                "SELECT {user_cols}, s.expires_at FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ? AND s.expires_at > ?"
            ))
            .bind(&h)
            .bind(now)
            .fetch_optional(&self.db)
            .await?
            .map(|r| (User { id: r.get(0), username: r.get(1), display_name: r.get(2), is_admin: r.get(3) }, r.get(4)))
        };
        let mut cache = self.cache.lock().unwrap();
        if cache.len() > 256 {
            cache.clear();
        }
        Ok(found.map(|(u, exp)| {
            cache.insert(h, (u.clone(), exp, now));
            u
        }))
    }

    pub async fn create_token(&self, user_id: i64, name: &str) -> Result<(ApiToken, String)> {
        if name.trim().is_empty() {
            bail!("token name must not be empty");
        }
        let token = format!("h2_{}", random_token());
        let now = now_ms();
        let id = sqlx::query("INSERT INTO api_tokens (user_id, name, token_hash, created_at) VALUES (?, ?, ?, ?)")
            .bind(user_id)
            .bind(name.trim())
            .bind(sha256(token.as_bytes()))
            .bind(now)
            .execute(&self.db)
            .await?
            .last_insert_rowid();
        Ok((ApiToken { id, name: name.trim().to_string(), created_at: now, last_used_at: None }, token))
    }

    pub async fn tokens(&self, user_id: i64) -> Result<Vec<ApiToken>> {
        Ok(sqlx::query("SELECT id, name, created_at, last_used_at FROM api_tokens WHERE user_id = ? ORDER BY id")
            .bind(user_id)
            .fetch_all(&self.db)
            .await?
            .into_iter()
            .map(|r| ApiToken { id: r.get(0), name: r.get(1), created_at: r.get(2), last_used_at: r.get(3) })
            .collect())
    }

    pub async fn delete_token(&self, user_id: i64, id: i64) -> Result<bool> {
        let n = sqlx::query("DELETE FROM api_tokens WHERE id = ? AND user_id = ?")
            .bind(id)
            .bind(user_id)
            .execute(&self.db)
            .await?
            .rows_affected();
        self.cache.lock().unwrap().clear();
        Ok(n > 0)
    }

    pub async fn change_password(&self, user_id: i64, current: &str, new: &str) -> Result<bool> {
        let hash: Option<String> =
            sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?").bind(user_id).fetch_optional(&self.db).await?;
        let Some(hash) = hash else { return Ok(false) };
        if !verify_password(current, &hash).await {
            return Ok(false);
        }
        validate_password(new)?;
        let new_hash = hash_password(new).await?;
        sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?").bind(new_hash).bind(user_id).execute(&self.db).await?;
        // Sign out every other session.
        sqlx::query("DELETE FROM sessions WHERE user_id = ?").bind(user_id).execute(&self.db).await?;
        self.cache.lock().unwrap().clear();
        Ok(true)
    }
}

/// Fingerprint of a token safe to log.
pub fn token_fingerprint(token: &str) -> String {
    hex(&sha256(token.as_bytes())[..4])
}

/// Simple fixed-window limiter for failed logins, keyed by client address.
pub struct LoginLimiter {
    window_ms: i64,
    max: u32,
    hits: Mutex<HashMap<String, (u32, i64)>>,
}

impl LoginLimiter {
    pub fn new(max: u32, window_ms: i64) -> Self {
        Self { window_ms, max, hits: Mutex::new(HashMap::new()) }
    }

    pub fn blocked(&self, key: &str) -> bool {
        let now = now_ms();
        let hits = self.hits.lock().unwrap();
        matches!(hits.get(key), Some((n, start)) if *n >= self.max && now - start < self.window_ms)
    }

    pub fn fail(&self, key: &str) {
        let now = now_ms();
        let mut hits = self.hits.lock().unwrap();
        hits.retain(|_, (_, start)| now - *start < self.window_ms);
        let e = hits.entry(key.to_string()).or_insert((0, now));
        e.0 += 1;
    }

    pub fn reset(&self, key: &str) {
        self.hits.lock().unwrap().remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn login_session_and_tokens() {
        let db = crate::db::open_memory().await.unwrap();
        let auth = Auth::new(db).await.unwrap();
        assert!(auth.create_user("ana", "", "short", true).await.is_err());
        let u = auth.create_user("ana", "Ana", "correct horse", true).await.unwrap();
        assert!(auth.create_user("ANA", "", "correct horse", false).await.is_err());

        assert!(auth.login("ana", "wrong password").await.unwrap().is_none());
        assert!(auth.login("nobody", "correct horse").await.unwrap().is_none());
        let (session, user) = auth.login("Ana", "correct horse").await.unwrap().unwrap();
        assert_eq!(user, u);
        assert_eq!(auth.authenticate(&session).await.unwrap(), Some(u.clone()));
        auth.logout(&session).await.unwrap();
        assert_eq!(auth.authenticate(&session).await.unwrap(), None);

        let (meta, token) = auth.create_token(u.id, "wall panel").await.unwrap();
        assert!(token.starts_with("h2_"));
        assert_eq!(auth.authenticate(&token).await.unwrap(), Some(u.clone()));
        assert!(auth.tokens(u.id).await.unwrap()[0].last_used_at.is_some());
        assert!(auth.delete_token(u.id, meta.id).await.unwrap());
        assert_eq!(auth.authenticate(&token).await.unwrap(), None);
    }

    #[tokio::test]
    async fn password_change_revokes_sessions() {
        let auth = Auth::new(crate::db::open_memory().await.unwrap()).await.unwrap();
        let u = auth.create_user("bo", "", "first password", false).await.unwrap();
        let (s, _) = auth.login("bo", "first password").await.unwrap().unwrap();
        assert!(!auth.change_password(u.id, "nope", "second password").await.unwrap());
        assert!(auth.change_password(u.id, "first password", "second password").await.unwrap());
        assert_eq!(auth.authenticate(&s).await.unwrap(), None);
        assert!(auth.login("bo", "second password").await.unwrap().is_some());
    }

    #[test]
    fn limiter_blocks_after_max() {
        let l = LoginLimiter::new(3, 60_000);
        for _ in 0..3 {
            assert!(!l.blocked("1.2.3.4"));
            l.fail("1.2.3.4");
        }
        assert!(l.blocked("1.2.3.4"));
        assert!(!l.blocked("5.6.7.8"));
        l.reset("1.2.3.4");
        assert!(!l.blocked("1.2.3.4"));
    }
}
