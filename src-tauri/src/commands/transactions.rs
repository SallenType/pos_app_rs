use crate::{
    error::AppResult,
    models::transaction::{NewTransaction, Transaction, TransactionSummary},
    services::transaction,
    state::AppState,
};
use tauri::State;

#[tauri::command]
pub async fn create_transaction(
    state: State<'_, AppState>,
    input: NewTransaction,
) -> AppResult<Transaction> {
    transaction::create(&state.db, input).await
}

#[tauri::command]
pub async fn get_transaction(state: State<'_, AppState>, id: String) -> AppResult<Transaction> {
    transaction::get(&state.db, &id).await
}

#[tauri::command]
pub async fn list_transactions(
    state: State<'_, AppState>,
    page: Option<i64>,
    page_size: Option<i64>,
    from_date: Option<String>,
    to_date: Option<String>,
) -> AppResult<Vec<TransactionSummary>> {
    transaction::list(
        &state.db,
        page.unwrap_or(1),
        page_size.unwrap_or(50),
        from_date,
        to_date,
    )
    .await
}
