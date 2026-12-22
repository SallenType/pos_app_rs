use crate::{
    error::AppResult,
    models::order::{KitchenQueuePage, OrderItemStatus, OrderType},
    services::order,
    state::AppState,
};
use tauri::State;

#[tauri::command]
pub async fn list_kitchen_queue(
    state: State<'_, AppState>,
    statuses: Option<Vec<OrderItemStatus>>,
    order_type: Option<OrderType>,
    dining_table_id: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
    sort: Option<String>,
    ascending: Option<bool>,
) -> AppResult<KitchenQueuePage> {
    order::kitchen_queue(
        &state.db,
        statuses,
        order_type,
        dining_table_id,
        page.unwrap_or(1),
        limit.unwrap_or(50),
        sort,
        ascending,
    )
    .await
}
