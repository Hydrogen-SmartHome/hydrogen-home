//! SQLite access. Small pool, WAL, tight cache settings to keep memory low.

use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use anyhow::Result;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;

pub type Db = SqlitePool;

fn base_options(opts: SqliteConnectOptions) -> SqliteConnectOptions {
    opts.foreign_keys(true)
        .busy_timeout(Duration::from_secs(5))
        // 1 MiB page cache per connection; no mmap so RSS reflects real use.
        .pragma("cache_size", "-1024")
        .pragma("mmap_size", "0")
        .pragma("temp_store", "memory")
        .statement_cache_capacity(48)
}

pub async fn open(path: &Path) -> Result<Db> {
    let opts = base_options(
        SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal),
    );
    let pool = SqlitePoolOptions::new()
        .max_connections(3)
        .min_connections(1)
        .idle_timeout(Some(Duration::from_secs(120)))
        .connect_with(opts)
        .await?;
    migrate(&pool).await?;
    Ok(pool)
}

/// In-memory database for tests. One connection, since each SQLite
/// in-memory connection is its own database.
pub async fn open_memory() -> Result<Db> {
    let opts = base_options(SqliteConnectOptions::from_str("sqlite::memory:")?);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .min_connections(1)
        .idle_timeout(None)
        .max_lifetime(None)
        .connect_with(opts)
        .await?;
    migrate(&pool).await?;
    Ok(pool)
}

async fn migrate(db: &Db) -> Result<()> {
    sqlx::migrate!("./migrations").run(db).await?;
    Ok(())
}

pub async fn kv_get<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(db: E, key: &str) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT value FROM kv WHERE key = ?").bind(key).fetch_optional(db).await?)
}

pub async fn kv_set<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(db: E, key: &str, value: &str) -> Result<()> {
    sqlx::query("INSERT INTO kv (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(key)
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn kv_get_json<T: serde::de::DeserializeOwned>(db: &Db, key: &str) -> Result<Option<T>> {
    match kv_get(db, key).await? {
        Some(s) => Ok(Some(serde_json::from_str(&s)?)),
        None => Ok(None),
    }
}

pub async fn kv_set_json<T: serde::Serialize>(db: &Db, key: &str, value: &T) -> Result<()> {
    kv_set(db, key, &serde_json::to_string(value)?).await
}
