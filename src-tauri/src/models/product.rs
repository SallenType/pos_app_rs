use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Product {
    pub id: String,
    pub name: String,
    pub sku: Option<String>,
    pub barcode: Option<String>,
    pub price: i64,
    pub cost: i64,
    pub stock: i64,
    pub low_stock_threshold: i64,
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProduct {
    pub name: String,
    pub sku: Option<String>,
    pub barcode: Option<String>,
    pub price: i64,
    pub cost: Option<i64>,
    pub stock: Option<i64>,
    pub low_stock_threshold: Option<i64>,
    pub category_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProduct {
    pub name: String,
    pub sku: Option<String>,
    pub barcode: Option<String>,
    pub price: i64,
    pub cost: i64,
    pub category_id: Option<String>,
    pub low_stock_threshold: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct StockMovement {
    pub id: String,
    pub product_id: String,
    pub quantity_delta: i64,
    pub movement_type: String,
    pub stock_before: i64,
    pub stock_after: i64,
    pub physical_stock: Option<i64>,
    pub reason: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockOpnameResult {
    pub movement_id: String,
    pub product_id: String,
    pub system_stock_before: i64,
    pub physical_stock: i64,
    pub difference: i64,
    pub reason: String,
    pub final_stock: i64,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductPage {
    pub items: Vec<Product>,
    pub page: i64,
    pub limit: i64,
    pub total: i64,
}
