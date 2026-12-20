use tauri::State;
use uuid::Uuid;

use crate::{
    error::{AppError, AppResult},
    models::product::{NewProduct, Product},
    state::AppState,
};

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[tauri::command]
pub async fn list_products(
    state: State<'_, AppState>,
    search: Option<String>,
) -> AppResult<Vec<Product>> {
    let rows = match clean(search) {
        Some(keyword) => {
            let like = format!("%{}%", keyword);
            sqlx::query_as::<_, Product>(
                "SELECT * FROM products
                 WHERE is_active = 1
                   AND (name LIKE ?1 OR sku LIKE ?1 OR barcode LIKE ?1)
                 ORDER BY name
                 LIMIT 200",
            )
            .bind(like)
            .fetch_all(&state.db)
            .await?
        }
        None => {
            sqlx::query_as::<_, Product>(
                "SELECT * FROM products WHERE is_active = 1 ORDER BY name LIMIT 200",
            )
            .fetch_all(&state.db)
            .await?
        }
    };

    Ok(rows)
}

#[tauri::command]
pub async fn create_product(
    state: State<'_, AppState>,
    input: NewProduct,
) -> AppResult<Product> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::Validation("Nama produk wajib diisi".into()));
    }
    if input.price < 0 {
        return Err(AppError::Validation("Harga tidak boleh negatif".into()));
    }

    let product = sqlx::query_as::<_, Product>(
        "INSERT INTO products (id, name, sku, barcode, price, cost, stock)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         RETURNING *",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(name)
    .bind(clean(input.sku))
    .bind(clean(input.barcode))
    .bind(input.price)
    .bind(input.cost.unwrap_or(0))
    .bind(input.stock.unwrap_or(0))
    .fetch_one(&state.db)
    .await?;

    Ok(product)
}

// Soft delete: data tetap ada supaya riwayat transaksi tidak rusak
#[tauri::command]
pub async fn delete_product(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let result = sqlx::query(
        "UPDATE products
         SET is_active = 0, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?",
    )
    .bind(id)
    .execute(&state.db)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Produk tidak ditemukan".into()));
    }

    Ok(())
}