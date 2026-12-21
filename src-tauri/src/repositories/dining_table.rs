use crate::{error::AppResult, models::dining_table::DiningTable};
use sqlx::{AssertSqlSafe, Sqlite, SqlitePool, Transaction};

const TABLE_SELECT: &str = "SELECT d.id,d.label,d.is_active,d.created_at,d.updated_at, \
    EXISTS(SELECT 1 FROM orders o WHERE o.dining_table_id=d.id \
      AND o.order_type='dine_in' AND o.status!='cancelled' AND o.closed_at IS NULL) AS has_open_order \
    FROM dining_tables d";

pub async fn create(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    label: &str,
) -> AppResult<DiningTable> {
    Ok(sqlx::query_as(
        "INSERT INTO dining_tables (id,label,updated_at) \
         VALUES (?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
         RETURNING id,label,is_active,created_at,updated_at,0 AS has_open_order",
    )
        .bind(id)
        .bind(label)
        .fetch_one(&mut **tx)
        .await?)
}

pub async fn get(db: &SqlitePool, id: &str) -> AppResult<Option<DiningTable>> {
    let sql = format!("{TABLE_SELECT} WHERE d.id=?");
    Ok(sqlx::query_as(AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(db)
        .await?)
}

pub async fn page(
    db: &SqlitePool,
    search: Option<&str>,
    status: Option<bool>,
    limit: i64,
    offset: i64,
    sort: &str,
    ascending: bool,
) -> AppResult<(Vec<DiningTable>, i64)> {
    let order = match sort {
        "created_at" => "d.created_at",
        _ => "d.label COLLATE NOCASE",
    };
    let direction = if ascending { "ASC" } else { "DESC" };
    let sql = format!(
        "{TABLE_SELECT} WHERE (? IS NULL OR d.is_active=?) \
         AND (? IS NULL OR d.label LIKE ?) ORDER BY {order} {direction} LIMIT ? OFFSET ?"
    );
    let pattern = search.map(|value| format!("%{value}%"));
    let items = sqlx::query_as(AssertSqlSafe(sql))
        .bind(status)
        .bind(status)
        .bind(&pattern)
        .bind(&pattern)
        .bind(limit)
        .bind(offset)
        .fetch_all(db)
        .await?;
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM dining_tables WHERE (? IS NULL OR is_active=?) \
         AND (? IS NULL OR label LIKE ?)",
    )
    .bind(status)
    .bind(status)
    .bind(&pattern)
    .bind(&pattern)
    .fetch_one(db)
    .await?;
    Ok((items, total))
}

pub async fn update(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    label: &str,
) -> AppResult<Option<DiningTable>> {
    Ok(sqlx::query_as(
        "UPDATE dining_tables SET label=?, \
         updated_at=CASE \
           WHEN strftime('%Y-%m-%dT%H:%M:%fZ','now') > updated_at \
             THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') \
           ELSE strftime('%Y-%m-%dT%H:%M:%fZ','now','+0.001 seconds') \
         END \
         WHERE id=? \
         RETURNING id,label,is_active,created_at,updated_at, \
           EXISTS(SELECT 1 FROM orders o WHERE o.dining_table_id=dining_tables.id \
             AND o.order_type='dine_in' AND o.status!='cancelled' AND o.closed_at IS NULL) AS has_open_order",
    )
    .bind(label)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?)
}

pub async fn has_open_order(tx: &mut Transaction<'_, Sqlite>, id: &str) -> AppResult<Option<bool>> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM orders o WHERE o.dining_table_id=d.id \
         AND o.order_type='dine_in' AND o.status!='cancelled' AND o.closed_at IS NULL) \
         FROM dining_tables d WHERE d.id=?",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?)
}

pub async fn set_active(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    is_active: bool,
) -> AppResult<Option<DiningTable>> {
    Ok(sqlx::query_as(
        "UPDATE dining_tables SET is_active=?, \
         updated_at=CASE \
           WHEN strftime('%Y-%m-%dT%H:%M:%fZ','now') > updated_at \
             THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') \
           ELSE strftime('%Y-%m-%dT%H:%M:%fZ','now','+0.001 seconds') \
         END \
         WHERE id=? RETURNING id,label,is_active,created_at,updated_at, \
           EXISTS(SELECT 1 FROM orders o WHERE o.dining_table_id=dining_tables.id \
             AND o.order_type='dine_in' AND o.status!='cancelled' AND o.closed_at IS NULL) AS has_open_order",
    )
    .bind(is_active)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?)
}
