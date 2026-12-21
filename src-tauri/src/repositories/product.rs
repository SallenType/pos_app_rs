use crate::{
    error::AppResult,
    models::product::{NewProduct, Product, UpdateProduct},
};
use sqlx::{Sqlite, Transaction};

pub async fn create(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    input: &NewProduct,
    category_id: Option<&str>,
) -> AppResult<Product> {
    Ok(sqlx::query_as("INSERT INTO products(id,name,sku,barcode,price,cost,stock,category_id,low_stock_threshold) VALUES(?,?,?,?,?,?,?,?,?) RETURNING *").bind(id).bind(input.name.trim()).bind(input.sku.as_deref()).bind(input.barcode.as_deref()).bind(input.price).bind(input.cost.unwrap_or(0)).bind(0i64).bind(category_id).bind(input.low_stock_threshold.unwrap_or(5)).fetch_one(&mut **tx).await?)
}
pub async fn get(db: &sqlx::SqlitePool, id: &str) -> AppResult<Option<Product>> {
    Ok(sqlx::query_as("SELECT * FROM products WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?)
}
pub async fn get_in_tx(tx: &mut Transaction<'_, Sqlite>, id: &str) -> AppResult<Option<Product>> {
    Ok(sqlx::query_as("SELECT * FROM products WHERE id=?")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?)
}
pub async fn list(
    db: &sqlx::SqlitePool,
    search: Option<&str>,
    category: Option<&str>,
    include_inactive: bool,
    limit: i64,
    offset: i64,
) -> AppResult<Vec<Product>> {
    let s = search.map(|x| format!("%{x}%"));
    Ok(sqlx::query_as("SELECT * FROM products WHERE (? OR is_active=1) AND (? IS NULL OR category_id=?) AND (? IS NULL OR name LIKE ? OR sku LIKE ? OR barcode LIKE ?) ORDER BY name LIMIT ? OFFSET ?").bind(include_inactive).bind(category).bind(category).bind(&s).bind(&s).bind(&s).bind(&s).bind(limit).bind(offset).fetch_all(db).await?)
}
pub async fn page(
    db: &sqlx::SqlitePool,
    search: Option<&str>,
    category: Option<&str>,
    status: Option<bool>,
    limit: i64,
    offset: i64,
    sort: &str,
    ascending: bool,
    low_stock: bool,
) -> AppResult<(Vec<Product>, i64)> {
    let status = if low_stock && status.is_none() {
        Some(true)
    } else {
        status
    };
    let order = match sort {
        "price" => "price",
        "stock" => "stock",
        "created_at" => "created_at",
        "name" => "name",
        _ => "name",
    };
    let direction = if ascending { "ASC" } else { "DESC" };
    let sql = format!(
        "SELECT * FROM products WHERE (? IS NULL OR is_active=?) AND (? IS NULL OR category_id=?) AND (? IS NULL OR name LIKE ? OR sku LIKE ? OR barcode LIKE ?) AND (?=0 OR stock<=low_stock_threshold) ORDER BY {order} {direction} LIMIT ? OFFSET ?"
    );
    let s = search.map(|v| format!("%{v}%"));
    let items = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(status)
        .bind(status)
        .bind(category)
        .bind(category)
        .bind(&s)
        .bind(&s)
        .bind(&s)
        .bind(&s)
        .bind(low_stock)
        .bind(limit)
        .bind(offset)
        .fetch_all(db)
        .await?;
    let total:i64=sqlx::query_scalar("SELECT COUNT(*) FROM products WHERE (? IS NULL OR is_active=?) AND (? IS NULL OR category_id=?) AND (? IS NULL OR name LIKE ? OR sku LIKE ? OR barcode LIKE ?) AND (?=0 OR stock<=low_stock_threshold)").bind(status).bind(status).bind(category).bind(category).bind(&s).bind(&s).bind(&s).bind(&s).bind(low_stock).fetch_one(db).await?;
    Ok((items, total))
}
pub async fn stock(db: &sqlx::SqlitePool, id: &str) -> AppResult<Option<(i64, i64)>> {
    let r =
        sqlx::query_as("SELECT stock,low_stock_threshold FROM products WHERE id=? AND is_active=1")
            .bind(id)
            .fetch_optional(db)
            .await?;
    Ok(r)
}
pub async fn update(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    input: &UpdateProduct,
) -> AppResult<Option<Product>> {
    Ok(sqlx::query_as("UPDATE products SET name=?,sku=?,barcode=?,price=?,cost=?,category_id=?,low_stock_threshold=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND is_active=1 RETURNING *").bind(input.name.trim()).bind(input.sku.as_deref()).bind(input.barcode.as_deref()).bind(input.price).bind(input.cost).bind(&input.category_id).bind(input.low_stock_threshold).bind(id).fetch_optional(&mut **tx).await?)
}
pub async fn soft_delete(tx: &mut Transaction<'_, Sqlite>, id: &str) -> AppResult<bool> {
    let r=sqlx::query("UPDATE products SET is_active=0,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND is_active=1").bind(id).execute(&mut **tx).await?;
    Ok(r.rows_affected() == 1)
}
