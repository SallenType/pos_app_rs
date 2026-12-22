use crate::{
    error::AppResult,
    models::{
        discount::{Discount, NewDiscount, UpdateDiscount},
        store_settings::{StoreSettings, UpdateStoreSettings},
    },
    services::settings,
    state::AppState,
};
use tauri::State;

#[tauri::command]
pub async fn get_store_settings(state: State<'_, AppState>) -> AppResult<StoreSettings> {
    settings::get_store_settings(&state.db).await
}

#[tauri::command]
pub async fn update_store_settings(
    state: State<'_, AppState>,
    input: UpdateStoreSettings,
) -> AppResult<StoreSettings> {
    settings::update_store_settings_with_guard(&state, input, settings::authorize_owner_settings)
        .await
}

#[tauri::command]
pub async fn list_discounts(
    state: State<'_, AppState>,
    include_inactive: Option<bool>,
) -> AppResult<Vec<Discount>> {
    settings::list_discounts(&state.db, include_inactive.unwrap_or(false)).await
}

#[tauri::command]
pub async fn create_discount(
    state: State<'_, AppState>,
    input: NewDiscount,
) -> AppResult<Discount> {
    settings::create_discount_with_guard(&state, input, settings::authorize_owner_settings).await
}

#[tauri::command]
pub async fn update_discount(
    state: State<'_, AppState>,
    id: String,
    input: UpdateDiscount,
) -> AppResult<Discount> {
    settings::update_discount_with_guard(&state, &id, input, settings::authorize_owner_settings)
        .await
}

#[tauri::command]
pub async fn set_discount_active(
    state: State<'_, AppState>,
    id: String,
    is_active: bool,
) -> AppResult<Discount> {
    settings::set_discount_active_with_guard(
        &state,
        &id,
        is_active,
        settings::authorize_owner_settings,
    )
    .await
}
