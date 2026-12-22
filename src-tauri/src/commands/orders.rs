use crate::{
    error::AppResult,
    models::order::{
        NewOrder, OrderDetail, OrderListItem, OrderPage, OrderStatus, OrderType,
    },
    services::order,
    state::AppState,
};
use tauri::State;

#[tauri::command]
pub async fn create_order(
    state: State<'_, AppState>,
    order_type: OrderType,
    dining_table_id: Option<String>,
    customer_name: Option<String>,
) -> AppResult<OrderDetail> {
    let (business_date, timestamp_utc): (String, String) = sqlx::query_as(
        "SELECT strftime('%Y%m%d','now','localtime'), \
         strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .fetch_one(&state.db)
    .await?;
    order::create(
        &state.db,
        NewOrder {
            order_type,
            dining_table_id,
            customer_name,
        },
        &business_date,
        &timestamp_utc,
    )
    .await
}

#[tauri::command]
pub async fn get_order(state: State<'_, AppState>, id: String) -> AppResult<OrderDetail> {
    order::get(&state.db, &id).await
}

#[tauri::command]
pub async fn list_orders(
    state: State<'_, AppState>,
    status: Option<OrderStatus>,
    order_type: Option<OrderType>,
    dining_table_id: Option<String>,
    from_date: Option<String>,
    to_date: Option<String>,
    search: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
    sort: Option<String>,
    ascending: Option<bool>,
) -> AppResult<OrderPage> {
    order::list(
        &state.db,
        status,
        order_type,
        dining_table_id,
        from_date,
        to_date,
        search,
        page.unwrap_or(1),
        limit.unwrap_or(50),
        sort.unwrap_or_else(|| "created_at".into()),
        ascending.unwrap_or(false),
    )
    .await
}

#[tauri::command]
pub async fn list_open_orders(state: State<'_, AppState>) -> AppResult<Vec<OrderListItem>> {
    order::list_open(&state.db).await
}

#[tauri::command]
pub async fn add_order_item(
    state: State<'_, AppState>,
    order_id: String,
    product_id: String,
    qty: i64,
    notes: Option<String>,
) -> AppResult<OrderDetail> {
    let timestamp_utc: String = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
        .fetch_one(&state.db)
        .await?;
    order::add_item(&state.db, &order_id, &product_id, qty, notes, &timestamp_utc).await
}

#[tauri::command]
pub async fn transition_order_status(
    state: State<'_, AppState>,
    order_id: String,
    to_status: String,
) -> AppResult<OrderDetail> {
    let timestamp_utc: String = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
        .fetch_one(&state.db)
        .await?;
    order::transition_status(&state.db, &order_id, &to_status, &timestamp_utc).await
}

#[tauri::command]
pub async fn cancel_order(
    state: State<'_, AppState>,
    order_id: String,
    reason: Option<String>,
) -> AppResult<OrderDetail> {
    let timestamp_utc: String = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
        .fetch_one(&state.db)
        .await?;
    order::cancel(&state.db, &order_id, reason, &timestamp_utc).await
}

#[tauri::command]
pub async fn transition_order_item_status(
    state: State<'_, AppState>,
    order_item_id: String,
    to_status: String,
) -> AppResult<OrderDetail> {
    let timestamp_utc: String = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
        .fetch_one(&state.db)
        .await?;
    order::transition_item_status(&state.db, &order_item_id, &to_status, &timestamp_utc).await
}

#[tauri::command]
pub async fn cancel_order_item(
    state: State<'_, AppState>,
    order_item_id: String,
    reason: Option<String>,
) -> AppResult<OrderDetail> {
    let timestamp_utc: String = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
        .fetch_one(&state.db)
        .await?;
    order::cancel_item(&state.db, &order_item_id, reason, &timestamp_utc).await
}
