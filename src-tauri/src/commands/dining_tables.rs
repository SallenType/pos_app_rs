use crate::{
    error::AppResult,
    models::dining_table::{DiningTable, DiningTablePage, NewDiningTable, UpdateDiningTable},
    services::dining_table,
    state::AppState,
};
use tauri::State;

#[tauri::command]
pub async fn create_dining_table(
    state: State<'_, AppState>,
    input: NewDiningTable,
) -> AppResult<DiningTable> {
    dining_table::create(&state.db, input).await
}

#[tauri::command]
pub async fn get_dining_table(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<DiningTable> {
    dining_table::get(&state.db, &id).await
}

#[tauri::command]
pub async fn list_dining_tables(
    state: State<'_, AppState>,
    search: Option<String>,
    status: Option<bool>,
    page: Option<i64>,
    limit: Option<i64>,
    sort: Option<String>,
    ascending: Option<bool>,
) -> AppResult<DiningTablePage> {
    dining_table::page(
        &state.db,
        search,
        status,
        page.unwrap_or(1),
        limit.unwrap_or(50),
        sort.unwrap_or_else(|| "label".into()),
        ascending.unwrap_or(true),
    )
    .await
}

#[tauri::command]
pub async fn update_dining_table(
    state: State<'_, AppState>,
    id: String,
    input: UpdateDiningTable,
) -> AppResult<DiningTable> {
    dining_table::update(&state.db, &id, input).await
}

#[tauri::command]
pub async fn set_dining_table_active(
    state: State<'_, AppState>,
    id: String,
    is_active: bool,
) -> AppResult<DiningTable> {
    dining_table::set_active(&state.db, &id, is_active).await
}
