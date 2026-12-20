mod commands;
mod db;
mod error;
mod models;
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
            commands::products::create_product,
            commands::products::delete_product,
        ])
        .run(tauri::generate_context!())
        .expect("gagal menjalankan aplikasi Tauri");
}