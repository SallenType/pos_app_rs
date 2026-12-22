use crate::{
    error::{AppError, AppResult},
    models::order::{
        KitchenQueuePage, NewOrder, OrderDetail, OrderItemStatus, OrderListItem,
        OrderPage, OrderStatus, OrderType,
    },
    repositories::order as repo,
};
use uuid::Uuid;

async fn acquire_write_lock(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>) -> AppResult<()> {
    sqlx::query("UPDATE transaction_sequence_lock SET value=value WHERE id=1")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn normalize_customer_name(value: Option<String>) -> AppResult<Option<String>> {
    let name = value.map(|name| name.trim().to_owned()).filter(|name| !name.is_empty());
    if name.as_ref().is_some_and(|name| name.chars().count() > 120) {
        return Err(AppError::Validation(
            "Nama pemesan maksimal 120 karakter".into(),
        ));
    }
    Ok(name)
}

fn valid_business_date(value: &str) -> AppResult<()> {
    if value.len() != 8 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(AppError::Validation("Tanggal bisnis tidak valid".into()));
    }
    let date = format!("{}-{}-{}", &value[0..4], &value[4..6], &value[6..8]);
    super::transaction::validate_date(Some(&date))
}

pub async fn create(
    db: &sqlx::SqlitePool,
    input: NewOrder,
    business_date: &str,
    timestamp_utc: &str,
) -> AppResult<OrderDetail> {
    valid_business_date(business_date)?;
    let customer_name = normalize_customer_name(input.customer_name)?;
    let dining_table_id = input
        .dining_table_id
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty());
    match input.order_type {
        OrderType::DineIn if dining_table_id.is_none() => {
            return Err(AppError::Validation(
                "Pesanan dine-in wajib memilih meja".into(),
            ));
        }
        OrderType::Takeaway if dining_table_id.is_some() => {
            return Err(AppError::Validation(
                "Pesanan takeaway tidak menggunakan meja".into(),
            ));
        }
        _ => {}
    }

    let mut tx = db.begin().await?;
    acquire_write_lock(&mut tx).await?;
    if let Some(table_id) = dining_table_id.as_deref() {
        match repo::table_state(&mut tx, table_id).await? {
            None => return Err(AppError::NotFound("Meja tidak ditemukan".into())),
            Some((false, _)) => {
                return Err(AppError::Validation("Meja tidak aktif".into()));
            }
            Some((true, true)) => {
                return Err(AppError::Validation(
                    "Meja sudah memiliki pesanan terbuka".into(),
                ));
            }
            Some((true, false)) => {}
        }
    }
    let id = Uuid::new_v4().to_string();
    let created = repo::create(
        &mut tx,
        &id,
        input.order_type,
        dining_table_id.as_deref(),
        customer_name.as_deref(),
        business_date,
        timestamp_utc,
    )
    .await;
    if let Err(AppError::Conflict) = &created {
        if input.order_type == OrderType::DineIn {
            return Err(AppError::Validation(
                "Meja sudah memiliki pesanan terbuka".into(),
            ));
        }
        return Err(AppError::Validation("Kode pesanan sudah digunakan".into()));
    }
    let created = created?;
    let detail = repo::get_in_transaction(&mut tx, &created.id)
        .await?
        .ok_or_else(|| AppError::NotFound("Pesanan tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(detail)
}

pub async fn get(db: &sqlx::SqlitePool, id: &str) -> AppResult<OrderDetail> {
    repo::get(db, id)
        .await?
        .ok_or_else(|| AppError::NotFound("Pesanan tidak ditemukan".into()))
}

pub async fn list(
    db: &sqlx::SqlitePool,
    status: Option<OrderStatus>,
    order_type: Option<OrderType>,
    dining_table_id: Option<String>,
    from_date: Option<String>,
    to_date: Option<String>,
    search: Option<String>,
    page: i64,
    limit: i64,
    sort: String,
    ascending: bool,
) -> AppResult<OrderPage> {
    let (page, limit, offset) = pagination(page, limit)?;
    super::transaction::validate_date(from_date.as_deref())?;
    super::transaction::validate_date(to_date.as_deref())?;
    if let (Some(from), Some(to)) = (&from_date, &to_date) {
        if from >= to {
            return Err(AppError::Validation(
                "Tanggal awal harus sebelum tanggal akhir".into(),
            ));
        }
    }
    let from_business_date = from_date.map(|date| date.replace('-', ""));
    let to_business_date = to_date.map(|date| date.replace('-', ""));
    let sort = match sort.as_str() {
        "order_code" | "status" | "subtotal" | "created_at" => sort.as_str(),
        _ => "created_at",
    };
    let (items, total) = repo::page(
        db,
        status.map(OrderStatus::as_str),
        order_type.map(OrderType::as_str),
        dining_table_id.as_deref(),
        from_business_date.as_deref(),
        to_business_date.as_deref(),
        search.as_deref(),
        limit,
        offset,
        sort,
        ascending,
    )
    .await?;
    Ok(OrderPage {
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

pub async fn list_open(db: &sqlx::SqlitePool) -> AppResult<Vec<OrderListItem>> {
    repo::open(db).await
}

pub async fn kitchen_queue(
    db: &sqlx::SqlitePool,
    statuses: Option<Vec<OrderItemStatus>>,
    order_type: Option<OrderType>,
    dining_table_id: Option<String>,
    page: i64,
    limit: i64,
    sort: Option<String>,
    ascending: Option<bool>,
) -> AppResult<KitchenQueuePage> {
    let statuses = statuses.unwrap_or_else(|| vec![
        OrderItemStatus::Pending,
        OrderItemStatus::Preparing,
        OrderItemStatus::Ready,
    ]);
    if statuses.is_empty() || statuses.iter().any(|status| *status == OrderItemStatus::Cancelled) {
        return Err(AppError::Validation("Filter status antrean dapur tidak valid".into()));
    }
    let (page, limit, offset) = pagination(page, limit)?;
    let statuses = statuses.iter().map(|status| status.as_str()).collect::<Vec<_>>();
    let sort = match sort.as_deref() {
        Some("order_code") => "order_code",
        Some("status") => "status",
        Some("product_name") => "product_name",
        _ => "created_at",
    };
    let ascending = ascending.unwrap_or(true);
    let (items, status_counts, total) = repo::kitchen_queue(
        db,
        &statuses,
        order_type.map(OrderType::as_str),
        dining_table_id.as_deref(),
        limit,
        offset,
        sort,
        ascending,
    ).await?;
    Ok(KitchenQueuePage { items, status_counts, page, limit, total })
}

pub async fn add_item(
    db: &sqlx::SqlitePool,
    order_id: &str,
    product_id: &str,
    qty: i64,
    notes: Option<String>,
    timestamp_utc: &str,
) -> AppResult<OrderDetail> {
    if !(1..=999).contains(&qty) {
        return Err(AppError::Validation("Jumlah item harus antara 1 dan 999".into()));
    }
    let product_id = product_id.trim();
    if product_id.is_empty() {
        return Err(AppError::Validation("Produk tidak ditemukan atau tidak aktif".into()));
    }
    let notes = notes.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
    if notes.as_ref().is_some_and(|value| value.chars().count() > 500) {
        return Err(AppError::Validation("Catatan item maksimal 500 karakter".into()));
    }
    let mut tx = db.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let order: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT status,closed_at FROM orders WHERE id=?",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (status, closed_at) = order
        .ok_or_else(|| AppError::NotFound("Pesanan tidak ditemukan".into()))?;
    if status == "cancelled" || closed_at.is_some() {
        return Err(AppError::Validation("Pesanan sudah ditutup dan tidak dapat menerima item".into()));
    }
    repo::add_item(
        &mut tx,
        order_id,
        product_id,
        qty,
        notes.as_deref(),
        timestamp_utc,
    )
    .await?;
    let detail = repo::get_in_transaction(&mut tx, order_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Pesanan tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(detail)
}

pub async fn transition_status(
    db: &sqlx::SqlitePool,
    order_id: &str,
    to_status: &str,
    timestamp_utc: &str,
) -> AppResult<OrderDetail> {
    let target = OrderStatus::try_from(to_status)
        .map_err(|_| AppError::Validation("Status tujuan pesanan tidak dikenal".into()))?;
    let mut tx = db.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let current: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT status,closed_at FROM orders WHERE id=?",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (current_status, closed_at) = current
        .ok_or_else(|| AppError::NotFound("Pesanan tidak ditemukan".into()))?;
    if closed_at.is_some() || current_status == "cancelled" {
        return Err(AppError::Validation("Pesanan sudah ditutup dan statusnya tidak dapat diubah".into()));
    }
    let expected = match current_status.as_str() {
        "pending" => OrderStatus::Preparing,
        "preparing" => OrderStatus::Ready,
        "ready" => OrderStatus::Served,
        _ => return Err(AppError::Validation("Transisi status pesanan tidak valid".into())),
    };
    if target != expected {
        return Err(AppError::Validation(format!(
            "Status pesanan hanya dapat maju dari {current_status} ke {expected}"
        )));
    }
    if current_status == "pending" {
        let active_items: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM order_items WHERE order_id=? AND status!='cancelled'",
        )
        .bind(order_id)
        .fetch_one(&mut *tx)
        .await?;
        if active_items == 0 {
            return Err(AppError::Validation("Pesanan belum memiliki item".into()));
        }
    }
    if target == OrderStatus::Served {
        let unfinished: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM order_items WHERE order_id=? AND status IN ('pending','preparing')",
        )
        .bind(order_id)
        .fetch_one(&mut *tx)
        .await?;
        if unfinished > 0 {
            return Err(AppError::Validation(
                "Pesanan belum dapat disajikan: masih ada item pending atau preparing".into(),
            ));
        }
    }
    repo::transition_status(&mut tx, order_id, &current_status, target.as_str(), timestamp_utc).await?;
    let detail = repo::get_in_transaction(&mut tx, order_id)
        .await?.ok_or_else(|| AppError::NotFound("Pesanan tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(detail)
}

pub async fn cancel(
    db: &sqlx::SqlitePool,
    order_id: &str,
    reason: Option<String>,
    timestamp_utc: &str,
) -> AppResult<OrderDetail> {
    let reason = reason.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
    if reason.as_ref().is_some_and(|value| value.chars().count() > 200) {
        return Err(AppError::Validation("Alasan pembatalan maksimal 200 karakter".into()));
    }
    let mut tx = db.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let current: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT status,closed_at FROM orders WHERE id=?",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (current_status, closed_at) = current
        .ok_or_else(|| AppError::NotFound("Pesanan tidak ditemukan".into()))?;
    if closed_at.is_some() || current_status == "cancelled" {
        return Err(AppError::Validation("Pesanan sudah ditutup atau dibatalkan".into()));
    }
    match current_status.as_str() {
        "pending" => {}
        "preparing" | "ready" if reason.is_none() => {
            return Err(AppError::Validation("Alasan pembatalan wajib diisi".into()));
        }
        "preparing" | "ready" => {}
        "served" => return Err(AppError::Validation("Pesanan yang sudah served tidak dapat dibatalkan".into())),
        _ => return Err(AppError::Validation("Status pesanan tidak dapat dibatalkan".into())),
    }
    repo::cancel_order(&mut tx, order_id, &current_status, reason.as_deref(), timestamp_utc).await?;
    let detail = repo::get_in_transaction(&mut tx, order_id)
        .await?.ok_or_else(|| AppError::NotFound("Pesanan tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(detail)
}

pub async fn transition_item_status(
    db: &sqlx::SqlitePool,
    order_item_id: &str,
    to_status: &str,
    timestamp_utc: &str,
) -> AppResult<OrderDetail> {
    use crate::models::order::OrderItemStatus;
    let target = OrderItemStatus::try_from(to_status)
        .map_err(|_| AppError::Validation("Status tujuan item tidak dikenal".into()))?;
    let mut tx = db.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let row: Option<(String,String,Option<String>,String)> = sqlx::query_as(
        "SELECT i.status,o.status,o.closed_at,o.id FROM order_items i JOIN orders o ON o.id=i.order_id WHERE i.id=?",
    )
    .bind(order_item_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (current_item_status, order_status, closed_at, order_id) = row
        .ok_or_else(|| AppError::NotFound("Item pesanan tidak ditemukan".into()))?;
    if current_item_status == "cancelled" {
        return Err(AppError::Validation("Item yang sudah dibatalkan tidak dapat diubah".into()));
    }
    if order_status == "cancelled" || closed_at.is_some() {
        return Err(AppError::Validation("Pesanan sudah ditutup dan item tidak dapat diubah".into()));
    }
    if order_status == "pending" {
        return Err(AppError::Validation("Pesanan belum diproses".into()));
    }
    let current = OrderItemStatus::try_from(current_item_status.as_str())
        .map_err(|_| AppError::Validation("Status item di database tidak valid".into()))?;
    let expected = match current {
        OrderItemStatus::Pending => OrderItemStatus::Preparing,
        OrderItemStatus::Preparing => OrderItemStatus::Ready,
        OrderItemStatus::Ready => OrderItemStatus::Served,
        OrderItemStatus::Served | OrderItemStatus::Cancelled => {
            return Err(AppError::Validation("Item tidak dapat maju dari status saat ini".into()));
        }
    };
    if target != expected {
        return Err(AppError::Validation(format!(
            "Status item hanya dapat maju dari {current} ke {expected}"
        )));
    }
    repo::transition_item_status(
        &mut tx,
        &order_id,
        order_item_id,
        current.as_str(),
        target.as_str(),
        timestamp_utc,
    )
    .await?;
    let detail = repo::get_in_transaction(&mut tx, &order_id)
        .await?.ok_or_else(|| AppError::NotFound("Pesanan tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(detail)
}

pub async fn cancel_item(
    db: &sqlx::SqlitePool,
    order_item_id: &str,
    reason: Option<String>,
    timestamp_utc: &str,
) -> AppResult<OrderDetail> {
    let reason = reason.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
    if reason.as_ref().is_some_and(|value| value.chars().count() > 200) {
        return Err(AppError::Validation("Alasan pembatalan item maksimal 200 karakter".into()));
    }
    let mut tx = db.begin().await?;
    acquire_write_lock(&mut tx).await?;
    let row: Option<(String,String,Option<String>,String)> = sqlx::query_as(
        "SELECT i.status,o.status,o.closed_at,o.id FROM order_items i JOIN orders o ON o.id=i.order_id WHERE i.id=?",
    )
    .bind(order_item_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (item_status, order_status, closed_at, order_id) = row
        .ok_or_else(|| AppError::NotFound("Item pesanan tidak ditemukan".into()))?;
    if order_status == "cancelled" || closed_at.is_some() {
        return Err(AppError::Validation("Pesanan sudah ditutup atau dibatalkan".into()));
    }
    match item_status.as_str() {
        "pending" => {}
        "preparing" | "ready" if reason.is_none() => {
            return Err(AppError::Validation("Alasan pembatalan item wajib diisi".into()));
        }
        "preparing" | "ready" => {}
        "served" => return Err(AppError::Validation("Item yang sudah served tidak dapat dibatalkan".into())),
        "cancelled" => return Err(AppError::Validation("Item sudah dibatalkan".into())),
        _ => return Err(AppError::Validation("Status item tidak valid".into())),
    }
    repo::cancel_item(
        &mut tx,
        &order_id,
        order_item_id,
        &item_status,
        reason.as_deref(),
        timestamp_utc,
    )
    .await?;
    let detail = repo::get_in_transaction(&mut tx, &order_id)
        .await?.ok_or_else(|| AppError::NotFound("Pesanan tidak ditemukan".into()))?;
    tx.commit().await?;
    Ok(detail)
}
