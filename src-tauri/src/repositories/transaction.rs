use crate::{
    error::AppResult,
    models::transaction::{SaleProduct, TransactionItem},
};
use sqlx::{Sqlite, Transaction};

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
