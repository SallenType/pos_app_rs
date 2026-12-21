use crate::{
    error::{AppError, AppResult},
    models::dining_table::{DiningTable, DiningTablePage, NewDiningTable, UpdateDiningTable},
    repositories::dining_table as repo,
};
use uuid::Uuid;

fn valid_label(label: String) -> AppResult<String> {
    let label = label.trim().to_owned();
    if label.is_empty() || label.chars().count() > 80 {
        return Err(AppError::Validation(
            "Label meja wajib diisi dan maksimal 80 karakter".into(),
        ));
    }
    Ok(label)
}

async fn acquire_write_lock(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>) -> AppResult<()> {
    sqlx::query("UPDATE transaction_sequence_lock SET value=value WHERE id=1")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn create(db: &sqlx::SqlitePool, input: NewDiningTable) -> AppResult<DiningTable> {
    let label = valid_label(input.label)?;
    let mut tx = db.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let result = repo::create(&mut tx, &Uuid::new_v4().to_string(), &label).await;
    let table = match result {
        Ok(table) => table,
        Err(AppError::Conflict) => {
            return Err(AppError::Validation("Label meja sudah dipakai".into()));
        }
        Err(error) => return Err(error),
    };
    tx.commit().await?;
    Ok(table)
}

pub async fn get(db: &sqlx::SqlitePool, id: &str) -> AppResult<DiningTable> {
    repo::get(db, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Meja tidak ditemukan".into()))
}

pub async fn page(
    db: &sqlx::SqlitePool,
    search: Option<String>,
    status: Option<bool>,
    page: i64,
    limit: i64,
    sort: String,
    ascending: bool,
) -> AppResult<DiningTablePage> {
    let (page, limit, offset) = pagination(page, limit)?;
    let sort = match sort.as_str() {
        "label" | "created_at" => sort.as_str(),
        _ => "label",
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
    Ok(DiningTablePage {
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

pub async fn update(
    db: &sqlx::SqlitePool,
    id: &str,
    input: UpdateDiningTable,
) -> AppResult<DiningTable> {
    let label = valid_label(input.label)?;
    let mut tx = db.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let result = repo::update(&mut tx, id, &label).await;
    let table = match result {
        Ok(Some(table)) => table,
        Ok(None) => return Err(AppError::NotFound("Meja tidak ditemukan".into())),
        Err(AppError::Conflict) => {
            return Err(AppError::Validation("Label meja sudah dipakai".into()));
        }
        Err(error) => return Err(error),
    };
    tx.commit().await?;
    Ok(table)
}

pub async fn set_active(
    db: &sqlx::SqlitePool,
    id: &str,
    is_active: bool,
) -> AppResult<DiningTable> {
    let mut tx = db.begin().await?;
    acquire_write_lock(&mut tx).await?;
    if !is_active {
        match repo::has_open_order(&mut tx, id).await? {
            Some(true) => {
                return Err(AppError::Validation(
                    "Meja tidak dapat dinonaktifkan karena masih memiliki pesanan terbuka".into(),
                ));
            }
            Some(false) => {}
            None => return Err(AppError::NotFound("Meja tidak ditemukan".into())),
        }
    }
    let table = repo::set_active(&mut tx, id, is_active)
        .await?
        .ok_or_else(|| AppError::NotFound("Meja tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(table)
}
