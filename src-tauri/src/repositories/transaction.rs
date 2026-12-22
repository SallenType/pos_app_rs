use crate::{
    error::AppResult,
    models::{
        discount::DiscountType,
        transaction::{SaleProduct, TransactionItem},
    },
};
use sqlx::{Sqlite, Transaction};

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
