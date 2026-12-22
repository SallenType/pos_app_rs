use crate::{
    error::{AppError, AppResult},
    models::{
        discount::{Discount, DiscountType},
        payment::{
            OrderClosure, OrderPaymentPreview, PayOrderInput, ReceiptItemSnapshot, ReceiptSnapshot,
        },
        store_settings::StoreSettings,
        transaction::{Transaction, TransactionItem, TransactionSource},
    },
    repositories::{
        discount as discount_repo, store_settings as settings_repo, transaction as tx_repo,
    },
    services::{
        date::validate_date,
        payment_calc::{DiscountInput, MAX_MONEY, calculate_order_totals},
    },
};
use sqlx::{Row, Sqlite, SqlitePool};
use uuid::Uuid;

const MAX_ACTOR_LABEL_CHARS: usize = 50;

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

/// Membayar penuh order `served` dalam satu transaksi SQL atomik ber-lock.
/// Tidak menulis `inventory_movements` dan tidak mengubah `products.stock`.
pub async fn pay_order(
    pool: &SqlitePool,
    input: PayOrderInput,
    business_date: &str,
    timestamp_utc: &str,
) -> AppResult<Transaction> {
    let order_id = input.order_id.trim();
    if order_id.is_empty() {
        return Err(AppError::Validation("ID order tidak valid".into()));
    }
    let method = input.payment_method.trim().to_lowercase();
    if !["cash", "qris", "transfer", "card"].contains(&method.as_str()) {
        return Err(AppError::Validation(
            "Metode pembayaran tidak didukung".into(),
        ));
    }
    if !(0..=MAX_MONEY).contains(&input.paid) {
        return Err(AppError::Validation(
            "Nominal pembayaran berada di luar batas yang didukung".into(),
        ));
    }
    let actor_label = normalize_actor_label(input.actor_label)?;
    validate_date(Some(business_date))?;
    let selected_discount_id = input
        .discount_id
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let mut tx = pool.begin().await?;
    // Langkah SQL pertama setelah BEGIN: serialisasi seluruh transaksi tulis.
    sqlx::query("UPDATE transaction_sequence_lock SET value = value WHERE id = 1")
        .execute(&mut *tx)
        .await?;

    let settings: StoreSettings = sqlx::query_as("SELECT * FROM store_settings WHERE id = 1")
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::NotFound("Pengaturan toko tidak ditemukan".into()))?;
    if !settings.is_configured {
        return Err(AppError::Validation(
            "Pengaturan toko belum dikonfigurasi".into(),
        ));
    }

    let order_row = sqlx::query(
        "SELECT o.id, o.order_code, o.order_type, o.customer_name, o.status, o.closed_at, \
                t.label AS table_label \
         FROM orders o \
         LEFT JOIN dining_tables t ON t.id = o.dining_table_id \
         WHERE o.id = ?",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("Order tidak ditemukan".into()))?;

    let order_code: String = order_row.try_get("order_code")?;
    let order_type: String = order_row.try_get("order_type")?;
    let customer_name: Option<String> = order_row.try_get("customer_name")?;
    let table_label: Option<String> = order_row.try_get("table_label")?;
    let order_status: String = order_row.try_get("status")?;
    let closed_at: Option<String> = order_row.try_get("closed_at")?;

    let has_payment: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE order_id = ?")
            .bind(order_id)
            .fetch_one(&mut *tx)
            .await?;
    if has_payment > 0 {
        return Err(AppError::Validation("Order sudah dibayar".into()));
    }
    if order_status == "cancelled" {
        return Err(AppError::Validation("Order sudah dibatalkan".into()));
    }
    if closed_at.is_some() {
        return Err(AppError::Validation("Order sudah ditutup".into()));
    }
    if order_status != "served" {
        return Err(AppError::Validation(
            "Order belum berstatus served".into(),
        ));
    }

    let item_rows = sqlx::query(
        "SELECT id, product_id, product_name, unit_price, qty, line_total, notes, status \
         FROM order_items \
         WHERE order_id = ? AND status != 'cancelled' \
         ORDER BY rowid",
    )
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await?;
    if item_rows.is_empty() {
        return Err(AppError::Validation(
            "Order tidak memiliki item aktif".into(),
        ));
    }

    let mut subtotal = 0i64;
    let mut tx_items = Vec::with_capacity(item_rows.len());
    let mut receipt_items = Vec::with_capacity(item_rows.len());
    for row in item_rows {
        let item_status: String = row.try_get("status")?;
        if item_status != "served" {
            return Err(AppError::Validation(
                "Masih ada item aktif yang belum selesai disajikan".into(),
            ));
        }
        let order_item_id: String = row.try_get("id")?;
        let product_id: String = row.try_get("product_id")?;
        let product_name: String = row.try_get("product_name")?;
        let unit_price: i64 = row.try_get("unit_price")?;
        let qty: i64 = row.try_get("qty")?;
        let line_total: i64 = row.try_get("line_total")?;
        let notes: Option<String> = row.try_get("notes")?;
        subtotal = subtotal
            .checked_add(line_total)
            .filter(|v| *v >= 0 && *v <= MAX_MONEY)
            .ok_or_else(|| AppError::Validation("Subtotal order melampaui batas".into()))?;
        tx_items.push(TransactionItem {
            id: Uuid::new_v4().to_string(),
            product_id: product_id.clone(),
            product_name: product_name.clone(),
            price: unit_price,
            qty,
            line_total,
            order_item_id: Some(order_item_id.clone()),
        });
        receipt_items.push(ReceiptItemSnapshot {
            order_item_id,
            product_id,
            product_name,
            qty,
            price: unit_price,
            line_total,
            notes,
        });
    }

    let selected_discount = match selected_discount_id.as_deref() {
        None => None,
        Some(id) => Some(load_and_validate_discount_tx(&mut tx, id, business_date).await?),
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

    let change_amount = if method == "cash" {
        if input.paid < totals.total {
            return Err(AppError::Validation(
                "Pembayaran tunai kurang dari total tagihan".into(),
            ));
        }
        input.paid - totals.total
    } else {
        if input.paid != totals.total {
            return Err(AppError::Validation(
                "Pembayaran non-tunai harus sesuai dengan total tagihan".into(),
            ));
        }
        0
    };

    let seq_day = business_date.replace('-', "");
    let seq = tx_repo::allocate_invoice(&mut tx, &seq_day).await?;
    if seq > 9_999_999_999 {
        return Err(AppError::Validation(
            "Nomor invoice harian mencapai batas".into(),
        ));
    }
    let invoice_no = format!("INV-{seq_day}-{seq:04}");
    let tx_id = Uuid::new_v4().to_string();

    let snapshot = ReceiptSnapshot {
        store_name: settings.store_name,
        store_address: settings.address,
        store_phone: settings.phone,
        receipt_footer: settings.receipt_footer,
        paper_width_mm: settings.paper_width_mm,
        characters_per_line: settings.characters_per_line,
        order_id: order_id.to_owned(),
        order_code,
        order_type,
        table_label,
        customer_name,
        invoice_no: invoice_no.clone(),
        business_date: business_date.to_owned(),
        created_at: timestamp_utc.to_owned(),
        items: receipt_items,
        subtotal: totals.subtotal,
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
        payment_method: method.clone(),
        paid: input.paid,
        change_amount,
        actor_label: actor_label.clone(),
    };
    let receipt_snapshot_json = serde_json::to_string(&snapshot)
        .map_err(|_| AppError::Validation("Gagal menyusun snapshot struk".into()))?;

    let header = tx_repo::OrderTransactionHeader {
        id: &tx_id,
        invoice_no: &invoice_no,
        order_id,
        discount_id: selected_discount.as_ref().map(|d| d.id.as_str()),
        discount_name_snapshot: selected_discount.as_ref().map(|d| d.name.as_str()),
        discount_type_snapshot: selected_discount.as_ref().map(|d| d.discount_type),
        discount_value_snapshot: selected_discount.as_ref().map(|d| d.value),
        subtotal: totals.subtotal,
        discount: totals.discount_amount,
        service_rate_bps: settings.service_rate_bps,
        service_charge: totals.service_charge,
        tax_rate_bps: settings.tax_rate_bps,
        tax_amount: totals.tax_amount,
        total: totals.total,
        paid: input.paid,
        change_amount,
        payment_method: &method,
        actor_label: actor_label.as_deref(),
        receipt_snapshot_json: &receipt_snapshot_json,
        created_at: timestamp_utc,
    };
    tx_repo::insert_order_header(&mut tx, &header).await?;
    for item in &tx_items {
        tx_repo::insert_order_item(&mut tx, item, &tx_id).await?;
    }

    sqlx::query("UPDATE orders SET closed_at = ?, updated_at = ? WHERE id = ?")
        .bind(timestamp_utc)
        .bind(timestamp_utc)
        .bind(order_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Transaction {
        id: tx_id,
        invoice_no,
        source: TransactionSource::Order,
        order_id: Some(order_id.to_owned()),
        order_code: Some(snapshot.order_code),
        order_type: Some(snapshot.order_type),
        table_label: snapshot.table_label,
        discount_id: selected_discount.as_ref().map(|d| d.id.clone()),
        discount_name_snapshot: selected_discount.as_ref().map(|d| d.name.clone()),
        discount_type_snapshot: selected_discount.as_ref().map(|d| d.discount_type),
        discount_value_snapshot: selected_discount.as_ref().map(|d| d.value),
        subtotal: totals.subtotal,
        discount: totals.discount_amount,
        service_rate_bps: settings.service_rate_bps,
        service_charge: totals.service_charge,
        tax_rate_bps: settings.tax_rate_bps,
        tax_amount: totals.tax_amount,
        total: totals.total,
        paid: input.paid,
        change_amount,
        payment_method: method,
        actor_label,
        receipt_snapshot_json: Some(receipt_snapshot_json),
        receipt_text: None,
        created_at: timestamp_utc.to_owned(),
        items: tx_items,
    })
}

