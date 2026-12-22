use crate::{error::AppResult, models::product::StockMovement};
use sqlx::{Sqlite, Transaction};
use uuid::Uuid;
pub async fn record_as(
    tx: &mut Transaction<'_, Sqlite>,
    product_id: &str,
    delta: i64,
    reason: &str,
    movement_type: &str,
) -> AppResult<StockMovement> {
    record_with_physical(tx, product_id, delta, reason, movement_type, None).await
}

pub async fn record_with_physical(
    tx: &mut Transaction<'_, Sqlite>,
    product_id: &str,
    delta: i64,
    reason: &str,
    movement_type: &str,
    physical_stock: Option<i64>,
) -> AppResult<StockMovement> {
    let before: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=? AND is_active=1")
        .bind(product_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| {
            crate::error::AppError::NotFound("Produk tidak ditemukan atau tidak aktif".into())
        })?;
    let after = before
        .checked_add(delta)
        .filter(|v| *v >= 0 && *v <= 9_000_000_000_000_000)
        .ok_or_else(|| {
            crate::error::AppError::Validation("Perubahan stok berada di luar batas".into())
        })?;
    Ok(sqlx::query_as("INSERT INTO inventory_movements(id,product_id,quantity_delta,reason,movement_type,stock_before,stock_after,physical_stock) VALUES(?,?,?,?,?,?,?,?) RETURNING *").bind(Uuid::new_v4().to_string()).bind(product_id).bind(delta).bind(reason.trim()).bind(movement_type).bind(before).bind(after).bind(physical_stock).fetch_one(&mut **tx).await?)
}
pub async fn record_sale(
    tx: &mut Transaction<'_, Sqlite>,
    product_id: &str,
    delta: i64,
    reason: &str,
    transaction_id: &str,
) -> AppResult<StockMovement> {
    let before: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=? AND is_active=1")
        .bind(product_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| {
            crate::error::AppError::NotFound("Produk tidak ditemukan atau tidak aktif".into())
        })?;
    let after = before
        .checked_add(delta)
        .filter(|v| *v >= 0 && *v <= 9_000_000_000_000_000)
        .ok_or_else(|| {
            crate::error::AppError::Validation("Perubahan stok berada di luar batas".into())
        })?;
    Ok(sqlx::query_as(
        "INSERT INTO inventory_movements(id,product_id,quantity_delta,reason,movement_type,stock_before,stock_after,physical_stock,transaction_id) VALUES(?,?,?,?,?,?,?,NULL,?) RETURNING *",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(product_id)
    .bind(delta)
    .bind(reason.trim())
    .bind("sale")
    .bind(before)
    .bind(after)
    .bind(transaction_id)
    .fetch_one(&mut **tx)
    .await?)
}

pub async fn history(
    db: &sqlx::SqlitePool,
    product_id: &str,
    limit: i64,
    offset: i64,
) -> AppResult<Vec<StockMovement>> {
    Ok(sqlx::query_as("SELECT * FROM inventory_movements WHERE product_id=? ORDER BY created_at DESC,rowid DESC LIMIT ? OFFSET ?").bind(product_id).bind(limit).bind(offset).fetch_all(db).await?)
}
pub async fn low_stock(
    db: &sqlx::SqlitePool,
    limit: i64,
    offset: i64,
) -> AppResult<Vec<crate::models::product::Product>> {
    Ok(sqlx::query_as("SELECT * FROM products WHERE is_active=1 AND stock<=low_stock_threshold ORDER BY stock ASC,name ASC LIMIT ? OFFSET ?").bind(limit).bind(offset).fetch_all(db).await?)
}
