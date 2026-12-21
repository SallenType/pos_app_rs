use crate::{
    error::{AppError, AppResult},
    models::product::{NewProduct, Product, StockMovement, UpdateProduct},
    state::AppState,
};
use tauri::State;
fn clean(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}
#[tauri::command]
/// Deprecated compatibility command. New callers should use query_products for paging/filtering.
pub async fn list_products(
    state: State<'_, AppState>,
    search: Option<String>,
) -> AppResult<Vec<Product>> {
    crate::repositories::product::list(&state.db, clean(search).as_deref(), None, false, 200, 0)
        .await
}
#[tauri::command]
pub async fn query_products(
    state: State<'_, AppState>,
    search: Option<String>,
    category_id: Option<String>,
    status: Option<bool>,
    page: Option<i64>,
    limit: Option<i64>,
    sort: Option<String>,
    ascending: Option<bool>,
    low_stock: Option<bool>,
) -> AppResult<crate::models::product::ProductPage> {
    crate::services::product::page(
        &state.db,
        clean(search),
        category_id,
        status,
        page.unwrap_or(1),
        limit.unwrap_or(50),
        sort.unwrap_or_else(|| "name".into()),
        ascending.unwrap_or(true),
        low_stock.unwrap_or(false),
    )
    .await
}
#[tauri::command]
pub async fn get_product_stock(state: State<'_, AppState>, id: String) -> AppResult<(i64, i64)> {
    crate::services::product::stock(&state.db, &id).await
}
#[tauri::command]
pub async fn low_stock_products(
    state: State<'_, AppState>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> AppResult<Vec<Product>> {
    crate::repositories::inventory::low_stock(
        &state.db,
        limit.unwrap_or(50).clamp(1, 200),
        offset.unwrap_or(0).max(0),
    )
    .await
}
#[tauri::command]
pub async fn create_product(state: State<'_, AppState>, input: NewProduct) -> AppResult<Product> {
    let input = NewProduct {
        sku: clean(input.sku),
        barcode: clean(input.barcode),
        ..input
    };
    crate::services::product::create(&state.db, input).await
}
#[tauri::command]
pub async fn get_product(state: State<'_, AppState>, id: String) -> AppResult<Product> {
    crate::repositories::product::get(&state.db, &id)
        .await?
        .ok_or_else(|| AppError::NotFound("Produk tidak ditemukan".into()))
}
#[tauri::command]
pub async fn update_product(
    state: State<'_, AppState>,
    id: String,
    input: UpdateProduct,
) -> AppResult<Product> {
    crate::services::product::update(&state.db, &id, input).await
}
#[tauri::command]
pub async fn adjust_stock(
    state: State<'_, AppState>,
    id: String,
    delta: i64,
    reason: String,
) -> AppResult<Product> {
    adjust_stock_inner(&state.db, &id, delta, reason, "stock_adjustment").await
}
#[tauri::command]
pub async fn stock_opname(
    state: State<'_, AppState>,
    product_id: String,
    physical_stock: i64,
    reason: String,
) -> AppResult<crate::models::product::StockOpnameResult> {
    crate::services::product::stock_opname(&state.db, &product_id, physical_stock, &reason).await
}
#[tauri::command]
pub async fn stock_in(
    state: State<'_, AppState>,
    id: String,
    quantity: i64,
    reason: String,
) -> AppResult<Product> {
    if quantity <= 0 {
        return Err(AppError::Validation("Jumlah harus lebih dari nol".into()));
    }
    adjust_stock_inner(&state.db, &id, quantity, reason, "stock_in").await
}
#[tauri::command]
pub async fn stock_out(
    state: State<'_, AppState>,
    id: String,
    quantity: i64,
    reason: String,
) -> AppResult<Product> {
    if quantity <= 0 {
        return Err(AppError::Validation("Jumlah harus lebih dari nol".into()));
    }
    let delta = quantity
        .checked_neg()
        .ok_or_else(|| AppError::Validation("Jumlah melebihi batas".into()))?;
    adjust_stock_inner(&state.db, &id, delta, reason, "stock_out").await
}
pub(crate) async fn adjust_stock_inner(
    db: &sqlx::SqlitePool,
    id: &str,
    delta: i64,
    reason: String,
    movement_type: &str,
) -> AppResult<Product> {
    let reason = reason.trim();
    if delta == 0 || reason.is_empty() || reason.chars().count() > 200 {
        return Err(AppError::Validation(
            "Jumlah atau alasan penyesuaian stok tidak valid".into(),
        ));
    }
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE transaction_sequence_lock SET value=value WHERE id=1")
        .execute(&mut *tx)
        .await?;
    crate::repositories::inventory::record_as(&mut tx, id, delta, reason, movement_type).await?;
    let p = crate::repositories::product::get_in_tx(&mut tx, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Produk tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(p)
}
#[tauri::command]
pub async fn inventory_history(
    state: State<'_, AppState>,
    product_id: String,
    limit: Option<i64>,
    offset: Option<i64>,
) -> AppResult<Vec<StockMovement>> {
    crate::repositories::inventory::history(
        &state.db,
        &product_id,
        limit.unwrap_or(50).clamp(1, 200),
        offset.unwrap_or(0).max(0),
    )
    .await
}
#[tauri::command]
pub async fn delete_product(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let mut tx = state.db.begin().await?;
    if !crate::repositories::product::soft_delete(&mut tx, &id).await? {
        return Err(AppError::NotFound("Produk tidak ditemukan".into()));
    }
    tx.commit().await?;
    Ok(())
}
