use crate::{
    error::{AppError, AppResult},
    models::{discount::Discount, payment::OrderPaymentPreview},
    repositories::{discount as discount_repo, store_settings as settings_repo},
    services::{
        date::validate_date,
        payment_calc::{DiscountInput, MAX_MONEY, calculate_order_totals},
    },
};
use sqlx::{Row, SqlitePool};

pub async fn list_selectable_discounts(
    pool: &SqlitePool,
    business_date: &str,
) -> AppResult<Vec<Discount>> {
    validate_date(Some(business_date))?;
    discount_repo::list_selectable(pool, business_date).await
}

/// Preview tagihan order (baca-saja, tanpa lock tulis dan tanpa menulis ke database).
/// Tidak menolak jika toko belum dikonfigurasi; cukup melaporkan `is_store_configured`.
pub async fn preview_order_payment(
    pool: &SqlitePool,
    order_id: &str,
    discount_id: Option<String>,
    business_date: &str,
) -> AppResult<OrderPaymentPreview> {
    let order_id = order_id.trim();
    if order_id.is_empty() {
        return Err(AppError::Validation("ID order tidak valid".into()));
    }
    validate_date(Some(business_date))?;

    let order_row = sqlx::query("SELECT id, order_code, status, closed_at FROM orders WHERE id = ?")
        .bind(order_id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound("Order tidak ditemukan".into()))?;
    let order_code: String = order_row.try_get("order_code")?;
    let order_status: String = order_row.try_get("status")?;
    let closed_at: Option<String> = order_row.try_get("closed_at")?;

    let item_rows = sqlx::query(
        "SELECT line_total, status FROM order_items WHERE order_id = ? AND status != 'cancelled'",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await?;

    let mut subtotal = 0i64;
    let mut has_unserved_active_item = false;
    for row in &item_rows {
        let line_total: i64 = row.try_get("line_total")?;
        let item_status: String = row.try_get("status")?;
        subtotal = subtotal
            .checked_add(line_total)
            .filter(|v| *v >= 0 && *v <= MAX_MONEY)
            .ok_or_else(|| AppError::Validation("Subtotal order melampaui batas".into()))?;
        if item_status != "served" {
            has_unserved_active_item = true;
        }
    }

    let has_payment: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE order_id = ?")
            .bind(order_id)
            .fetch_one(pool)
            .await?;

    let settings = settings_repo::get(pool).await?;

    let selected_discount_id = discount_id
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let selected_discount = match selected_discount_id.as_deref() {
        None => None,
        Some(id) => {
            let discount = discount_repo::get_by_id(pool, id)
                .await?
                .ok_or_else(|| AppError::NotFound("Diskon tidak ditemukan".into()))?;
            if !discount.is_active {
                return Err(AppError::Validation("Diskon tidak aktif".into()));
            }
            if let Some(valid_from) = discount.valid_from.as_deref()
                && business_date < valid_from
            {
                return Err(AppError::Validation("Diskon belum berlaku".into()));
            }
            if let Some(valid_until) = discount.valid_until.as_deref()
                && business_date > valid_until
            {
                return Err(AppError::Validation("Diskon sudah kedaluwarsa".into()));
            }
            Some(discount)
        }
    };

    let discount_input = selected_discount.as_ref().map(|d| DiscountInput {
        discount_type: d.discount_type,
        value: d.value,
    });
    let totals = calculate_order_totals(
        subtotal,
        discount_input,
        settings.service_rate_bps,
        settings.tax_rate_bps,
    )?;

    let blocking_reason = if has_payment > 0 {
        Some("Order sudah dibayar".to_string())
    } else if order_status == "cancelled" {
        Some("Order sudah dibatalkan".to_string())
    } else if closed_at.is_some() {
        Some("Order sudah ditutup".to_string())
    } else if order_status != "served" {
        Some("Order belum berstatus served".to_string())
    } else if item_rows.is_empty() {
        Some("Order tidak memiliki item aktif".to_string())
    } else if has_unserved_active_item {
        Some("Masih ada item aktif yang belum selesai disajikan".to_string())
    } else {
        None
    };

    Ok(OrderPaymentPreview {
        order_id: order_id.to_owned(),
        order_code,
        subtotal: totals.subtotal,
        discount_id: selected_discount.as_ref().map(|d| d.id.clone()),
        discount_name: selected_discount.as_ref().map(|d| d.name.clone()),
        discount_type: selected_discount.as_ref().map(|d| d.discount_type),
        discount_value: selected_discount.as_ref().map(|d| d.value),
        discount_amount: totals.discount_amount,
        discounted_subtotal: totals.discounted_subtotal,
        service_rate_bps: settings.service_rate_bps,
        service_charge: totals.service_charge,
        tax_base: totals.tax_base,
        tax_rate_bps: settings.tax_rate_bps,
        tax_amount: totals.tax_amount,
        total: totals.total,
        is_store_configured: settings.is_configured,
        can_pay: blocking_reason.is_none(),
        blocking_reason,
    })
}
