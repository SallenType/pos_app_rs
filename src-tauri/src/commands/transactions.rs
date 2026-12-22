use crate::{
    error::AppResult,
    models::transaction::{
        NewTransaction, Transaction, TransactionHistoryPage, TransactionListFilter,
    },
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
pub async fn get_order_payment(
    state: State<'_, AppState>,
    order_id: String,
) -> AppResult<Option<Transaction>> {
    transaction::get_order_payment(&state.db, &order_id).await
}

#[tauri::command]
pub async fn list_transactions(
    state: State<'_, AppState>,
    filter: Option<TransactionListFilter>,
) -> AppResult<TransactionHistoryPage> {
    transaction::list_history(&state.db, filter.unwrap_or_default()).await
}
