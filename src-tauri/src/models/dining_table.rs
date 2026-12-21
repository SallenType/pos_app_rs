use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct DiningTable {
    pub id: String,
    pub label: String,
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,
    pub has_open_order: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewDiningTable {
    pub label: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDiningTable {
    pub label: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiningTablePage {
    pub items: Vec<DiningTable>,
    pub page: i64,
    pub limit: i64,
    pub total: i64,
}
