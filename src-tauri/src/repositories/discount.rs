use crate::{
    error::{AppError, AppResult},
    models::discount::{Discount, DiscountType, UpdateDiscount},
};
use sqlx::{Row, Sqlite, SqlitePool, Transaction, sqlite::SqliteRow};

fn row_to_discount(row: &SqliteRow) -> AppResult<Discount> {
    let type_str: String = row.try_get("discount_type")?;
    let discount_type = DiscountType::try_from(type_str.as_str())
        .map_err(|_| AppError::Validation("Jenis diskon pada database tidak valid".into()))?;
    Ok(Discount {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        discount_type,
        value: row.try_get("value")?,
        is_active: row.try_get::<i64, _>("is_active")? != 0,
        valid_from: row.try_get("valid_from")?,
        valid_until: row.try_get("valid_until")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

pub async fn list(pool: &SqlitePool, include_inactive: bool) -> AppResult<Vec<Discount>> {
    let rows = if include_inactive {
        sqlx::query("SELECT * FROM discounts ORDER BY is_active DESC, name ASC, id ASC")
            .fetch_all(pool)
            .await?
    } else {
        sqlx::query("SELECT * FROM discounts WHERE is_active = 1 ORDER BY name ASC, id ASC")
            .fetch_all(pool)
            .await?
    };
    rows.iter().map(row_to_discount).collect()
}

pub async fn list_selectable(pool: &SqlitePool, business_date: &str) -> AppResult<Vec<Discount>> {
    let rows = sqlx::query(
        "SELECT * FROM discounts \
         WHERE is_active = 1 \
           AND (valid_from IS NULL OR valid_from <= ?) \
           AND (valid_until IS NULL OR valid_until >= ?) \
         ORDER BY name ASC, id ASC",
    )
    .bind(business_date)
    .bind(business_date)
    .fetch_all(pool)
    .await?;
    rows.iter().map(row_to_discount).collect()
}

pub async fn get_by_id(pool: &SqlitePool, id: &str) -> AppResult<Option<Discount>> {
    let row = sqlx::query("SELECT * FROM discounts WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    row.as_ref().map(row_to_discount).transpose()
}

pub async fn insert(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    data: &UpdateDiscount,
    is_active: bool,
) -> AppResult<Discount> {
    let row = sqlx::query(
        "INSERT INTO discounts (id, name, discount_type, value, is_active, valid_from, valid_until) \
         VALUES (?, ?, ?, ?, ?, ?, ?) \
         RETURNING *",
    )
    .bind(id)
    .bind(&data.name)
    .bind(data.discount_type.as_str())
    .bind(data.value)
    .bind(i64::from(is_active))
    .bind(&data.valid_from)
    .bind(&data.valid_until)
    .fetch_one(&mut **tx)
    .await?;
    row_to_discount(&row)
}

pub async fn update(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    data: &UpdateDiscount,
) -> AppResult<Option<Discount>> {
    let row = sqlx::query(
        "UPDATE discounts \
         SET name = ?, discount_type = ?, value = ?, valid_from = ?, valid_until = ?, \
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
         WHERE id = ? \
         RETURNING *",
    )
    .bind(&data.name)
    .bind(data.discount_type.as_str())
    .bind(data.value)
    .bind(&data.valid_from)
    .bind(&data.valid_until)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    row.as_ref().map(row_to_discount).transpose()
}

pub async fn set_active(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    is_active: bool,
) -> AppResult<Option<Discount>> {
    let row = sqlx::query(
        "UPDATE discounts \
         SET is_active = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
         WHERE id = ? \
         RETURNING *",
    )
    .bind(i64::from(is_active))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    row.as_ref().map(row_to_discount).transpose()
}