/// Menutup order `served` tanpa pembayaran (append-only `order_closure_history`).
/// Tidak membuat transaksi, tidak menulis movement stok, dan tidak memulihkan stok.
pub async fn close_order_unpaid(
    pool: &SqlitePool,
    order_id: &str,
    reason: &str,
    actor_label: Option<String>,
    timestamp_utc: &str,
) -> AppResult<OrderClosure> {
    let order_id = order_id.trim();
    if order_id.is_empty() {
        return Err(AppError::Validation("ID order tidak valid".into()));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(AppError::Validation(
            "Alasan tutup tanpa bayar wajib diisi".into(),
        ));
    }
    if reason.chars().count() > 200 {
        return Err(AppError::Validation(
            "Alasan tutup tanpa bayar maksimal 200 karakter".into(),
        ));
    }
    let actor_label = normalize_actor_label(actor_label)?;

    let mut tx = pool.begin().await?;
    // Langkah SQL pertama setelah BEGIN: serialisasi seluruh transaksi tulis.
    sqlx::query("UPDATE transaction_sequence_lock SET value = value WHERE id = 1")
        .execute(&mut *tx)
        .await?;

    let order_row = sqlx::query("SELECT id, status, closed_at FROM orders WHERE id = ?")
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::NotFound("Order tidak ditemukan".into()))?;
    let order_status: String = order_row.try_get("status")?;
    let closed_at: Option<String> = order_row.try_get("closed_at")?;

    let has_payment: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE order_id = ?")
            .bind(order_id)
            .fetch_one(&mut *tx)
            .await?;
    if has_payment > 0 {
        return Err(AppError::Validation("Order sudah dibayar".into()));
    }
    let has_closure: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM order_closure_history WHERE order_id = ?")
            .bind(order_id)
            .fetch_one(&mut *tx)
            .await?;
    if has_closure > 0 {
        return Err(AppError::Validation(
            "Order sudah ditutup tanpa bayar".into(),
        ));
    }
    if order_status == "cancelled" {
        return Err(AppError::Validation("Order sudah dibatalkan".into()));
    }
    if closed_at.is_some() {
        return Err(AppError::Validation("Order sudah ditutup".into()));
    }
    if order_status != "served" {
        return Err(AppError::Validation(
            "Hanya order berstatus served yang dapat ditutup tanpa bayar".into(),
        ));
    }

    let unserved_active_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_items \
         WHERE order_id = ? AND status != 'cancelled' AND status != 'served'",
    )
    .bind(order_id)
    .fetch_one(&mut *tx)
    .await?;
    if unserved_active_count > 0 {
        return Err(AppError::Validation(
            "Masih ada item aktif yang belum disajikan. Batalkan item tersebut terlebih dahulu sebelum menutup order tanpa bayar.".into(),
        ));
    }

    let id = Uuid::new_v4().to_string();
    let closure: OrderClosure = sqlx::query_as(
        "INSERT INTO order_closure_history (id, order_id, closure_type, reason, actor_label, closed_at) \
         VALUES (?, ?, 'unpaid_void', ?, ?, ?) \
         RETURNING *",
    )
    .bind(&id)
    .bind(order_id)
    .bind(reason)
    .bind(&actor_label)
    .bind(timestamp_utc)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query("UPDATE orders SET closed_at = ?, close_reason = ?, updated_at = ? WHERE id = ?")
        .bind(timestamp_utc)
        .bind(reason)
        .bind(timestamp_utc)
        .bind(order_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(closure)
}

fn normalize_actor_label(value: Option<String>) -> AppResult<Option<String>> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_ACTOR_LABEL_CHARS {
        return Err(AppError::Validation(format!(
            "Label pelaku maksimal {MAX_ACTOR_LABEL_CHARS} karakter"
        )));
    }
    Ok(Some(trimmed.to_owned()))
}

async fn load_and_validate_discount_tx(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    id: &str,
    business_date: &str,
) -> AppResult<Discount> {
    let row = sqlx::query("SELECT * FROM discounts WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| AppError::NotFound("Diskon tidak ditemukan".into()))?;
    let type_str: String = row.try_get("discount_type")?;
    let discount_type = DiscountType::try_from(type_str.as_str())
        .map_err(|_| AppError::Validation("Jenis diskon pada database tidak valid".into()))?;
    let discount = Discount {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        discount_type,
        value: row.try_get("value")?,
        is_active: row.try_get::<i64, _>("is_active")? != 0,
        valid_from: row.try_get("valid_from")?,
        valid_until: row.try_get("valid_until")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    };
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
    Ok(discount)
}
