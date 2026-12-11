mod audio;
mod backup;
mod commands;
mod jamendo;
mod lyrics;
mod mus;
mod store;

use tauri::Manager;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let root = app.path().app_data_dir()?;
            let store = store::Store::new(root)?;
            app.manage(audio::Player::spawn(app.handle().clone(), store.clone()));
            app.manage(store);
            app.manage(lyrics::Lyrics::default());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_library,
            commands::read_prefill,
            commands::read_image_b64,
            commands::import_track,
            commands::edit_track,
            commands::delete_track,
            commands::list_playlists,
            commands::save_playlist,
            commands::delete_playlist,
            commands::list_artists,
            commands::save_artist,
            commands::get_recents,
            commands::push_recent,
            commands::get_settings,
            commands::save_settings,
            commands::starter_set_status,
            commands::import_starter_set,
            commands::ensure_dir,
            commands::share_file,
            audio::load_track,
            audio::load_stream,
            audio::player_play,
            audio::player_pause,
            audio::player_stop,
            audio::player_seek,
            audio::player_volume,
            audio::active_playback,
            audio::get_playback_checkpoint,
            backup::export_backup,
            backup::import_backup,
            jamendo::jamendo_search,
            jamendo::jamendo_download,
            jamendo::jamendo_downloaded,
            lyrics::lookup_track_lyrics,
            lyrics::cancel_lyrics_request,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Offy");
}
