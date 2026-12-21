use crate::{
    error::AppResult,
    models::category::{Category, NewCategory, UpdateCategory},
    services::category,
    state::AppState,
};
use tauri::State;
#[tauri::command]
pub async fn create_category(
    state: State<'_, AppState>,
    input: NewCategory,
) -> AppResult<Category> {
    category::create(&state.db, input).await
}
#[tauri::command]
pub async fn list_categories(
    state: State<'_, AppState>,
    include_inactive: Option<bool>,
) -> AppResult<Vec<Category>> {
    category::list(&state.db, include_inactive.unwrap_or(false)).await
}
#[tauri::command]
pub async fn query_categories(
    state: State<'_, AppState>,
    search: Option<String>,
    status: Option<bool>,
    page: Option<i64>,
    limit: Option<i64>,
    sort: Option<String>,
    ascending: Option<bool>,
) -> AppResult<crate::models::category::CategoryPage> {
    category::page(
        &state.db,
        search,
        status,
        page.unwrap_or(1),
        limit.unwrap_or(50),
        sort.unwrap_or_else(|| "name".into()),
        ascending.unwrap_or(true),
    )
    .await
}
#[tauri::command]
pub async fn get_category(state: State<'_, AppState>, id: String) -> AppResult<Category> {
    category::get(&state.db, &id).await
}
#[tauri::command]
pub async fn update_category(
    state: State<'_, AppState>,
    id: String,
    input: UpdateCategory,
) -> AppResult<Category> {
    category::update(&state.db, &id, input).await
}
#[tauri::command]
pub async fn delete_category(state: State<'_, AppState>, id: String) -> AppResult<()> {
    category::delete(&state.db, &id).await
}
