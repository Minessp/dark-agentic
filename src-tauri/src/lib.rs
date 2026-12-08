mod ai;
mod db;
mod library;
mod tools;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let conn = db::open(&dir.join("hub.db"))?;
            app.manage(db::Db(std::sync::Mutex::new(conn)));
            ai::init_workdir();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            tools::detect_tools,
            ai::chat_send,
            library::list_channels,
            library::create_channel,
            library::delete_channel,
            library::list_molds,
            library::save_mold,
            library::delete_mold,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
