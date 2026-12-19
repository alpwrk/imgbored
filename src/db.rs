use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::Serialize;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    Row, SqlitePool,
};

use crate::config::Config;

#[derive(Clone, Debug, Serialize)]
pub struct ImageRow {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub thumb_width: u32,
    pub thumb_height: u32,
}

pub async fn connect(config: &Config) -> Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(config.data_dir.join("imgbored.db"))
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(5));

    SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await
        .context("opening sqlite database")
}

pub async fn migrate(pool: &SqlitePool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS images (
            id TEXT PRIMARY KEY,
            width INTEGER NOT NULL,
            height INTEGER NOT NULL,
            thumb_width INTEGER NOT NULL,
            thumb_height INTEGER NOT NULL,
            created_at INTEGER NOT NULL
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_images_created ON images(created_at DESC)")
        .execute(pool)
        .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        )",
    )
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn list_images(pool: &SqlitePool) -> Result<Vec<ImageRow>> {
    let rows = sqlx::query(
        "SELECT id, width, height, thumb_width, thumb_height
         FROM images
         ORDER BY created_at DESC, rowid DESC",
    )
    .fetch_all(pool)
    .await?;

    let mut images = Vec::with_capacity(rows.len());
    for row in rows {
        images.push(ImageRow {
            id: row.try_get("id")?,
            width: u32::try_from(row.try_get::<i64, _>("width")?).unwrap_or(0),
            height: u32::try_from(row.try_get::<i64, _>("height")?).unwrap_or(0),
            thumb_width: u32::try_from(row.try_get::<i64, _>("thumb_width")?).unwrap_or(0),
            thumb_height: u32::try_from(row.try_get::<i64, _>("thumb_height")?).unwrap_or(0),
        });
    }

    Ok(images)
}

pub async fn insert_image(pool: &SqlitePool, image: &ImageRow) -> Result<()> {
    let created_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    sqlx::query(
        "INSERT INTO images (id, width, height, thumb_width, thumb_height, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&image.id)
    .bind(image.width as i64)
    .bind(image.height as i64)
    .bind(image.thumb_width as i64)
    .bind(image.thumb_height as i64)
    .bind(created_at)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn delete_image(pool: &SqlitePool, id: &str) -> Result<bool> {
    let result = sqlx::query("DELETE FROM images WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;

    Ok(result.rows_affected() > 0)
}

pub async fn count_images(pool: &SqlitePool) -> Result<i64> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM images")
        .fetch_one(pool)
        .await?;
    Ok(count)
}

pub async fn is_seeded(pool: &SqlitePool) -> Result<bool> {
    let value: Option<String> =
        sqlx::query_scalar("SELECT value FROM meta WHERE key = 'demo_seeded'")
            .fetch_optional(pool)
            .await?;
    Ok(value.as_deref() == Some("1"))
}

pub async fn mark_seeded(pool: &SqlitePool) -> Result<()> {
    sqlx::query(
        "INSERT INTO meta (key, value) VALUES ('demo_seeded', '1')
         ON CONFLICT(key) DO UPDATE SET value = '1'",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_footer(pool: &SqlitePool) -> Result<String> {
    let value: Option<String> =
        sqlx::query_scalar("SELECT value FROM meta WHERE key = 'footer_text'")
            .fetch_optional(pool)
            .await?;
    Ok(value.unwrap_or_default())
}

pub async fn set_footer(pool: &SqlitePool, text: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO meta (key, value) VALUES ('footer_text', ?)
         ON CONFLICT(key) DO UPDATE SET value = ?",
    )
    .bind(text)
    .bind(text)
    .execute(pool)
    .await?;
    Ok(())
}
