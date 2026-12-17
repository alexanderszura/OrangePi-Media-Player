mod arr;
mod database;
mod player;
mod update;

use std::sync::Mutex;
use tauri::Manager;
use tauri_plugin_updater::Builder;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let app_data = app.path().app_data_dir()?;

            std::fs::create_dir_all(&app_data)?;

            let db_path = app_data.join("pigeon.db");

            let conn = database::init_db(&db_path).expect("Failed to initialize database");

            app.manage(database::Database(Mutex::new(conn)));
            app.manage(player::ActivePlayer::default());

            Ok(())
        })
        .plugin(tauri_plugin_fs::init())
        .plugin(Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            database::set_watched_movie,
            database::set_watched_tv,
            database::get_multi_watch,
            database::get_latest_tv,
            database::get_watched_tv_season,
            database::get_latest_unfinished,
            database::get_latest_watched,
            database::get_app_config,
            database::save_app_config,
            arr::discover_local_arr_keys,
            arr::test_media_stack,
            arr::get_movie_media_status,
            arr::get_tv_season_status,
            arr::get_episode_media_status,
            arr::request_movie_download,
            arr::request_tv_download,
            arr::get_downloaded_library,
            arr::get_downloads_overview,
            arr::delete_downloaded_media,
            arr::cancel_active_download,
            arr::resolve_movie_stream,
            arr::resolve_tv_stream,
            arr::stop_media_stream,
            player::play_local_media,
            player::stop_external_player,
            player::mpv_toggle_pause,
            player::mpv_seek,
            player::mpv_set_volume,
            player::mpv_toggle_mute,
            player::mpv_set_audio_track,
            player::mpv_set_subtitle_track,
            update::check_device_update,
            update::update
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
