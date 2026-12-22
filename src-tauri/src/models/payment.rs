use super::discount::DiscountType;
use serde::Serialize;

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
