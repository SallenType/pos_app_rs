use crate::{
    error::AppResult,
    models::category::{Category, NewCategory, UpdateCategory},
};
use sqlx::{Sqlite, Transaction};

pub async fn create(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    input: &NewCategory,
) -> AppResult<Category> {
    Ok(
        sqlx::query_as("INSERT INTO categories (id,name,updated_at) VALUES (?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) RETURNING *")
            .bind(id)
            .bind(&input.name)
            .fetch_one(&mut **tx)
            .await?,
    )
}
pub async fn list(db: &sqlx::SqlitePool, include_inactive: bool) -> AppResult<Vec<Category>> {
    let query = if include_inactive {
        "SELECT * FROM categories ORDER BY name"
    } else {
        "SELECT * FROM categories WHERE is_active=1 ORDER BY name"
    };
    Ok(sqlx::query_as(query).fetch_all(db).await?)
}
pub async fn page(
    db: &sqlx::SqlitePool,
    search: Option<&str>,
    status: Option<bool>,
    limit: i64,
    offset: i64,
    sort: &str,
    ascending: bool,
) -> AppResult<(Vec<Category>, i64)> {
    let order = match sort {
        "created_at" => "created_at",
        "name" => "name",
        _ => "name",
    };
    let direction = if ascending { "ASC" } else { "DESC" };
    let sql = format!(
        "SELECT * FROM categories WHERE (? IS NULL OR is_active=?) AND (? IS NULL OR name LIKE ?) ORDER BY {order} {direction} LIMIT ? OFFSET ?"
    );
    let s = search.map(|v| format!("%{v}%"));
    let items = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(status)
        .bind(status)
        .bind(&s)
        .bind(&s)
        .bind(limit)
        .bind(offset)
        .fetch_all(db)
        .await?;
    let total:i64=sqlx::query_scalar("SELECT COUNT(*) FROM categories WHERE (? IS NULL OR is_active=?) AND (? IS NULL OR name LIKE ?)").bind(status).bind(status).bind(&s).bind(&s).fetch_one(db).await?;
    Ok((items, total))
}
pub async fn get(db: &sqlx::SqlitePool, id: &str) -> AppResult<Option<Category>> {
    Ok(sqlx::query_as("SELECT * FROM categories WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?)
}
pub async fn update(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    input: &UpdateCategory,
) -> AppResult<Option<Category>> {
    Ok(sqlx::query_as("UPDATE categories SET name=?, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND is_active=1 RETURNING *").bind(&input.name).bind(id).fetch_optional(&mut **tx).await?)
}
pub async fn soft_delete(tx: &mut Transaction<'_, Sqlite>, id: &str) -> AppResult<bool> {
    let r=sqlx::query("UPDATE categories SET is_active=0,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND is_active=1").bind(id).execute(&mut **tx).await?;
    Ok(r.rows_affected() == 1)
}
