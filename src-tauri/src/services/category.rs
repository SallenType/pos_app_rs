use crate::{
    error::{AppError, AppResult},
    models::category::{Category, CategoryPage, NewCategory, UpdateCategory},
    repositories::category as repo,
};
use uuid::Uuid;
fn valid(name: String) -> AppResult<String> {
    let n = name.trim().to_owned();
    if n.is_empty() || n.chars().count() > 120 {
        return Err(AppError::Validation(
            "Nama kategori wajib diisi (maksimal 120 karakter)".into(),
        ));
    }
    Ok(n)
}
pub async fn create(db: &sqlx::SqlitePool, input: NewCategory) -> AppResult<Category> {
    let input = NewCategory {
        name: valid(input.name)?,
    };
    let mut tx = db.begin().await?;
    let result = repo::create(&mut tx, &Uuid::new_v4().to_string(), &input).await?;
    tx.commit().await?;
    Ok(result)
}
pub async fn list(db: &sqlx::SqlitePool, include_inactive: bool) -> AppResult<Vec<Category>> {
    repo::list(db, include_inactive).await
}
pub async fn page(
    db: &sqlx::SqlitePool,
    search: Option<String>,
    status: Option<bool>,
    page: i64,
    limit: i64,
    sort: String,
    ascending: bool,
) -> AppResult<CategoryPage> {
    let (page, limit, offset) = pagination(page, limit)?;
    let sort = match sort.as_str() {
        "name" | "created_at" => sort.as_str(),
        _ => "name",
    };
    let (items, total) = repo::page(
        db,
        search.as_deref(),
        status,
        limit,
        offset,
        sort,
        ascending,
    )
    .await?;
    Ok(CategoryPage {
        items,
        page,
        limit,
        total,
    })
}
fn pagination(page: i64, limit: i64) -> AppResult<(i64, i64, i64)> {
    if page < 1 || !(1..=200).contains(&limit) {
        return Err(AppError::Validation("Pagination tidak valid".into()));
    }
    let offset = (page - 1)
        .checked_mul(limit)
        .ok_or_else(|| AppError::Validation("Pagination tidak valid".into()))?;
    Ok((page, limit, offset))
}
pub async fn get(db: &sqlx::SqlitePool, id: &str) -> AppResult<Category> {
    repo::get(db, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Kategori tidak ditemukan".into()))
}
pub async fn update(db: &sqlx::SqlitePool, id: &str, input: UpdateCategory) -> AppResult<Category> {
    let input = UpdateCategory {
        name: valid(input.name)?,
    };
    let mut tx = db.begin().await?;
    let result = repo::update(&mut tx, id, &input)
        .await?
        .ok_or_else(|| AppError::NotFound("Kategori tidak ditemukan atau sudah dihapus".into()))?;
    tx.commit().await?;
    Ok(result)
}
pub async fn delete(db: &sqlx::SqlitePool, id: &str) -> AppResult<()> {
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE transaction_sequence_lock SET value=value WHERE id=1")
        .execute(&mut *tx)
        .await?;
    let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM products WHERE category_id=?")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if used > 0 {
        return Err(AppError::Validation(
            "Kategori masih digunakan produk dan tidak dapat dihapus".into(),
        ));
    }
    if !repo::soft_delete(&mut tx, id).await? {
        return Err(AppError::NotFound("Kategori tidak ditemukan".into()));
    }
    tx.commit().await?;
    Ok(())
}
