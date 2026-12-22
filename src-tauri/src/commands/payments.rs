use crate::{
    error::AppResult,
    models::{
        discount::Discount,
        payment::{OrderClosure, OrderPaymentPreview, PayOrderInput},
        transaction::Transaction,
    },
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

#[tauri::command]
pub async fn pay_order(
    state: State<'_, AppState>,
    order_id: String,
    discount_id: Option<String>,
    payment_method: String,
    paid: i64,
    actor_label: Option<String>,
) -> AppResult<Transaction> {
    let (business_date, timestamp_utc): (String, String) = sqlx::query_as(
        "SELECT strftime('%Y-%m-%d','now','localtime'), strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .fetch_one(&state.db)
    .await?;
    payment::pay_order(
        &state.db,
        PayOrderInput {
            order_id,
            discount_id,
            payment_method,
            paid,
            actor_label,
        },
        &business_date,
        &timestamp_utc,
    )
    .await
}

#[tauri::command]
pub async fn close_order_unpaid(
    state: State<'_, AppState>,
    order_id: String,
    reason: String,
    actor_label: Option<String>,
) -> AppResult<OrderClosure> {
    let timestamp_utc: String =
        sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
            .fetch_one(&state.db)
            .await?;
    payment::close_order_unpaid(&state.db, &order_id, &reason, actor_label, &timestamp_utc).await
}
