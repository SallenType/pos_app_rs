use crate::repositories::{inventory, transaction as repo};
use crate::{
    error::{AppError, AppResult},
    models::transaction::{
        NewTransaction, SaleProduct, Transaction, TransactionItem, TransactionSource,
        TransactionSummary,
    },
};
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

pub async fn create(pool: &SqlitePool, input: NewTransaction) -> AppResult<Transaction> {
    if input.items.is_empty() {
        return Err(AppError::Validation("Keranjang transaksi kosong".into()));
    }
    if input.discount < 0 || input.paid < 0 {
        return Err(AppError::Validation(
            "Diskon dan pembayaran tidak boleh negatif".into(),
        ));
    }
    let method = input.payment_method.trim().to_lowercase();
    if !["cash", "qris", "transfer", "card"].contains(&method.as_str()) {
        return Err(AppError::Validation(
            "Metode pembayaran tidak didukung".into(),
        ));
    }
    let mut quantities = std::collections::BTreeMap::<String, i64>::new();
    for item in input.items {
        if item.qty <= 0 {
            return Err(AppError::Validation(
                "Jumlah produk harus lebih dari nol".into(),
            ));
        }
        if item.product_id.trim().is_empty() {
            return Err(AppError::Validation("ID produk tidak valid".into()));
        }
        let q = quantities.entry(item.product_id).or_default();
        *q = q
            .checked_add(item.qty)
            .ok_or_else(|| AppError::Validation("Jumlah produk terlalu besar".into()))?;
        if *q > 9_000_000_000_000_000 {
            return Err(AppError::Validation("Jumlah produk melebihi batas".into()));
        }
    }
    // SQLite has a single writer. Reserve the write lock before invoice allocation
    // and stock reads so two checkouts cannot allocate the same sequence or oversell.
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE transaction_sequence_lock SET value = value WHERE id = 1")
        .execute(&mut *tx)
        .await?;
    let mut products = Vec::<(SaleProduct, i64)>::new();
    let mut subtotal = 0i64;
    for (id, qty) in quantities {
        let p = repo::sale_product(&mut tx, &id)
            .await?
            .ok_or_else(|| AppError::NotFound("Produk tidak ditemukan atau tidak aktif".into()))?;
        if p.stock < qty {
            return Err(AppError::Validation(format!(
                "Stok {} tidak mencukupi",
                p.name
            )));
        }
        let line = p
            .price
            .checked_mul(qty)
            .ok_or_else(|| AppError::Validation("Total transaksi terlalu besar".into()))?;
        subtotal = subtotal
            .checked_add(line)
            .ok_or_else(|| AppError::Validation("Total transaksi terlalu besar".into()))?;
        products.push((p, qty));
    }
    if input.discount > subtotal {
        return Err(AppError::Validation("Diskon melebihi subtotal".into()));
    }
    let total = subtotal - input.discount;
    if input.paid < total {
        return Err(AppError::Validation(
            "Pembayaran kurang dari total transaksi".into(),
        ));
    }
    let day: String = sqlx::query_scalar("SELECT strftime('%Y%m%d','now','utc')")
        .fetch_one(&mut *tx)
        .await?;
    let prefix = format!("INV-{day}-");
    let seq = repo::allocate_invoice(&mut tx, &day).await?;
    if seq > 9_999_999_999 {
        return Err(AppError::Validation(
            "Nomor invoice harian mencapai batas".into(),
        ));
    }
    let invoice = format!("{prefix}{seq:04}");
    let id = Uuid::new_v4().to_string();
    let created_at = repo::insert_header(
        &mut tx,
        &id,
        &invoice,
        subtotal,
        input.discount,
        total,
        input.paid,
        &method,
    )
    .await?;
    let mut items = Vec::new();
    for (p, qty) in products {
        let item_id = Uuid::new_v4().to_string();
        let line = p
            .price
            .checked_mul(qty)
            .ok_or_else(|| AppError::Validation("Total transaksi terlalu besar".into()))?;
        let item = TransactionItem {
            id: item_id,
            product_id: p.id.clone(),
            product_name: p.name.clone(),
            price: p.price,
            qty,
            line_total: line,
            order_item_id: None,
        };
        repo::insert_item(&mut tx, &item, &id).await?;
        inventory::record_sale(&mut tx, &p.id, -qty, "Penjualan", &id).await?;
        items.push(item);
    }
    tx.commit().await?;
    Ok(Transaction {
        id,
        invoice_no: invoice,
        source: TransactionSource::Standalone,
        order_id: None,
        discount_id: None,
        discount_name_snapshot: None,
        discount_type_snapshot: None,
        discount_value_snapshot: None,
        subtotal,
        discount: input.discount,
        service_rate_bps: 0,
        service_charge: 0,
        tax_rate_bps: 0,
        tax_amount: 0,
        total,
        paid: input.paid,
        change_amount: input.paid - total,
        payment_method: method,
        actor_label: None,
        receipt_snapshot_json: None,
        receipt_text: None,
        created_at,
        items,
    })
}

