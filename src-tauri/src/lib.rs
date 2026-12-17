mod ai;
mod chat;
mod connectors;
mod db;
mod google;
mod ideas;
mod library;
mod mcp;
mod media;
mod pipeline;
mod publish;
mod secrets;
mod studio;
mod tools;

use std::path::PathBuf;
use tauri::Manager;

/// %APPDATA%\com.darkhub.app: database, channel kits, rendered videos.
pub fn data_dir(app: &tauri::AppHandle) -> PathBuf {
    app.path().app_data_dir().expect("app data dir")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let conn = db::open(&dir.join("hub.db"))?;
            app.manage(db::Db(std::sync::Mutex::new(conn)));
            ai::init_workdir();
            chat::cleanup_orphaned(app.handle());
            pipeline::resume_unfinished(app.handle());
            publish::start_scheduled_watcher(app.handle());
            if let Err(e) = mcp::start(app.handle()) {
                eprintln!("MCP server off: {e}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            tools::detect_tools,
            chat::chat_list,
            chat::chat_create,
            chat::chat_set_model,
            chat::chat_compact,
            chat::chat_delete,
            chat::chat_messages,
            chat::chat_send,
            chat::chat_save_attachment,
            chat::chat_unqueue,
            chat::chat_stop,
            chat::chat_slash_commands,
            ai::list_models,
            secrets::get_settings,
            secrets::save_setting,
            connectors::list_connectors,
            connectors::list_connector_models,
            connectors::test_connector,
            library::list_channels,
            library::create_channel,
            library::delete_channel,
            library::list_molds,
            library::save_mold,
            library::delete_mold,
            studio::generate_identity,
            studio::undo_identity,
            studio::save_identity,
            studio::generate_kit,
            studio::connect_channel,
            studio::apply_branding,
            studio::get_vault,
            studio::save_vault,
            ideas::hunt_ideas,
            ideas::list_ideas,
            ideas::list_niches,
            ideas::delete_niche,
            ideas::clear_niches,
            pipeline::create_videos,
            pipeline::retry_video,
            pipeline::list_videos,
            pipeline::update_video_meta,
            pipeline::delete_video,
            publish::publish_video,
            publish::sync_analytics,
            publish::dashboard,
            publish::list_playlists,
            publish::create_playlist,
            publish::add_to_playlist,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
