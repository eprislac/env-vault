use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::{sqlite::SqliteConnectOptions, Pool, Sqlite};
use std::path::Path;

use crate::utils::get_data_dir;

pub type DbPool = Pool<Sqlite>;

pub async fn init_pool(db_path: &Path) -> Result<DbPool> {
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .create_if_missing(true);
    
    let pool = sqlx::sqlite::SqlitePool::connect_with(options).await?;
    Ok(pool)
}

pub async fn init_db(data_dir: &std::path::Path) -> Result<()> {
    let db_path = data_dir.join("secrets.db");
    
    // Create directory if it doesn't exist
    std::fs::create_dir_all(data_dir)?;
    
    // Create temporary database to initialize schema
    let pool = init_pool(&db_path).await?;
    
    // Create secrets table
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
    
    Ok(())
}

pub async fn ensure_db_initialized() -> Result<()> {
    let data_dir = get_data_dir();
    if !data_dir.exists() {
        init_db(&data_dir).await?;
    }
    Ok(())
}

pub async fn get_secret(name: &str) -> Result<Option<(Vec<u8>, Vec<u8>, Vec<u8>, DateTime<Utc>)>> {
    ensure_db_initialized().await?;
    
    let data_dir = get_data_dir();
    let db_path = data_dir.join("secrets.db");
    let pool = init_pool(&db_path).await?;
    
    let result = sqlx::query_as::<_, (Vec<u8>, Vec<u8>, Vec<u8>, DateTime<Utc>)>(
        "SELECT encrypted_data, iv, tag, created_at FROM secrets WHERE name = ?",
    )
    .bind(name)
    .fetch_optional(&pool)
    .await?;
    
    Ok(result)
}

pub async fn insert_secret(name: &str, encrypted_data: &[u8], iv: &[u8], tag: &[u8]) -> Result<()> {
    ensure_db_initialized().await?;
    
    let data_dir = get_data_dir();
    let db_path = data_dir.join("secrets.db");
    let pool = init_pool(&db_path).await?;
    
    sqlx::query(
        "INSERT INTO secrets (name, encrypted_data, iv, tag) VALUES (?, ?, ?, ?)",
    )
    .bind(name)
    .bind(encrypted_data)
    .bind(iv)
    .bind(tag)
    .execute(&pool)
    .await?;
    
    Ok(())
}

pub async fn delete_secret(name: &str) -> Result<bool> {
    ensure_db_initialized().await?;
    
    let data_dir = get_data_dir();
    let db_path = data_dir.join("secrets.db");
    let pool = init_pool(&db_path).await?;
    
    let result = sqlx::query("DELETE FROM secrets WHERE name = ?")
        .bind(name)
        .execute(&pool)
        .await?;
    
    Ok(result.rows_affected() > 0)
}

pub async fn list_secrets() -> Result<Vec<(String, DateTime<Utc>)>> {
    ensure_db_initialized().await?;
    
    let data_dir = get_data_dir();
    let db_path = data_dir.join("secrets.db");
    let pool = init_pool(&db_path).await?;
    
    let result = sqlx::query_as::<_, (String, DateTime<Utc>)>(
        "SELECT name, created_at FROM secrets ORDER BY created_at DESC",
    )
    .fetch_all(&pool)
    .await?;
    
    Ok(result)
}
