use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use chrono::Utc;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Pool, Sqlite};

use crate::models::{Product, ProductSeed, SearchSpec, TaskRow, TaskStep};

pub type Db = Pool<Sqlite>;

pub async fn init(path: &Path) -> Result<Db> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(5))
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await?;

    let migrator = sqlx::migrate!("./migrations");
    repair_migration_checksums(&pool, &migrator).await?;
    migrator.run(&pool).await?;

    // 应用重启后，把上次中断的未完成任务标记为失败，避免 UI 卡在“运行中”。
    sqlx::query(
        "UPDATE tasks SET status = 'failed', error = '应用重启，任务中断', finished_at = ? \
         WHERE status IN ('queued', 'running', 'waiting_human')",
    )
    .bind(now())
    .execute(&pool)
    .await?;

    Ok(pool)
}

/// 不同构建环境的换行符差异会改变 SQLx 迁移文件的校验和。
/// 迁移已成功应用时，把旧校验和更新为当前构建的值，避免升级后无法启动。
async fn repair_migration_checksums(
    db: &Db,
    migrator: &sqlx::migrate::Migrator,
) -> Result<()> {
    let exists: Option<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'",
    )
    .fetch_optional(db)
    .await?;
    if exists.is_none() {
        return Ok(());
    }

    for migration in migrator.iter() {
        let stored: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT checksum FROM _sqlx_migrations WHERE version = ? AND success = 1",
        )
        .bind(migration.version)
        .fetch_optional(db)
        .await?;

        if let Some(stored) = stored {
            if stored != migration.checksum.as_ref() {
                sqlx::query("UPDATE _sqlx_migrations SET checksum = ? WHERE version = ?")
                    .bind(migration.checksum.as_ref())
                    .bind(migration.version)
                    .execute(db)
                    .await?;
            }
        }
    }

    Ok(())
}

pub fn now() -> String {
    Utc::now().to_rfc3339()
}

pub async fn list_tasks(db: &Db) -> Result<Vec<TaskRow>> {
    let rows = sqlx::query_as::<_, TaskRow>(
        "SELECT id, site, query, status, progress, total, error, created_at, finished_at \
         FROM tasks ORDER BY created_at DESC LIMIT 50",
    )
    .fetch_all(db)
    .await?;
    Ok(rows)
}