pub async fn get(pool: &SqlitePool, id: &str) -> AppResult<Transaction> {
    let row = sqlx::query("SELECT id, invoice_no, subtotal, discount, total, paid, change_amount, payment_method, created_at FROM transactions WHERE id = ? OR invoice_no = ?").bind(id).bind(id).fetch_optional(pool).await?.ok_or_else(|| AppError::NotFound("Transaksi tidak ditemukan".into()))?;
    let txid: String = row.try_get("id")?;
    let items = sqlx::query_as::<_, TransactionItem>("SELECT id, product_id, product_name, price, qty, line_total, NULL AS order_item_id FROM transaction_items WHERE transaction_id = ? ORDER BY rowid").bind(&txid).fetch_all(pool).await?;
    Ok(Transaction {
        id: txid,
        invoice_no: row.try_get("invoice_no")?,
        source: TransactionSource::Standalone,
        order_id: None,
        discount_id: None,
        discount_name_snapshot: None,
        discount_type_snapshot: None,
        discount_value_snapshot: None,
        subtotal: row.try_get("subtotal")?,
        discount: row.try_get("discount")?,
        service_rate_bps: 0,
        service_charge: 0,
        tax_rate_bps: 0,
        tax_amount: 0,
        total: row.try_get("total")?,
        paid: row.try_get("paid")?,
        change_amount: row.try_get("change_amount")?,
        payment_method: row.try_get("payment_method")?,
        actor_label: None,
        receipt_snapshot_json: None,
        receipt_text: None,
        created_at: row.try_get("created_at")?,
        items,
    })
}

pub async fn list(
    pool: &SqlitePool,
    page: i64,
    page_size: i64,
    from: Option<String>,
    to: Option<String>,
) -> AppResult<Vec<TransactionSummary>> {
    if page < 1 || !(1..=200).contains(&page_size) {
        return Err(AppError::Validation(
            "Pagination transaksi tidak valid".into(),
        ));
    }
    let offset = (page - 1)
        .checked_mul(page_size)
        .ok_or_else(|| AppError::Validation("Pagination transaksi tidak valid".into()))?;
    validate_date(from.as_deref())?;
    validate_date(to.as_deref())?;
    if let (Some(start), Some(end)) = (&from, &to) {
        if start >= end {
            return Err(AppError::Validation(
                "Rentang tanggal transaksi tidak valid".into(),
            ));
        }
    }
    let rows = sqlx::query("SELECT t.id, t.invoice_no, t.subtotal, t.discount, t.total, t.paid, t.change_amount, t.payment_method, t.created_at, COUNT(i.id) AS item_count FROM transactions t LEFT JOIN transaction_items i ON i.transaction_id = t.id WHERE (? IS NULL OR t.created_at >= ?) AND (? IS NULL OR t.created_at < ?) GROUP BY t.id ORDER BY t.created_at DESC, t.invoice_no DESC LIMIT ? OFFSET ?").bind(&from).bind(&from).bind(&to).bind(&to).bind(page_size).bind(offset).fetch_all(pool).await?;
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("id")?;
        result.push(TransactionSummary {
            id,
            invoice_no: row.try_get("invoice_no")?,
            source: TransactionSource::Standalone,
            order_id: None,
            subtotal: row.try_get("subtotal")?,
            discount: row.try_get("discount")?,
            service_charge: 0,
            tax_amount: 0,
            total: row.try_get("total")?,
            paid: row.try_get("paid")?,
            change_amount: row.try_get("change_amount")?,
            payment_method: row.try_get("payment_method")?,
            created_at: row.try_get("created_at")?,
            item_count: row.try_get("item_count")?,
        });
    }
    Ok(result)
}

pub(crate) fn validate_date(value: Option<&str>) -> AppResult<()> {
    if let Some(value) = value {
        let has_shape = value.len() == 10
            && value.as_bytes().get(4) == Some(&b'-')
            && value.as_bytes().get(7) == Some(&b'-')
            && value
                .chars()
                .enumerate()
                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
        let valid_calendar_date = if has_shape {
            let year = value[0..4].parse::<u32>().unwrap_or(0);
            let month = value[5..7].parse::<u32>().unwrap_or(0);
            let day = value[8..10].parse::<u32>().unwrap_or(0);
            let leap_year = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let days_in_month = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 if leap_year => 29,
                2 => 28,
                _ => 0,
            };
            year > 0 && day > 0 && day <= days_in_month
        } else {
            false
        };
        if !valid_calendar_date {
            return Err(AppError::Validation(
                "Tanggal harus valid dengan format YYYY-MM-DD".into(),
            ));
        }
    }
    Ok(())
}
