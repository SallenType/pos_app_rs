use crate::{
    error::AppResult,
    models::{discount::Discount, payment::OrderPaymentPreview},
    services::payment,
    state::AppState,
};
use tauri::State;

async fn local_business_date(state: &AppState) -> AppResult<String> {
    Ok(sqlx::query_scalar("SELECT strftime('%Y-%m-%d','now','localtime')")
        .fetch_one(&state.db)
        .await?)
}

#[tauri::command]
pub async fn preview_order_payment(
    state: State<'_, AppState>,
    order_id: String,
    discount_id: Option<String>,
) -> AppResult<OrderPaymentPreview> {
    let business_date = local_business_date(&state).await?;
    payment::preview_order_payment(&state.db, &order_id, discount_id, &business_date).await
}

#[tauri::command]
pub async fn list_selectable_discounts(state: State<'_, AppState>) -> AppResult<Vec<Discount>> {
    let business_date = local_business_date(&state).await?;
    payment::list_selectable_discounts(&state.db, &business_date).await
}
