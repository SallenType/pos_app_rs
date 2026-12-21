use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct DiningTable {
    pub id: String,
    pub label: String,
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,
}
