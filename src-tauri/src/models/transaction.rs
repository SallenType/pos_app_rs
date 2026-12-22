use super::discount::DiscountType;
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidTransactionSource(pub String);

impl fmt::Display for InvalidTransactionSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid transaction source: {}", self.0)
    }
}

impl Error for InvalidTransactionSource {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransactionSource {
    Standalone,
    Order,
}

impl TransactionSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standalone => "standalone",
            Self::Order => "order",
        }
    }
}

impl TryFrom<&str> for TransactionSource {
    type Error = InvalidTransactionSource;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "standalone" => Ok(Self::Standalone),
            "order" => Ok(Self::Order),
            _ => Err(InvalidTransactionSource(value.to_owned())),
        }
    }
}

impl fmt::Display for TransactionSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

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
    pub order_item_id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transaction {
    pub id: String,
    pub invoice_no: String,
    pub source: TransactionSource,
    pub order_id: Option<String>,
    pub order_code: Option<String>,
    pub order_type: Option<String>,
    pub table_label: Option<String>,
    pub discount_id: Option<String>,
    pub discount_name_snapshot: Option<String>,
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
    pub payment_method: String,
    pub actor_label: Option<String>,
    pub receipt_snapshot_json: Option<String>,
    pub receipt_text: Option<String>,
    pub created_at: String,
    pub items: Vec<TransactionItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionSummary {
    pub id: String,
    pub invoice_no: String,
    pub source: TransactionSource,
    pub order_id: Option<String>,
    pub order_code: Option<String>,
    pub order_type: Option<String>,
    pub table_label: Option<String>,
    pub subtotal: i64,
    pub discount: i64,
    pub service_charge: i64,
    pub tax_amount: i64,
    pub total: i64,
    pub paid: i64,
    pub change_amount: i64,
    pub payment_method: String,
    pub created_at: String,
    pub item_count: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionListFilter {
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub source: Option<String>,
    pub payment_method: Option<String>,
    pub invoice_search: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionHistoryPage {
    pub items: Vec<TransactionSummary>,
    pub total_count: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, sqlx::FromRow)]
pub struct SaleProduct {
    pub id: String,
    pub name: String,
    pub price: i64,
    pub stock: i64,
}
