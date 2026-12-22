use crate::{
    error::{AppError, AppResult},
    models::order::{
        KitchenQueueItem, KitchenQueueStatusCount, Order, OrderDetail, OrderItem,
        OrderItemStatus, OrderListItem, OrderStatus, OrderItemStatusHistory,
        OrderStatusHistory, OrderType,
    },
};
use sqlx::{AssertSqlSafe, FromRow, Sqlite, SqliteConnection, SqlitePool, Transaction};
use uuid::Uuid;

#[derive(FromRow)]
struct OrderRow {
    id: String,
    order_code: String,
    order_type: String,
    dining_table_id: Option<String>,
    customer_name: Option<String>,
    status: String,
    subtotal: i64,
    closed_at: Option<String>,
    close_reason: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(FromRow)]
struct OrderListRow {
    id: String,
    order_code: String,
    order_type: String,
    dining_table_id: Option<String>,
    customer_name: Option<String>,
    status: String,
    subtotal: i64,
    closed_at: Option<String>,
    close_reason: Option<String>,
    created_at: String,
    updated_at: String,
    dining_table_label: Option<String>,
}

#[derive(FromRow)]
struct OrderItemRow {
    id: String,
    order_id: String,
    product_id: String,
    product_name: String,
    unit_price: i64,
    qty: i64,
    line_total: i64,
    notes: Option<String>,
    status: String,
    created_at: String,
}

#[derive(FromRow)]
struct OrderStatusHistoryRow {
    id: String,
    order_id: String,
    from_status: Option<String>,
    to_status: String,
    reason: Option<String>,
    changed_at: String,
}

#[derive(FromRow)]
struct OrderItemStatusHistoryRow {
    id: String,
    order_item_id: String,
    from_status: Option<String>,
    to_status: String,
    reason: Option<String>,
    changed_at: String,
}

#[derive(FromRow)]
struct KitchenQueueRow {
    order_item_id: String,
    order_id: String,
    order_code: String,
    order_type: String,
    dining_table_label: Option<String>,
    customer_name: Option<String>,
    product_name: String,
    qty: i64,
    notes: Option<String>,
    status: String,
    created_at: String,
    status_changed_at: String,
}

#[derive(FromRow)]
struct KitchenQueueCountRow {
    status: String,
    count: i64,
}

const ORDER_COLUMNS: &str = "o.id,o.order_code,o.order_type,o.dining_table_id,o.customer_name, \
    o.status,o.subtotal,o.closed_at,o.close_reason,o.created_at,o.updated_at";

