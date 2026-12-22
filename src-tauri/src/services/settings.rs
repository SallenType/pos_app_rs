use crate::{
    error::{AppError, AppResult},
    models::{
        discount::{Discount, DiscountType, NewDiscount, UpdateDiscount},
        store_settings::{StoreSettings, UpdateStoreSettings},
    },
    repositories::{discount as discount_repo, store_settings as settings_repo},
    services::transaction::validate_date,
    state::AppState,
};
use sqlx::SqlitePool;
use uuid::Uuid;

const MAX_MONEY: i64 = 9_000_000_000_000_000;
const MAX_BPS: i64 = 10_000;
const MAX_STORE_NAME_CHARS: usize = 100;
const MAX_ADDRESS_CHARS: usize = 200;
const MAX_PHONE_CHARS: usize = 40;
const MAX_FOOTER_CHARS: usize = 200;
const MAX_DISCOUNT_NAME_CHARS: usize = 100;

/// Guard otorisasi internal untuk perubahan pengaturan toko dan diskon master.
///
/// PERINGATAN: Pada V1 guard ini mengizinkan semua pemanggilan dan **BUKAN autentikasi nyata**.
/// Implementasi sesi PIN pemilik ditunda ke tahap Security Audit agar kontrak command tidak berubah.
pub fn authorize_owner_settings(_state: &AppState) -> AppResult<()> {
    Ok(())
}

pub async fn get_store_settings(pool: &SqlitePool) -> AppResult<StoreSettings> {
    settings_repo::get(pool).await
}

pub async fn update_store_settings(
    pool: &SqlitePool,
    input: UpdateStoreSettings,
) -> AppResult<StoreSettings> {
    let normalized = normalize_store_settings(input)?;
    let mut tx = pool.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let updated = settings_repo::update(&mut tx, &normalized).await?;
    tx.commit().await?;
    Ok(updated)
}

pub(crate) async fn update_store_settings_with_guard<F>(
    state: &AppState,
    input: UpdateStoreSettings,
    guard: F,
) -> AppResult<StoreSettings>
where
    F: FnOnce(&AppState) -> AppResult<()>,
{
    guard(state)?;
    update_store_settings(&state.db, input).await
}

pub async fn list_discounts(
    pool: &SqlitePool,
    include_inactive: bool,
) -> AppResult<Vec<Discount>> {
    discount_repo::list(pool, include_inactive).await
}

pub async fn create_discount(pool: &SqlitePool, input: NewDiscount) -> AppResult<Discount> {
    let is_active = input.is_active.unwrap_or(true);
    let data = normalize_discount(UpdateDiscount {
        name: input.name,
        discount_type: input.discount_type,
        value: input.value,
        valid_from: input.valid_from,
        valid_until: input.valid_until,
    })?;
    let id = Uuid::new_v4().to_string();
    let mut tx = pool.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let created = discount_repo::insert(&mut tx, &id, &data, is_active).await?;
    tx.commit().await?;
    Ok(created)
}

pub(crate) async fn create_discount_with_guard<F>(
    state: &AppState,
    input: NewDiscount,
    guard: F,
) -> AppResult<Discount>
where
    F: FnOnce(&AppState) -> AppResult<()>,
{
    guard(state)?;
    create_discount(&state.db, input).await
}

