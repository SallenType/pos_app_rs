use crate::{
    error::{AppError, AppResult},
    models::product::{NewProduct, Product, ProductPage},
    repositories::product,
};
use uuid::Uuid;
pub async fn create(db: &sqlx::SqlitePool, input: NewProduct) -> AppResult<Product> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(AppError::Validation(
            "Nama produk wajib diisi (maksimal 200 karakter)".into(),
        ));
    }
    if input.price < 0
        || input.price > 9_000_000_000_000_000
        || input.cost.unwrap_or(0) < 0
        || input.cost.unwrap_or(0) > 9_000_000_000_000_000
        || input.stock.unwrap_or(0) < 0
        || input.stock.unwrap_or(0) > 9_000_000_000_000_000
        || input.low_stock_threshold.unwrap_or(5) < 0
        || input.low_stock_threshold.unwrap_or(5) > 9_000_000_000_000_000
    {
        return Err(AppError::Validation(
            "Harga, modal, atau stok berada di luar batas".into(),
        ));
    }
    let mut tx = db.begin().await?;
    let category_id = input.category_id.as_deref();
    if let Some(id) = category_id {
        let active: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM categories WHERE id=? AND is_active=1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        if active == 0 {
            return Err(AppError::Validation(
                "Kategori tidak ditemukan atau sudah dihapus".into(),
            ));
        }
    }
    let initial_stock = input.stock.unwrap_or(0);
    let p = product::create(&mut tx, &Uuid::new_v4().to_string(), &input, category_id).await?;
    if initial_stock > 0 {
        crate::repositories::inventory::record_as(
            &mut tx,
            &p.id,
            initial_stock,
            "Stok awal",
            "opening_stock",
        )
        .await?;
    }
    let p = product::get_in_tx(&mut tx, &p.id)
        .await?
        .ok_or_else(|| AppError::NotFound("Produk tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(p)
}

pub async fn update(
    db: &sqlx::SqlitePool,
    id: &str,
    input: crate::models::product::UpdateProduct,
) -> AppResult<Product> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(AppError::Validation(
            "Nama produk wajib diisi (maksimal 200 karakter)".into(),
        ));
    }
    if input.price < 0
        || input.price > 9_000_000_000_000_000
        || input.cost < 0
        || input.cost > 9_000_000_000_000_000
        || input.low_stock_threshold < 0
        || input.low_stock_threshold > 9_000_000_000_000_000
    {
        return Err(AppError::Validation(
            "Harga atau modal berada di luar batas".into(),
        ));
    }
    let input = crate::models::product::UpdateProduct {
        name: name.into(),
        sku: input
            .sku
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty()),
        barcode: input
            .barcode
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty()),
        ..input
    };
    let mut tx = db.begin().await?;
    let p = product::update(&mut tx, id, &input)
        .await?
        .ok_or_else(|| AppError::NotFound("Produk tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(p)
}
pub async fn page(
    db: &sqlx::SqlitePool,
    search: Option<String>,
    category: Option<String>,
    status: Option<bool>,
    page: i64,
    limit: i64,
    sort: String,
    ascending: bool,
    low_stock: bool,
) -> AppResult<ProductPage> {
    if page < 1 || !(1..=200).contains(&limit) {
        return Err(AppError::Validation("Pagination tidak valid".into()));
    }
    let offset = (page - 1)
        .checked_mul(limit)
        .ok_or_else(|| AppError::Validation("Pagination tidak valid".into()))?;
    let sort = match sort.as_str() {
        "name" | "price" | "stock" | "created_at" => sort.as_str(),
        _ => "name",
    };
    let (items, total) = product::page(
        db,
        search.as_deref(),
        category.as_deref(),
        status,
        limit,
        offset,
        sort,
        ascending,
        low_stock,
    )
    .await?;
    Ok(ProductPage {
        items,
        page,
        limit,
        total,
    })
}
pub async fn stock(db: &sqlx::SqlitePool, id: &str) -> AppResult<(i64, i64)> {
    product::stock(db, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Produk tidak ditemukan atau tidak aktif".into()))
}

pub async fn stock_opname(
    db: &sqlx::SqlitePool,
    id: &str,
    physical_stock: i64,
    reason: &str,
) -> AppResult<crate::models::product::StockOpnameResult> {
    let reason = reason.trim();
    if physical_stock < 0 || physical_stock > 9_000_000_000_000_000 {
        return Err(AppError::Validation(
            "Stok fisik berada di luar batas".into(),
        ));
    }
    if reason.is_empty() || reason.chars().count() > 200 {
        return Err(AppError::Validation(
            "Alasan stock opname wajib diisi (maksimal 200 karakter)".into(),
        ));
    }
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE transaction_sequence_lock SET value=value WHERE id=1")
        .execute(&mut *tx)
        .await?;
    let before: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=? AND is_active=1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::NotFound("Produk tidak ditemukan atau tidak aktif".into()))?;
    let difference = physical_stock
        .checked_sub(before)
        .ok_or_else(|| AppError::Validation("Selisih stok berada di luar batas".into()))?;
    let movement = crate::repositories::inventory::record_with_physical(
        &mut tx,
        id,
        difference,
        reason,
        "stock_opname",
        Some(physical_stock),
    )
    .await?;
    tx.commit().await?;
    Ok(crate::models::product::StockOpnameResult {
        movement_id: movement.id,
        product_id: id.to_owned(),
        system_stock_before: before,
        physical_stock,
        difference,
        reason: reason.to_owned(),
        final_stock: movement.stock_after,
    })
}