pub async fn get_task(db: &Db, id: &str) -> Result<TaskRow> {
    let task = sqlx::query_as::<_, TaskRow>(
        "SELECT id, site, query, status, progress, total, error, created_at, finished_at \
         FROM tasks WHERE id = ?",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    Ok(task)
}

pub async fn get_task_spec(db: &Db, id: &str) -> Result<SearchSpec> {
    let spec_json: String = sqlx::query_scalar("SELECT spec_json FROM tasks WHERE id = ?")
        .bind(id)
        .fetch_one(db)
        .await?;
    Ok(serde_json::from_str(&spec_json)?)
}

pub async fn update_task_spec(db: &Db, id: &str, spec: &SearchSpec) -> Result<()> {
    let spec_json = serde_json::to_string(spec)?;
    sqlx::query("UPDATE tasks SET spec_json = ? WHERE id = ?")
        .bind(spec_json)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn insert_task(
    db: &Db,
    id: &str,
    spec: &SearchSpec,
    query: &str,
    total: i64,
) -> Result<TaskRow> {
    let spec_json = serde_json::to_string(spec)?;
    let task = sqlx::query_as::<_, TaskRow>(
        "INSERT INTO tasks (id, site, query, spec_json, status, progress, total, created_at) \
         VALUES (?, ?, ?, ?, 'queued', 0, ?, ?) \
         RETURNING id, site, query, status, progress, total, error, created_at, finished_at",
    )
    .bind(id)
    .bind(&spec.site)
    .bind(query)
    .bind(spec_json)
    .bind(total)
    .bind(now())
    .fetch_one(db)
    .await?;
    Ok(task)
}

pub async fn set_task_status(
    db: &Db,
    id: &str,
    status: &str,
    error: Option<&str>,
) -> Result<()> {
    let terminal = matches!(status, "done" | "failed" | "cancelled");
    if status == "running" {
        sqlx::query(
            "UPDATE tasks SET status = ?, error = NULL, \
             started_at = COALESCE(started_at, ?) WHERE id = ?",
        )
        .bind(status)
        .bind(now())
        .bind(id)
        .execute(db)
        .await?;
    } else if terminal {
        sqlx::query("UPDATE tasks SET status = ?, error = ?, finished_at = ? WHERE id = ?")
            .bind(status)
            .bind(error)
            .bind(now())
            .bind(id)
            .execute(db)
            .await?;
    } else {
        sqlx::query("UPDATE tasks SET status = ?, error = ? WHERE id = ?")
            .bind(status)
            .bind(error)
            .bind(id)
            .execute(db)
            .await?;
    }
    Ok(())
}

pub async fn update_task_progress(db: &Db, id: &str, progress: i64, total: i64) -> Result<()> {
    sqlx::query("UPDATE tasks SET progress = ?, total = ? WHERE id = ?")
        .bind(progress)
        .bind(total)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn insert_step(
    db: &Db,
    task_id: &str,
    seq: i64,
    kind: &str,
    status: &str,
    message: &str,
) -> Result<TaskStep> {
    let step = sqlx::query_as::<_, TaskStep>(
        "INSERT INTO task_steps (task_id, seq, kind, status, message, created_at) \
         VALUES (?, ?, ?, ?, ?, ?) \
         RETURNING id, task_id, seq, kind, status, message, screenshot_path, created_at",
    )
    .bind(task_id)
    .bind(seq)
    .bind(kind)
    .bind(status)
    .bind(message)
    .bind(now())
    .fetch_one(db)
    .await?;
    Ok(step)
}

pub async fn update_step_status(db: &Db, id: i64, status: &str) -> Result<()> {
    sqlx::query("UPDATE task_steps SET status = ? WHERE id = ?")
        .bind(status)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn insert_product(db: &Db, task_id: &str, seed: &ProductSeed) -> Result<Product> {
    let product = sqlx::query_as::<_, Product>(
        "INSERT INTO products \
         (task_id, site_item_id, title, price, sales, rating, shop_name, item_url, image_url, sponsored, ai_score, ai_reason, rank_no) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         RETURNING id, task_id, site_item_id, title, price, sales, rating, shop_name, item_url, image_url, sponsored, ai_score, ai_reason, rank_no",
    )
    .bind(task_id)
    .bind(&seed.site_item_id)
    .bind(&seed.title)
    .bind(seed.price)
    .bind(seed.sales)
    .bind(seed.rating)
    .bind(seed.shop_name.as_deref())
    .bind(&seed.item_url)
    .bind(seed.image_url.as_deref())
    .bind(seed.sponsored)
    .bind(seed.ai_score)
    .bind(seed.ai_reason.as_deref())
    .bind(seed.rank_no)
    .fetch_one(db)
    .await?;
    Ok(product)
}

pub async fn get_product(db: &Db, id: i64) -> Result<Product> {
    let product = sqlx::query_as::<_, Product>(
        "SELECT id, task_id, site_item_id, title, price, sales, rating, shop_name, item_url, image_url, sponsored, ai_score, ai_reason, rank_no \
         FROM products WHERE id = ?",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    Ok(product)
}

pub async fn update_product_price(
    db: &Db,
    id: i64,
    price: f64,
    ai_reason: &str,
) -> Result<Product> {
    let product = sqlx::query_as::<_, Product>(
        "UPDATE products SET price = ?, ai_reason = ? WHERE id = ? \
         RETURNING id, task_id, site_item_id, title, price, sales, rating, shop_name, item_url, image_url, sponsored, ai_score, ai_reason, rank_no",
    )
    .bind(price)
    .bind(ai_reason)
    .bind(id)
    .fetch_one(db)
    .await?;
    Ok(product)
}

pub async fn list_steps(db: &Db, task_id: &str) -> Result<Vec<TaskStep>> {
    let rows = sqlx::query_as::<_, TaskStep>(
        "SELECT id, task_id, seq, kind, status, message, screenshot_path, created_at \
         FROM task_steps WHERE task_id = ? ORDER BY seq ASC",
    )
    .bind(task_id)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

pub async fn get_setting(db: &Db, key: &str) -> Result<Option<String>> {
    let value = sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(db)
        .await?;
    Ok(value)
}

pub async fn set_setting(db: &Db, key: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn update_step_message(db: &Db, id: i64, message: &str) -> Result<()> {
    sqlx::query("UPDATE task_steps SET message = ? WHERE id = ?")
        .bind(message)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn list_products(db: &Db, task_id: &str) -> Result<Vec<Product>> {
    let rows = sqlx::query_as::<_, Product>(
        "SELECT id, task_id, site_item_id, title, price, sales, rating, shop_name, item_url, image_url, sponsored, ai_score, ai_reason, rank_no \
         FROM products WHERE task_id = ? \
         ORDER BY COALESCE(rank_no, 999999) ASC, COALESCE(ai_score, 0) DESC",
    )
    .bind(task_id)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::repair_migration_checksums;
    use sqlx::sqlite::SqlitePoolOptions;

    #[tokio::test]
    async fn repairs_changed_migration_checksum() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let migrator = sqlx::migrate!("./migrations");
        migrator.run(&pool).await.unwrap();

        sqlx::query("UPDATE _sqlx_migrations SET checksum = ? WHERE version = 1")
            .bind(vec![0u8; 48])
            .execute(&pool)
            .await
            .unwrap();

        repair_migration_checksums(&pool, &migrator).await.unwrap();

        let stored: Vec<u8> =
            sqlx::query_scalar("SELECT checksum FROM _sqlx_migrations WHERE version = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        let expected = migrator.iter().next().unwrap().checksum.to_vec();
        assert_eq!(stored, expected);
    }
}
