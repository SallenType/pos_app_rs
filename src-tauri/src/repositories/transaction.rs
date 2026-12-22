use crate::{
    error::{AppError, AppResult},
    models::{
        discount::DiscountType,
        transaction::{
            SaleProduct, Transaction as TransactionDetail, TransactionItem, TransactionSource,
            TransactionSummary,
        },
    },
};
use sqlx::{Row, Sqlite, SqlitePool, Transaction, sqlite::SqliteRow};

pub struct OrderTransactionHeader<'a> {
    pub id: &'a str,
    pub invoice_no: &'a str,
    pub order_id: &'a str,
    pub discount_id: Option<&'a str>,
    pub discount_name_snapshot: Option<&'a str>,
    pub discount_type_snapshot: Option<DiscountType>,
    pub discount_value_snapshot: Option<i64>,
    pub subtotal: i64,
    pub discount: i64,
    pub service_rate_bps: i64,
    pub service_charge: i64,
    pub tax_rate_bps: i64,
    pub tax_amount: i64,
    pub total: i64,
    pub paid: i64,
    pub change_amount: i64,
    pub payment_method: &'a str,
    pub actor_label: Option<&'a str>,
    pub receipt_snapshot_json: &'a str,
    pub created_at: &'a str,
}

pub async fn insert_order_header(
    tx: &mut Transaction<'_, Sqlite>,
    header: &OrderTransactionHeader<'_>,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO transactions (\
         id, invoice_no, source, order_id, \
         discount_id, discount_name_snapshot, discount_type_snapshot, discount_value_snapshot, \
         subtotal, discount, service_rate_bps, service_charge, tax_rate_bps, tax_amount, \
         total, paid, change_amount, payment_method, actor_label, \
         receipt_snapshot_json, receipt_text, created_at\
         ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,NULL,?)",
    )
    .bind(header.id)
    .bind(header.invoice_no)
    .bind("order")
    .bind(header.order_id)
    .bind(header.discount_id)
    .bind(header.discount_name_snapshot)
    .bind(header.discount_type_snapshot.map(DiscountType::as_str))
    .bind(header.discount_value_snapshot)
    .bind(header.subtotal)
    .bind(header.discount)
    .bind(header.service_rate_bps)
    .bind(header.service_charge)
    .bind(header.tax_rate_bps)
    .bind(header.tax_amount)
    .bind(header.total)
    .bind(header.paid)
    .bind(header.change_amount)
    .bind(header.payment_method)
    .bind(header.actor_label)
    .bind(header.receipt_snapshot_json)
    .bind(header.created_at)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn insert_order_item(
    tx: &mut Transaction<'_, Sqlite>,
    item: &TransactionItem,
    transaction_id: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO transaction_items \
         (id, transaction_id, product_id, product_name, price, qty, line_total, order_item_id) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&item.id)
    .bind(transaction_id)
    .bind(&item.product_id)
    .bind(&item.product_name)
    .bind(item.price)
    .bind(item.qty)
    .bind(item.line_total)
    .bind(&item.order_item_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn insert_header(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
    invoice: &str,
    subtotal: i64,
    discount: i64,
    total: i64,
    paid: i64,
    method: &str,
) -> AppResult<String> {
    let row=sqlx::query("INSERT INTO transactions(id,invoice_no,subtotal,discount,total,paid,change_amount,payment_method) VALUES(?,?,?,?,?,?,?,?) RETURNING created_at").bind(id).bind(invoice).bind(subtotal).bind(discount).bind(total).bind(paid).bind(paid-total).bind(method).fetch_one(&mut **tx).await?;
    use sqlx::Row;
    Ok(row.try_get("created_at")?)
}
pub async fn sale_product(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
) -> AppResult<Option<SaleProduct>> {
    Ok(
        sqlx::query_as("SELECT id,name,price,stock FROM products WHERE id=? AND is_active=1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?,
    )
}
pub async fn allocate_invoice(tx: &mut Transaction<'_, Sqlite>, day: &str) -> AppResult<i64> {
    Ok(sqlx::query_scalar("INSERT INTO invoice_sequences(business_date,last_number) VALUES(?,1) ON CONFLICT(business_date) DO UPDATE SET last_number=last_number+1 RETURNING last_number").bind(day).fetch_one(&mut **tx).await?)
}
pub async fn insert_item(
    tx: &mut Transaction<'_, Sqlite>,
    item: &TransactionItem,
    transaction_id: &str,
) -> AppResult<()> {
    sqlx::query("INSERT INTO transaction_items(id,transaction_id,product_id,product_name,price,qty,line_total) VALUES(?,?,?,?,?,?,?)").bind(&item.id).bind(transaction_id).bind(&item.product_id).bind(&item.product_name).bind(item.price).bind(item.qty).bind(item.line_total).execute(&mut **tx).await?;
    Ok(())
}

const DETAIL_SELECT: &str = "\
    SELECT t.id, t.invoice_no, t.source, t.order_id, \
           o.order_code, o.order_type, dt.label AS table_label, \
           t.discount_id, t.discount_name_snapshot, t.discount_type_snapshot, t.discount_value_snapshot, \
           t.subtotal, t.discount, t.service_rate_bps, t.service_charge, \
           t.tax_rate_bps, t.tax_amount, t.total, t.paid, t.change_amount, \
           t.payment_method, t.actor_label, t.receipt_snapshot_json, t.receipt_text, t.created_at \
    FROM transactions t \
    LEFT JOIN orders o ON o.id = t.order_id \
    LEFT JOIN dining_tables dt ON dt.id = o.dining_table_id";

fn row_to_detail(row: &SqliteRow, items: Vec<TransactionItem>) -> AppResult<TransactionDetail> {
    let source_str: String = row.try_get("source")?;
    let source = TransactionSource::try_from(source_str.as_str())
        .map_err(|_| AppError::Validation("Sumber transaksi pada database tidak valid".into()))?;
    let discount_type_raw: Option<String> = row.try_get("discount_type_snapshot")?;
    let discount_type_snapshot = discount_type_raw
        .as_deref()
        .map(DiscountType::try_from)
        .transpose()
        .map_err(|_| AppError::Validation("Jenis diskon pada transaksi tidak valid".into()))?;
    Ok(TransactionDetail {
        id: row.try_get("id")?,
        invoice_no: row.try_get("invoice_no")?,
        source,
        order_id: row.try_get("order_id")?,
        order_code: row.try_get("order_code")?,
        order_type: row.try_get("order_type")?,
        table_label: row.try_get("table_label")?,
        discount_id: row.try_get("discount_id")?,
        discount_name_snapshot: row.try_get("discount_name_snapshot")?,
        discount_type_snapshot,
        discount_value_snapshot: row.try_get("discount_value_snapshot")?,
        subtotal: row.try_get("subtotal")?,
        discount: row.try_get("discount")?,
        service_rate_bps: row.try_get("service_rate_bps")?,
        service_charge: row.try_get("service_charge")?,
        tax_rate_bps: row.try_get("tax_rate_bps")?,
        tax_amount: row.try_get("tax_amount")?,
        total: row.try_get("total")?,
        paid: row.try_get("paid")?,
        change_amount: row.try_get("change_amount")?,
        payment_method: row.try_get("payment_method")?,
        actor_label: row.try_get("actor_label")?,
        receipt_snapshot_json: row.try_get("receipt_snapshot_json")?,
        receipt_text: row.try_get("receipt_text")?,
        created_at: row.try_get("created_at")?,
        items,
    })
}

async fn load_items(pool: &SqlitePool, tx_id: &str) -> AppResult<Vec<TransactionItem>> {
    Ok(sqlx::query_as::<_, TransactionItem>(
        "SELECT id, product_id, product_name, price, qty, line_total, order_item_id \
         FROM transaction_items WHERE transaction_id = ? ORDER BY rowid",
    )
    .bind(tx_id)
    .fetch_all(pool)
    .await?)
}

pub async fn get_detail_by_id_or_invoice(
    pool: &SqlitePool,
    id: &str,
) -> AppResult<Option<TransactionDetail>> {
    let sql = format!("{DETAIL_SELECT} WHERE t.id = ? OR t.invoice_no = ?");
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(id)
        .fetch_optional(pool)
        .await?
    else {
        return Ok(None);
    };
    let tx_id: String = row.try_get("id")?;
    let items = load_items(pool, &tx_id).await?;
    Ok(Some(row_to_detail(&row, items)?))
}

pub async fn order_exists(pool: &SqlitePool, order_id: &str) -> AppResult<bool> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders WHERE id = ?")
        .bind(order_id)
        .fetch_one(pool)
        .await?;
    Ok(count > 0)
}

pub async fn get_detail_by_order_id(
    pool: &SqlitePool,
    order_id: &str,
) -> AppResult<Option<TransactionDetail>> {
    let sql = format!("{DETAIL_SELECT} WHERE t.order_id = ?");
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(order_id)
        .fetch_optional(pool)
        .await?
    else {
        return Ok(None);
    };
    let tx_id: String = row.try_get("id")?;
    let items = load_items(pool, &tx_id).await?;
    Ok(Some(row_to_detail(&row, items)?))
}

pub async fn local_date_to_utc_bound(
    pool: &SqlitePool,
    date: &str,
    add_one_day: bool,
) -> AppResult<String> {
    let local_midnight = format!("{date} 00:00:00");
    let utc: String = if add_one_day {
        sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?, '+1 day', 'utc')")
            .bind(&local_midnight)
            .fetch_one(pool)
            .await?
    } else {
        sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?, 'utc')")
            .bind(&local_midnight)
            .fetch_one(pool)
            .await?
    };
    Ok(utc)
}

