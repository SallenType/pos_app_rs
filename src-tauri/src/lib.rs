mod commands;
mod db;
mod error;
mod models;
mod repositories;
mod services;
mod state;

use state::AppState;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Lokasi: %APPDATA%\com.fallen.pos_app\pos.db
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;

            let pool = tauri::async_runtime::block_on(db::init(dir.join("pos.db")))?;
            app.manage(AppState { db: pool });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::products::list_products,
            commands::products::query_products,
            commands::products::get_product_stock,
            commands::products::low_stock_products,
            commands::products::stock_in,
            commands::products::stock_out,
            commands::products::create_product,
            commands::products::get_product,
            commands::products::update_product,
            commands::products::adjust_stock,
            commands::products::stock_opname,
            commands::products::inventory_history,
            commands::products::delete_product,
            commands::categories::create_category,
            commands::categories::list_categories,
            commands::categories::query_categories,
            commands::categories::get_category,
            commands::categories::update_category,
            commands::categories::delete_category,
            commands::dining_tables::create_dining_table,
            commands::dining_tables::get_dining_table,
            commands::dining_tables::list_dining_tables,
            commands::dining_tables::update_dining_table,
            commands::dining_tables::set_dining_table_active,
            commands::orders::create_order,
            commands::orders::get_order,
            commands::orders::list_orders,
            commands::orders::list_open_orders,
            commands::orders::add_order_item,
            commands::orders::transition_order_status,
            commands::orders::cancel_order,
            commands::orders::transition_order_item_status,
            commands::orders::cancel_order_item,
            commands::kitchen::list_kitchen_queue,
            commands::settings::get_store_settings,
            commands::settings::update_store_settings,
            commands::settings::list_discounts,
            commands::settings::create_discount,
            commands::settings::update_discount,
            commands::settings::set_discount_active,
            commands::payments::preview_order_payment,
            commands::payments::list_selectable_discounts,
            commands::payments::pay_order,
            commands::payments::close_order_unpaid,
            commands::transactions::create_transaction,
            commands::transactions::get_transaction,
            commands::transactions::get_order_payment,
            commands::transactions::list_transactions,
        ])
        .run(tauri::generate_context!())
        .expect("gagal menjalankan aplikasi Tauri");
}
