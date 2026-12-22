use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct StoreSettings {
    pub id: i64,
    pub store_name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub tax_rate_bps: i64,
    pub service_rate_bps: i64,
    pub paper_width_mm: Option<i64>,
    pub characters_per_line: Option<i64>,
    pub receipt_footer: Option<String>,
    pub is_configured: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStoreSettings {
    pub store_name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub tax_rate_bps: i64,
    pub service_rate_bps: i64,
    pub paper_width_mm: Option<i64>,
    pub characters_per_line: Option<i64>,
    pub receipt_footer: Option<String>,
}