pub struct ListHistoryParams<'a> {
    pub from_utc: Option<&'a str>,
    pub to_utc_exclusive: Option<&'a str>,
    pub source: Option<&'a str>,
    pub payment_method: Option<&'a str>,
    pub invoice_like: Option<&'a str>,
    pub limit: i64,
    pub offset: i64,
}

pub async fn list_history(
    pool: &SqlitePool,
    params: &ListHistoryParams<'_>,
) -> AppResult<(Vec<TransactionSummary>, i64)> {
    let where_clause = "\
        WHERE (? IS NULL OR t.created_at >= ?) \
          AND (? IS NULL OR t.created_at < ?) \
          AND (? IS NULL OR t.source = ?) \
          AND (? IS NULL OR t.payment_method = ?) \
          AND (? IS NULL OR t.invoice_no LIKE ? ESCAPE '\\')";

    let count_sql = format!("SELECT COUNT(*) FROM transactions t {where_clause}");
    let total_count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(count_sql))
        .bind(params.from_utc)
        .bind(params.from_utc)
        .bind(params.to_utc_exclusive)
        .bind(params.to_utc_exclusive)
        .bind(params.source)
        .bind(params.source)
        .bind(params.payment_method)
        .bind(params.payment_method)
        .bind(params.invoice_like)
        .bind(params.invoice_like)
        .fetch_one(pool)
        .await?;

    let rows_sql = format!(
        "SELECT t.id, t.invoice_no, t.source, t.order_id, \
                o.order_code, o.order_type, dt.label AS table_label, \
                t.subtotal, t.discount, t.service_charge, t.tax_amount, \
                t.total, t.paid, t.change_amount, t.payment_method, t.created_at, \
                (SELECT COUNT(*) FROM transaction_items i WHERE i.transaction_id = t.id) AS item_count \
         FROM transactions t \
         LEFT JOIN orders o ON o.id = t.order_id \
         LEFT JOIN dining_tables dt ON dt.id = o.dining_table_id \
         {where_clause} \
         ORDER BY t.created_at DESC, t.id DESC \
         LIMIT ? OFFSET ?"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(rows_sql))
        .bind(params.from_utc)
        .bind(params.from_utc)
        .bind(params.to_utc_exclusive)
        .bind(params.to_utc_exclusive)
        .bind(params.source)
        .bind(params.source)
        .bind(params.payment_method)
        .bind(params.payment_method)
        .bind(params.invoice_like)
        .bind(params.invoice_like)
        .bind(params.limit)
        .bind(params.offset)
        .fetch_all(pool)
        .await?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let source_str: String = row.try_get("source")?;
        let source = TransactionSource::try_from(source_str.as_str())
            .map_err(|_| AppError::Validation("Sumber transaksi pada database tidak valid".into()))?;
        items.push(TransactionSummary {
            id: row.try_get("id")?,
            invoice_no: row.try_get("invoice_no")?,
            source,
            order_id: row.try_get("order_id")?,
            order_code: row.try_get("order_code")?,
            order_type: row.try_get("order_type")?,
            table_label: row.try_get("table_label")?,
            subtotal: row.try_get("subtotal")?,
            discount: row.try_get("discount")?,
            service_charge: row.try_get("service_charge")?,
            tax_amount: row.try_get("tax_amount")?,
            total: row.try_get("total")?,
            paid: row.try_get("paid")?,
            change_amount: row.try_get("change_amount")?,
            payment_method: row.try_get("payment_method")?,
            created_at: row.try_get("created_at")?,
            item_count: row.try_get("item_count")?,
        });
    }
    Ok((items, total_count))
}