pub async fn update_discount(
    pool: &SqlitePool,
    id: &str,
    input: UpdateDiscount,
) -> AppResult<Discount> {
    let id = id.trim();
    if id.is_empty() {
        return Err(AppError::Validation("ID diskon tidak valid".into()));
    }
    let data = normalize_discount(input)?;
    let mut tx = pool.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let updated = discount_repo::update(&mut tx, id, &data)
        .await?
        .ok_or_else(|| AppError::NotFound("Diskon tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(updated)
}

pub(crate) async fn update_discount_with_guard<F>(
    state: &AppState,
    id: &str,
    input: UpdateDiscount,
    guard: F,
) -> AppResult<Discount>
where
    F: FnOnce(&AppState) -> AppResult<()>,
{
    guard(state)?;
    update_discount(&state.db, id, input).await
}

pub async fn set_discount_active(
    pool: &SqlitePool,
    id: &str,
    is_active: bool,
) -> AppResult<Discount> {
    let id = id.trim();
    if id.is_empty() {
        return Err(AppError::Validation("ID diskon tidak valid".into()));
    }
    let mut tx = pool.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let updated = discount_repo::set_active(&mut tx, id, is_active)
        .await?
        .ok_or_else(|| AppError::NotFound("Diskon tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(updated)
}

pub(crate) async fn set_discount_active_with_guard<F>(
    state: &AppState,
    id: &str,
    is_active: bool,
    guard: F,
) -> AppResult<Discount>
where
    F: FnOnce(&AppState) -> AppResult<()>,
{
    guard(state)?;
    set_discount_active(&state.db, id, is_active).await
}

async fn acquire_write_lock(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>) -> AppResult<()> {
    sqlx::query("UPDATE transaction_sequence_lock SET value = value WHERE id = 1")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn normalize_optional_text(
    value: Option<String>,
    max_chars: usize,
    field_label: &str,
) -> AppResult<Option<String>> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max_chars {
        return Err(AppError::Validation(format!(
            "{field_label} maksimal {max_chars} karakter"
        )));
    }
    Ok(Some(trimmed.to_owned()))
}

fn normalize_store_settings(input: UpdateStoreSettings) -> AppResult<UpdateStoreSettings> {
    let store_name = input.store_name.trim().to_owned();
    if store_name.is_empty() {
        return Err(AppError::Validation("Nama toko wajib diisi".into()));
    }
    if store_name.chars().count() > MAX_STORE_NAME_CHARS {
        return Err(AppError::Validation(format!(
            "Nama toko maksimal {MAX_STORE_NAME_CHARS} karakter"
        )));
    }
    let address = normalize_optional_text(input.address, MAX_ADDRESS_CHARS, "Alamat toko")?;
    let phone = normalize_optional_text(input.phone, MAX_PHONE_CHARS, "Nomor telepon toko")?;
    let receipt_footer =
        normalize_optional_text(input.receipt_footer, MAX_FOOTER_CHARS, "Footer struk")?;
    if !(0..=MAX_BPS).contains(&input.tax_rate_bps) {
        return Err(AppError::Validation(
            "Tarif pajak harus antara 0 dan 10000 basis points (0%–100%)".into(),
        ));
    }
    if !(0..=MAX_BPS).contains(&input.service_rate_bps) {
        return Err(AppError::Validation(
            "Tarif service charge harus antara 0 dan 10000 basis points (0%–100%)".into(),
        ));
    }
    if let Some(width) = input.paper_width_mm
        && width != 58
        && width != 80
    {
        return Err(AppError::Validation(
            "Lebar kertas hanya boleh 58 mm, 80 mm, atau kosong".into(),
        ));
    }
    if let Some(cpl) = input.characters_per_line
        && !(16..=80).contains(&cpl)
    {
        return Err(AppError::Validation(
            "Jumlah karakter per baris harus antara 16 dan 80 atau kosong".into(),
        ));
    }
    Ok(UpdateStoreSettings {
        store_name,
        address,
        phone,
        tax_rate_bps: input.tax_rate_bps,
        service_rate_bps: input.service_rate_bps,
        paper_width_mm: input.paper_width_mm,
        characters_per_line: input.characters_per_line,
        receipt_footer,
    })
}

fn normalize_discount(input: UpdateDiscount) -> AppResult<UpdateDiscount> {
    let name = input.name.trim().to_owned();
    if name.is_empty() {
        return Err(AppError::Validation("Nama diskon wajib diisi".into()));
    }
    if name.chars().count() > MAX_DISCOUNT_NAME_CHARS {
        return Err(AppError::Validation(format!(
            "Nama diskon maksimal {MAX_DISCOUNT_NAME_CHARS} karakter"
        )));
    }
    match input.discount_type {
        DiscountType::Fixed => {
            if !(0..=MAX_MONEY).contains(&input.value) {
                return Err(AppError::Validation(
                    "Nominal diskon harus antara 0 dan 9.000.000.000.000.000".into(),
                ));
            }
        }
        DiscountType::Percent => {
            if !(0..=MAX_BPS).contains(&input.value) {
                return Err(AppError::Validation(
                    "Persentase diskon harus antara 0 dan 10000 basis points (0%–100%)".into(),
                ));
            }
        }
    }
    let valid_from = input
        .valid_from
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let valid_until = input
        .valid_until
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    validate_date(valid_from.as_deref())?;
    validate_date(valid_until.as_deref())?;
    if let (Some(from), Some(until)) = (&valid_from, &valid_until)
        && from > until
    {
        return Err(AppError::Validation(
            "Tanggal mulai berlaku diskon tidak boleh melebihi tanggal berakhir".into(),
        ));
    }
    Ok(UpdateDiscount {
        name,
        discount_type: input.discount_type,
        value: input.value,
        valid_from,
        valid_until,
    })
}
