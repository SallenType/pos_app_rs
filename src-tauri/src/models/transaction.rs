use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTransaction {
    pub items: Vec<NewTransactionItem>,
    #[serde(default)]
    pub discount: i64,
    pub paid: i64,
    #[serde(default = "cash")]
    pub payment_method: String,
}

fn cash() -> String {
    "cash".to_string()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTransactionItem {
    pub product_id: String,
    pub qty: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TransactionItem {
    pub id: String,
    pub product_id: String,
    pub product_name: String,
    pub price: i64,
    pub qty: i64,
    pub line_total: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transaction {
    pub id: String,
    pub invoice_no: String,
    pub subtotal: i64,
    pub discount: i64,
    pub total: i64,
    pub paid: i64,
    pub change_amount: i64,
    pub payment_method: String,
    pub created_at: String,
    pub items: Vec<TransactionItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionSummary {
    pub id: String,
    pub invoice_no: String,
    pub subtotal: i64,
    pub discount: i64,
    pub total: i64,
    pub paid: i64,
    pub change_amount: i64,
    pub payment_method: String,
    pub created_at: String,
    pub item_count: i64,
}

#[derive(Debug, sqlx::FromRow)]
pub struct SaleProduct {
    pub id: String,
    pub name: String,
    pub price: i64,
    pub stock: i64,
}