fn order_from_row(row: OrderRow) -> AppResult<Order> {
    Ok(Order {
        id: row.id,
        order_code: row.order_code,
        order_type: OrderType::try_from(row.order_type.as_str())
            .map_err(|_| AppError::Validation("Jenis pesanan di database tidak valid".into()))?,
        dining_table_id: row.dining_table_id,
        customer_name: row.customer_name,
        status: OrderStatus::try_from(row.status.as_str())
            .map_err(|_| AppError::Validation("Status pesanan di database tidak valid".into()))?,
        subtotal: row.subtotal,
        closed_at: row.closed_at,
        close_reason: row.close_reason,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

fn list_item_from_row(row: OrderListRow) -> AppResult<OrderListItem> {
    let order = order_from_row(OrderRow {
        id: row.id,
        order_code: row.order_code,
        order_type: row.order_type,
        dining_table_id: row.dining_table_id,
        customer_name: row.customer_name,
        status: row.status,
        subtotal: row.subtotal,
        closed_at: row.closed_at,
        close_reason: row.close_reason,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })?;
    Ok(OrderListItem {
        order,
        dining_table_label: row.dining_table_label,
    })
}

fn item_from_row(row: OrderItemRow) -> AppResult<OrderItem> {
    Ok(OrderItem {
        id: row.id,
        order_id: row.order_id,
        product_id: row.product_id,
        product_name: row.product_name,
        unit_price: row.unit_price,
        qty: row.qty,
        line_total: row.line_total,
        notes: row.notes,
        status: OrderItemStatus::try_from(row.status.as_str())
            .map_err(|_| AppError::Validation("Status item pesanan di database tidak valid".into()))?,
        created_at: row.created_at,
    })
}

fn history_from_row(row: OrderStatusHistoryRow) -> AppResult<OrderStatusHistory> {
    Ok(OrderStatusHistory {
        id: row.id,
        order_id: row.order_id,
        from_status: row
            .from_status
            .as_deref()
            .map(OrderStatus::try_from)
            .transpose()
            .map_err(|_| AppError::Validation("Riwayat status pesanan tidak valid".into()))?,
        to_status: OrderStatus::try_from(row.to_status.as_str())
            .map_err(|_| AppError::Validation("Riwayat status pesanan tidak valid".into()))?,
        reason: row.reason,
        changed_at: row.changed_at,
    })
}

fn item_history_from_row(row: OrderItemStatusHistoryRow) -> AppResult<OrderItemStatusHistory> {
    Ok(OrderItemStatusHistory {
        id: row.id,
        order_item_id: row.order_item_id,
        from_status: row.from_status.as_deref()
            .map(OrderItemStatus::try_from).transpose()
            .map_err(|_| AppError::Validation("Riwayat status item pesanan tidak valid".into()))?,
        to_status: OrderItemStatus::try_from(row.to_status.as_str())
            .map_err(|_| AppError::Validation("Riwayat status item pesanan tidak valid".into()))?,
        reason: row.reason,
        changed_at: row.changed_at,
    })
}

pub async fn create(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    order_type: OrderType,
    dining_table_id: Option<&str>,
    customer_name: Option<&str>,
    business_date: &str,
    timestamp_utc: &str,
) -> AppResult<Order> {
    let sequence: i64 = sqlx::query_scalar(
        "INSERT INTO order_sequences (business_date,last_number) VALUES (?,1) \
         ON CONFLICT(business_date) DO UPDATE SET last_number=last_number+1 \
         RETURNING last_number",
    )
    .bind(business_date)
    .fetch_one(&mut **tx)
    .await?;
    let order_code = format!("ORD-{business_date}-{sequence:03}");
    let row: OrderRow = sqlx::query_as(
        "INSERT INTO orders \
         (id,order_code,order_type,dining_table_id,customer_name,status,subtotal,closed_at,created_at,updated_at) \
         VALUES (?,?,?,?,?,'pending',0,NULL,?,?) \
         RETURNING id,order_code,order_type,dining_table_id,customer_name,status,subtotal, \
           closed_at,close_reason,created_at,updated_at",
    )
    .bind(id)
    .bind(order_code)
    .bind(order_type.as_str())
    .bind(dining_table_id)
    .bind(customer_name)
    .bind(timestamp_utc)
    .bind(timestamp_utc)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO order_status_history (id,order_id,from_status,to_status,changed_at) \
         VALUES (?,?,NULL,'pending',?)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(id)
    .bind(timestamp_utc)
    .execute(&mut **tx)
    .await?;
    order_from_row(row)
}

pub async fn add_item(
    tx: &mut Transaction<'_, Sqlite>,
    order_id: &str,
    product_id: &str,
    qty: i64,
    notes: Option<&str>,
    timestamp_utc: &str,
) -> AppResult<()> {
    let product: Option<(String, i64, i64)> = sqlx::query_as(
        "SELECT name,price,stock FROM products WHERE id=? AND is_active=1",
    )
    .bind(product_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (product_name, unit_price, stock) = product
        .ok_or_else(|| AppError::NotFound("Produk tidak ditemukan atau tidak aktif".into()))?;
    if stock < qty {
        return Err(AppError::Validation(format!("Stok {product_name} tidak mencukupi")));
    }
    let line_total = unit_price
        .checked_mul(qty)
        .filter(|value| (0..=9_000_000_000_000_000).contains(value))
        .ok_or_else(|| AppError::Validation("Total item pesanan melebihi batas".into()))?;
    let current_subtotal: i64 = sqlx::query_scalar("SELECT subtotal FROM orders WHERE id=?")
        .bind(order_id)
        .fetch_one(&mut **tx)
        .await?;
    let subtotal = current_subtotal
        .checked_add(line_total)
        .filter(|value| *value <= 9_000_000_000_000_000)
        .ok_or_else(|| AppError::Validation("Subtotal pesanan melebihi batas".into()))?;
    let item_id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO order_items (id,order_id,product_id,product_name,unit_price,qty,line_total,notes,status,created_at) \
         VALUES (?,?,?,?,?,?,?,?,'pending',?)",
    )
    .bind(&item_id)
    .bind(order_id)
    .bind(product_id)
    .bind(&product_name)
    .bind(unit_price)
    .bind(qty)
    .bind(line_total)
    .bind(notes)
    .bind(timestamp_utc)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO order_item_status_history (id,order_item_id,from_status,to_status,changed_at) \
         VALUES (?,?,NULL,'pending',?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&item_id)
    .bind(timestamp_utc)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO inventory_movements \
         (id,product_id,order_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after,created_at) \
         VALUES (?,?,?,?,?,?,'order_add',?,?,?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(product_id)
    .bind(order_id)
    .bind(&item_id)
    .bind(-qty)
    .bind(format!("Pesanan {}", order_code(tx, order_id).await?))
    .bind(stock)
    .bind(stock - qty)
    .bind(timestamp_utc)
    .execute(&mut **tx)
    .await?;
    sqlx::query("UPDATE orders SET subtotal=?,updated_at=? WHERE id=?")
        .bind(subtotal)
        .bind(timestamp_utc)
        .bind(order_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn transition_status(
    tx: &mut Transaction<'_, Sqlite>,
    order_id: &str,
    from_status: &str,
    to_status: &str,
    timestamp_utc: &str,
) -> AppResult<()> {
    let item_from = match to_status {
        "preparing" => "pending",
        "ready" => "preparing",
        "served" => "ready",
        _ => return Err(AppError::Validation("Status tujuan pesanan tidak valid".into())),
    };
    let item_ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM order_items WHERE order_id=? AND status=? ORDER BY created_at,id",
    )
    .bind(order_id)
    .bind(item_from)
    .fetch_all(&mut **tx)
    .await?;
    for item_id in item_ids {
        sqlx::query("UPDATE order_items SET status=? WHERE id=? AND status=?")
            .bind(to_status)
            .bind(&item_id)
            .bind(item_from)
            .execute(&mut **tx)
            .await?;
        sqlx::query(
            "INSERT INTO order_item_status_history(id,order_item_id,from_status,to_status,changed_at) \
             VALUES(?,?,?,?,?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(item_id)
        .bind(item_from)
        .bind(to_status)
        .bind(timestamp_utc)
        .execute(&mut **tx)
        .await?;
    }
    let changed = sqlx::query(
        "UPDATE orders SET status=?,updated_at=? WHERE id=? AND status=? AND closed_at IS NULL",
    )
    .bind(to_status)
    .bind(timestamp_utc)
    .bind(order_id)
    .bind(from_status)
    .execute(&mut **tx)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(AppError::Validation("Status pesanan berubah; silakan muat ulang".into()));
    }
    sqlx::query(
        "INSERT INTO order_status_history(id,order_id,from_status,to_status,changed_at) VALUES(?,?,?,?,?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(order_id)
    .bind(from_status)
    .bind(to_status)
    .bind(timestamp_utc)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn cancel_order(
    tx: &mut Transaction<'_, Sqlite>,
    order_id: &str,
    from_status: &str,
    reason: Option<&str>,
    timestamp_utc: &str,
) -> AppResult<()> {
    let order_code: String = sqlx::query_scalar("SELECT order_code FROM orders WHERE id=?")
        .bind(order_id)
        .fetch_one(&mut **tx)
        .await?;
    let item_rows: Vec<(String,String,i64,String)> = sqlx::query_as(
        "SELECT id,product_id,qty,status FROM order_items WHERE order_id=? AND status!='cancelled' ORDER BY created_at,id",
    )
    .bind(order_id)
    .fetch_all(&mut **tx)
    .await?;
    for (item_id, product_id, qty, status) in &item_rows {
        if status == "pending" {
            let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
                .bind(product_id)
                .fetch_one(&mut **tx)
                .await?;
            let restored = stock
                .checked_add(*qty)
                .filter(|value| *value <= 9_000_000_000_000_000)
                .ok_or_else(|| AppError::Validation("Stok hasil pembatalan melebihi batas".into()))?;
            sqlx::query(
                "INSERT INTO inventory_movements(id,product_id,order_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after,created_at) \
                 VALUES(?,?,?,?,?,?,'order_cancel_restore',?,?,?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(product_id)
            .bind(order_id)
            .bind(item_id)
            .bind(qty)
            .bind(format!("Pemulihan pembatalan {}", order_code))
            .bind(stock)
            .bind(restored)
            .bind(timestamp_utc)
            .execute(&mut **tx)
            .await?;
        }
    }
    for (item_id, _, _, from_status) in item_rows {
        sqlx::query("UPDATE order_items SET status='cancelled' WHERE id=? AND status=?")
            .bind(&item_id)
            .bind(&from_status)
            .execute(&mut **tx)
            .await?;
        sqlx::query(
            "INSERT INTO order_item_status_history(id,order_item_id,from_status,to_status,reason,changed_at) \
             VALUES(?,?,?,'cancelled',?,?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(item_id)
        .bind(from_status)
        .bind(reason)
        .bind(timestamp_utc)
        .execute(&mut **tx)
        .await?;
    }
    let changed = sqlx::query(
        "UPDATE orders SET status='cancelled',closed_at=?,updated_at=? WHERE id=? AND status=? AND closed_at IS NULL",
    )
    .bind(timestamp_utc)
    .bind(timestamp_utc)
    .bind(order_id)
    .bind(from_status)
    .execute(&mut **tx)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(AppError::Validation("Status pesanan berubah; silakan muat ulang".into()));
    }
    sqlx::query(
        "INSERT INTO order_status_history(id,order_id,from_status,to_status,reason,changed_at) VALUES(?,?,?,'cancelled',?,?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(order_id)
    .bind(from_status)
    .bind(reason)
    .bind(timestamp_utc)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn transition_item_status(
    tx: &mut Transaction<'_, Sqlite>,
    order_id: &str,
    order_item_id: &str,
    from_status: &str,
    to_status: &str,
    timestamp_utc: &str,
) -> AppResult<()> {
    let changed = sqlx::query("UPDATE order_items SET status=? WHERE id=? AND order_id=? AND status=?")
        .bind(to_status)
        .bind(order_item_id)
        .bind(order_id)
        .bind(from_status)
        .execute(&mut **tx)
        .await?;
    if changed.rows_affected() != 1 {
        return Err(AppError::Validation("Status item berubah; silakan muat ulang".into()));
    }
    sqlx::query(
        "INSERT INTO order_item_status_history(id,order_item_id,from_status,to_status,changed_at) VALUES(?,?,?,?,?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(order_item_id)
    .bind(from_status)
    .bind(to_status)
    .bind(timestamp_utc)
    .execute(&mut **tx)
    .await?;
    sqlx::query("UPDATE orders SET updated_at=? WHERE id=?")
        .bind(timestamp_utc)
        .bind(order_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn cancel_item(
    tx: &mut Transaction<'_, Sqlite>,
    order_id: &str,
    order_item_id: &str,
    from_status: &str,
    reason: Option<&str>,
    timestamp_utc: &str,
) -> AppResult<()> {
    let row: Option<(String, i64, i64, i64, String)> = sqlx::query_as(
        "SELECT i.product_id,i.qty,i.line_total,o.subtotal,o.order_code \
         FROM order_items i JOIN orders o ON o.id=i.order_id \
         WHERE i.id=? AND i.order_id=? AND i.status=?",
    )
    .bind(order_item_id)
    .bind(order_id)
    .bind(from_status)
    .fetch_optional(&mut **tx)
    .await?;
    let (product_id, qty, line_total, subtotal_before, order_code) = row
        .ok_or_else(|| AppError::Validation("Item berubah; silakan muat ulang".into()))?;
    let subtotal = subtotal_before
        .checked_sub(line_total)
        .filter(|value| *value >= 0)
        .ok_or_else(|| AppError::Validation("Subtotal pesanan tidak valid".into()))?;
    if from_status == "pending" {
        let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
            .bind(&product_id)
            .fetch_one(&mut **tx)
            .await?;
        let restored = stock
            .checked_add(qty)
            .filter(|value| *value <= 9_000_000_000_000_000)
            .ok_or_else(|| AppError::Validation("Stok hasil pembatalan melebihi batas".into()))?;
        sqlx::query(
            "INSERT INTO inventory_movements(id,product_id,order_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after,created_at) \
             VALUES(?,?,?,?,?,?,'order_cancel_restore',?,?,?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&product_id)
        .bind(order_id)
        .bind(order_item_id)
        .bind(qty)
        .bind(format!("Pemulihan pembatalan item {order_code}"))
        .bind(stock)
        .bind(restored)
        .bind(timestamp_utc)
        .execute(&mut **tx)
        .await?;
    }
    let changed = sqlx::query("UPDATE order_items SET status='cancelled' WHERE id=? AND order_id=? AND status=?")
        .bind(order_item_id)
        .bind(order_id)
        .bind(from_status)
        .execute(&mut **tx)
        .await?;
    if changed.rows_affected() != 1 {
        return Err(AppError::Validation("Status item berubah; silakan muat ulang".into()));
    }
    sqlx::query(
        "INSERT INTO order_item_status_history(id,order_item_id,from_status,to_status,reason,changed_at) \
         VALUES(?,?,?,'cancelled',?,?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(order_item_id)
    .bind(from_status)
    .bind(reason)
    .bind(timestamp_utc)
    .execute(&mut **tx)
    .await?;
    sqlx::query("UPDATE orders SET subtotal=?,updated_at=? WHERE id=?")
        .bind(subtotal)
        .bind(timestamp_utc)
        .bind(order_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn order_code(tx: &mut Transaction<'_, Sqlite>, order_id: &str) -> AppResult<String> {
    Ok(sqlx::query_scalar("SELECT order_code FROM orders WHERE id=?")
        .bind(order_id)
        .fetch_one(&mut **tx)
        .await?)
}

pub async fn table_state(
    tx: &mut Transaction<'_, Sqlite>,
    dining_table_id: &str,
) -> AppResult<Option<(bool, bool)>> {
    Ok(sqlx::query_as(
        "SELECT t.is_active, EXISTS(SELECT 1 FROM orders o \
         WHERE o.dining_table_id=t.id AND o.order_type='dine_in' \
           AND o.status!='cancelled' AND o.closed_at IS NULL) \
         FROM dining_tables t WHERE t.id=?",
    )
    .bind(dining_table_id)
    .fetch_optional(&mut **tx)
    .await?)
}

async fn detail_with(conn: &mut SqliteConnection, id: &str) -> AppResult<Option<OrderDetail>> {
    let row: Option<OrderListRow> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {ORDER_COLUMNS},t.label AS dining_table_label FROM orders o \
         LEFT JOIN dining_tables t ON t.id=o.dining_table_id WHERE o.id=?"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let list_item = list_item_from_row(row)?;
    let item_rows: Vec<OrderItemRow> = sqlx::query_as(
        "SELECT id,order_id,product_id,product_name,unit_price,qty,line_total,notes,status,created_at \
         FROM order_items WHERE order_id=? ORDER BY created_at,id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let history_rows: Vec<OrderStatusHistoryRow> = sqlx::query_as(
        "SELECT id,order_id,from_status,to_status,reason,changed_at \
         FROM order_status_history WHERE order_id=? ORDER BY changed_at,id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let item_history_rows: Vec<OrderItemStatusHistoryRow> = sqlx::query_as(
        "SELECT h.id,h.order_item_id,h.from_status,h.to_status,h.reason,h.changed_at \
         FROM order_item_status_history h JOIN order_items i ON i.id=h.order_item_id \
         WHERE i.order_id=? ORDER BY h.changed_at,h.id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Some(OrderDetail {
        order: list_item.order,
        dining_table_label: list_item.dining_table_label,
        items: item_rows.into_iter().map(item_from_row).collect::<AppResult<_>>()?,
        status_history: history_rows
            .into_iter()
            .map(history_from_row)
            .collect::<AppResult<_>>()?,
        item_status_history: item_history_rows
            .into_iter()
            .map(item_history_from_row)
            .collect::<AppResult<_>>()?,
    }))
}

pub async fn get(db: &SqlitePool, id: &str) -> AppResult<Option<OrderDetail>> {
    let mut conn = db.acquire().await?;
    detail_with(&mut conn, id).await
}

pub async fn get_in_transaction(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
) -> AppResult<Option<OrderDetail>> {
    detail_with(&mut **tx, id).await
}

pub async fn page(
    db: &SqlitePool,
    status: Option<&str>,
    order_type: Option<&str>,
    dining_table_id: Option<&str>,
    from_business_date: Option<&str>,
    to_business_date: Option<&str>,
    search: Option<&str>,
    limit: i64,
    offset: i64,
    sort: &str,
    ascending: bool,
) -> AppResult<(Vec<OrderListItem>, i64)> {
    let order_by = match sort {
        "order_code" => "o.order_code",
        "status" => "o.status",
        "subtotal" => "o.subtotal",
        _ => "o.created_at",
    };
    let direction = if ascending { "ASC" } else { "DESC" };
    let where_clause = "(? IS NULL OR o.status=?) AND (? IS NULL OR o.order_type=?) \
        AND (? IS NULL OR o.dining_table_id=?) \
        AND (? IS NULL OR substr(o.order_code,5,8)>=?) \
        AND (? IS NULL OR substr(o.order_code,5,8)<?) \
        AND (? IS NULL OR o.order_code LIKE ? OR o.customer_name LIKE ?)";
    let sql = format!(
        "SELECT {ORDER_COLUMNS},t.label AS dining_table_label FROM orders o \
         LEFT JOIN dining_tables t ON t.id=o.dining_table_id WHERE {where_clause} \
         ORDER BY {order_by} {direction},o.id {direction} LIMIT ? OFFSET ?"
    );
    let pattern = search.map(|value| format!("%{value}%"));
    let rows: Vec<OrderListRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(status)
        .bind(status)
        .bind(order_type)
        .bind(order_type)
        .bind(dining_table_id)
        .bind(dining_table_id)
        .bind(from_business_date)
        .bind(from_business_date)
        .bind(to_business_date)
        .bind(to_business_date)
        .bind(&pattern)
        .bind(&pattern)
        .bind(&pattern)
        .bind(limit)
        .bind(offset)
        .fetch_all(db)
        .await?;
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM orders o WHERE (? IS NULL OR o.status=?) \
         AND (? IS NULL OR o.order_type=?) AND (? IS NULL OR o.dining_table_id=?) \
         AND (? IS NULL OR substr(o.order_code,5,8)>=?) \
         AND (? IS NULL OR substr(o.order_code,5,8)<?) \
         AND (? IS NULL OR o.order_code LIKE ? OR o.customer_name LIKE ?)",
    )
    .bind(status)
    .bind(status)
    .bind(order_type)
    .bind(order_type)
    .bind(dining_table_id)
    .bind(dining_table_id)
    .bind(from_business_date)
    .bind(from_business_date)
    .bind(to_business_date)
    .bind(to_business_date)
    .bind(&pattern)
    .bind(&pattern)
    .bind(&pattern)
    .fetch_one(db)
    .await?;
    Ok((rows.into_iter().map(list_item_from_row).collect::<AppResult<_>>()?, total))
}

pub async fn open(db: &SqlitePool) -> AppResult<Vec<OrderListItem>> {
    let sql = format!(
        "SELECT {ORDER_COLUMNS},t.label AS dining_table_label FROM orders o \
         LEFT JOIN dining_tables t ON t.id=o.dining_table_id \
         WHERE o.status!='cancelled' AND o.closed_at IS NULL \
         ORDER BY o.created_at ASC,o.id ASC"
    );
    let rows: Vec<OrderListRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_all(db)
        .await?;
    rows.into_iter().map(list_item_from_row).collect()
}

pub async fn kitchen_queue(
    db: &SqlitePool,
    statuses: &[&str],
    order_type: Option<&str>,
    dining_table_id: Option<&str>,
    limit: i64,
    offset: i64,
    sort: &str,
    ascending: bool,
) -> AppResult<(Vec<KitchenQueueItem>, Vec<KitchenQueueStatusCount>, i64)> {
    let marks = std::iter::repeat_n("?", statuses.len()).collect::<Vec<_>>().join(",");
    let where_clause = format!(
        "i.status IN ({marks}) AND i.status!='cancelled' AND o.status!='pending' \
         AND o.status!='cancelled' AND o.closed_at IS NULL \
         AND (? IS NULL OR o.order_type=?) AND (? IS NULL OR o.dining_table_id=?)"
    );
    let order_by = match sort {
        "order_code" => "o.order_code",
        "status" => "i.status",
        "product_name" => "i.product_name COLLATE NOCASE",
        _ => "i.created_at",
    };
    let direction = if ascending { "ASC" } else { "DESC" };
    let sql = format!(
        "SELECT i.id AS order_item_id,i.order_id,o.order_code,o.order_type,t.label AS dining_table_label, \
         o.customer_name,i.product_name,i.qty,i.notes,i.status,i.created_at, \
         COALESCE((SELECT h.changed_at FROM order_item_status_history h WHERE h.order_item_id=i.id \
                   ORDER BY h.rowid DESC LIMIT 1),i.created_at) AS status_changed_at \
         FROM order_items i JOIN orders o ON o.id=i.order_id \
         LEFT JOIN dining_tables t ON t.id=o.dining_table_id WHERE {where_clause} \
         ORDER BY {order_by} {direction},i.created_at ASC,i.id ASC LIMIT ? OFFSET ?"
    );
    let mut query = sqlx::query_as::<_, KitchenQueueRow>(AssertSqlSafe(sql));
    for status in statuses { query = query.bind(status); }
    let rows = query
        .bind(order_type).bind(order_type)
        .bind(dining_table_id).bind(dining_table_id)
        .bind(limit).bind(offset)
        .fetch_all(db).await?;

    let count_sql = format!(
        "SELECT i.status,COUNT(*) AS count FROM order_items i JOIN orders o ON o.id=i.order_id \
         WHERE {where_clause} GROUP BY i.status ORDER BY i.status"
    );
    let mut count_query = sqlx::query_as::<_, KitchenQueueCountRow>(AssertSqlSafe(count_sql));
    for status in statuses { count_query = count_query.bind(status); }
    let count_rows = count_query
        .bind(order_type).bind(order_type)
        .bind(dining_table_id).bind(dining_table_id)
        .fetch_all(db).await?;
    let counts = count_rows.into_iter().map(|row| {
        Ok(KitchenQueueStatusCount {
            status: OrderItemStatus::try_from(row.status.as_str())
                .map_err(|_| AppError::Validation("Status item pesanan di database tidak valid".into()))?,
            count: row.count,
        })
    }).collect::<AppResult<Vec<_>>>()?;
    let total = counts.iter().map(|count| count.count).sum();
    let items = rows.into_iter().map(|row| {
        Ok(KitchenQueueItem {
            order_item_id: row.order_item_id,
            order_id: row.order_id,
            order_code: row.order_code,
            order_type: OrderType::try_from(row.order_type.as_str())
                .map_err(|_| AppError::Validation("Jenis pesanan di database tidak valid".into()))?,
            dining_table_label: row.dining_table_label,
            customer_name: row.customer_name,
            product_name: row.product_name,
            qty: row.qty,
            notes: row.notes,
            status: OrderItemStatus::try_from(row.status.as_str())
                .map_err(|_| AppError::Validation("Status item pesanan di database tidak valid".into()))?,
            created_at: row.created_at,
            status_changed_at: row.status_changed_at,
        })
    }).collect::<AppResult<Vec<_>>>()?;
    Ok((items, counts, total))
}
