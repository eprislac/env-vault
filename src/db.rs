use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::{sqlite::SqliteConnectOptions, Pool, Sqlite};
use std::path::{Path, PathBuf};
use tracing::{debug, error, info};

use crate::utils::get_data_dir;

pub type DbPool = Pool<Sqlite>;

// Thread-local override for test database path
thread_local! {
    static TEST_DB_PATH_OVERRIDE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Set the test database path override (for test isolation)
#[cfg(test)]
pub fn set_test_db_path(path: Option<PathBuf>) {
    TEST_DB_PATH_OVERRIDE.with(|override_path| {
        *override_path.borrow_mut() = path;
    });
}

/// Get the actual database path, respecting test overrides
fn get_db_path() -> PathBuf {
    // Check for test override first
    #[cfg(test)]
    {
        if let Some(path) =
            TEST_DB_PATH_OVERRIDE.with(|override_path| override_path.borrow().clone())
        {
            return path;
        }
    }

    // Fall back to default location
    let data_dir = get_data_dir();
    data_dir.join("secrets.db")
}

pub async fn init_pool(db_path: &Path) -> Result<DbPool> {
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .create_if_missing(true);

    let pool = sqlx::sqlite::SqlitePool::connect_with(options).await?;
    Ok(pool)
}

pub async fn ensure_db_initialized() -> Result<()> {
    let db_path = get_db_path();

    // Create the parent directory and schema on every invocation. This
    // initializes existing databases that may have a file but no schema.
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    // Initialize schema
    let pool = init_pool(&db_path).await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS secrets (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT UNIQUE NOT NULL,
            encrypted_data BLOB NOT NULL,
            iv BLOB NOT NULL,
            tag BLOB NOT NULL,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        )
        "#,
    )
    .execute(&pool)
    .await?;

    info!("Database initialized successfully at {}", db_path.display());
    Ok(())
}

pub async fn get_secret(name: &str) -> Result<Option<(Vec<u8>, Vec<u8>, Vec<u8>, DateTime<Utc>)>> {
    ensure_db_initialized().await?;

    let db_path = get_db_path();
    let pool = init_pool(&db_path).await?;

    debug!("Retrieving secret");
    let result = sqlx::query_as::<_, (Vec<u8>, Vec<u8>, Vec<u8>, DateTime<Utc>)>(
        "SELECT encrypted_data, iv, tag, created_at FROM secrets WHERE name = ?",
    )
    .bind(name)
    .fetch_optional(&pool)
    .await?;

    match &result {
        Some(_) => debug!("Secret found"),
        None => debug!("Secret not found"),
    }

    Ok(result)
}

pub async fn insert_secret(name: &str, encrypted_data: &[u8], iv: &[u8], tag: &[u8]) -> Result<()> {
    ensure_db_initialized().await?;

    let db_path = get_db_path();
    let pool = init_pool(&db_path).await?;

    debug!(
        "Inserting secret ({} bytes encrypted)",
        encrypted_data.len(),
    );
    sqlx::query("INSERT INTO secrets (name, encrypted_data, iv, tag) VALUES (?, ?, ?, ?)")
        .bind(name)
        .bind(encrypted_data)
        .bind(iv)
        .bind(tag)
        .execute(&pool)
        .await
        .map_err(|e| {
            error!("Failed to insert secret: {}", e);
            anyhow::anyhow!("Failed to insert secret: {}", e)
        })?;

    info!("Successfully inserted secret");
    Ok(())
}

pub async fn rotate_secret(
    name: &str,
    encrypted_data: &[u8],
    iv: &[u8],
    tag: &[u8],
) -> Result<bool> {
    ensure_db_initialized().await?;

    let db_path = get_db_path();
    let pool = init_pool(&db_path).await?;
    let mut transaction = pool.begin().await?;

    let deleted = sqlx::query("DELETE FROM secrets WHERE name = ?")
        .bind(name)
        .execute(&mut *transaction)
        .await?;
    if deleted.rows_affected() == 0 {
        transaction.rollback().await?;
        return Ok(false);
    }

    sqlx::query("INSERT INTO secrets (name, encrypted_data, iv, tag) VALUES (?, ?, ?, ?)")
        .bind(name)
        .bind(encrypted_data)
        .bind(iv)
        .bind(tag)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;

    Ok(true)
}

pub async fn delete_secret(name: &str) -> Result<bool> {
    ensure_db_initialized().await?;

    let db_path = get_db_path();
    let pool = init_pool(&db_path).await?;

    let result = sqlx::query("DELETE FROM secrets WHERE name = ?")
        .bind(name)
        .execute(&pool)
        .await?;

    Ok(result.rows_affected() > 0)
}

pub async fn list_secrets() -> Result<Vec<(String, DateTime<Utc>)>> {
    ensure_db_initialized().await?;

    let db_path = get_db_path();
    let pool = init_pool(&db_path).await?;

    let result = sqlx::query_as::<_, (String, DateTime<Utc>)>(
        "SELECT name, created_at FROM secrets ORDER BY created_at DESC",
    )
    .fetch_all(&pool)
    .await?;

    Ok(result)
}
