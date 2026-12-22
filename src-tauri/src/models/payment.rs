use super::discount::DiscountType;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PayOrderInput {
    pub order_id: String,
    pub discount_id: Option<String>,
    pub payment_method: String,
    pub paid: i64,
    pub actor_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptItemSnapshot {
    pub order_item_id: String,
    pub product_id: String,
    pub product_name: String,
    pub qty: i64,
    pub price: i64,
    pub line_total: i64,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptSnapshot {
    pub store_name: String,
    pub store_address: Option<String>,
    pub store_phone: Option<String>,
    pub receipt_footer: Option<String>,
    pub paper_width_mm: Option<i64>,
    pub characters_per_line: Option<i64>,
    pub order_id: String,
    pub order_code: String,
    pub order_type: String,
    pub table_label: Option<String>,
    pub customer_name: Option<String>,
    pub invoice_no: String,
    pub business_date: String,
    pub created_at: String,
    pub items: Vec<ReceiptItemSnapshot>,
    pub subtotal: i64,
    pub discount_name: Option<String>,
    pub discount_type: Option<DiscountType>,
    pub discount_value: Option<i64>,
    pub discount_amount: i64,
    pub discounted_subtotal: i64,
    pub service_rate_bps: i64,
    pub service_charge: i64,
    pub tax_base: i64,
    pub tax_rate_bps: i64,
    pub tax_amount: i64,
    pub total: i64,
    pub payment_method: String,
    pub paid: i64,
    pub change_amount: i64,
    pub actor_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct OrderClosure {
    pub id: String,
    pub order_id: String,
    pub closure_type: String,
    pub reason: String,
    pub actor_label: Option<String>,
    pub closed_at: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OrderPaymentPreview {
    pub order_id: String,
    pub order_code: String,
    pub subtotal: i64,
    pub discount_id: Option<String>,
    pub discount_name: Option<String>,
    pub discount_type: Option<DiscountType>,
    pub discount_value: Option<i64>,
    pub discount_amount: i64,
    pub discounted_subtotal: i64,
    pub service_rate_bps: i64,
    pub service_charge: i64,
    pub tax_base: i64,
    pub tax_rate_bps: i64,
    pub tax_amount: i64,
    pub total: i64,
    pub is_store_configured: bool,
    pub can_pay: bool,
    pub blocking_reason: Option<String>,
}
