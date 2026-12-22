use crate::{
    error::{AppError, AppResult},
    models::store_settings::{StoreSettings, UpdateStoreSettings},
};
use sqlx::{Sqlite, SqlitePool, Transaction};

pub async fn get(pool: &SqlitePool) -> AppResult<StoreSettings> {
    sqlx::query_as("SELECT * FROM store_settings WHERE id = 1")
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Pengaturan toko tidak ditemukan".into()))
}

pub async fn update(
    tx: &mut Transaction<'_, Sqlite>,
    input: &UpdateStoreSettings,
) -> AppResult<StoreSettings> {
    sqlx::query_as(
        "UPDATE store_settings \
         SET store_name = ?, address = ?, phone = ?, tax_rate_bps = ?, service_rate_bps = ?, \
             paper_width_mm = ?, characters_per_line = ?, receipt_footer = ?, \
             is_configured = 1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
         WHERE id = 1 \
         RETURNING *",
    )
    .bind(&input.store_name)
    .bind(&input.address)
    .bind(&input.phone)
    .bind(input.tax_rate_bps)
    .bind(input.service_rate_bps)
    .bind(input.paper_width_mm)
    .bind(input.characters_per_line)
    .bind(&input.receipt_footer)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::NotFound("Pengaturan toko tidak ditemukan".into()))
}
