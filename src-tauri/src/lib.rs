mod commands;
mod core;
mod models;
mod sticky_notes;

use commands::alta::*;
use commands::alta::database::DatabaseManager;
use commands::cbm::commands::*;
use commands::tracking::commands::*;
use commands::tracking::embed::*;
use commands::alta::matcher::HSCodeMatcher;
use commands::excel::*;
use commands::exchange::commands::{exchange_cn_parity, exchange_latest};
use commands::file_utils::open_file_with_default_app;
use commands::icon_extractor::extract_icon;
use commands::installed_apps::get_installed_apps;
use commands::revcal::commands::*;
use commands::shipping::shipping_track_lookup;
use commands::system_tools::*;
use commands::tax::*;
use commands::translate::commands::{
    translate_abort, translate_clear_history, translate_delete_history,
    translate_get_provider_status, translate_list_history, translate_run,
    translate_save_provider,
};
use commands::update_history::commands::*;
use commands::ups_dpd::commands::*;
use commands::updater::*;
use commands::usage_stats::*;
use commands::user_tools::*;
use log::info;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tauri::Manager;
use tokio::sync::Notify;

/// 应用状态
pub struct AppState {
    pub db: Arc<Mutex<DatabaseManager>>,
    pub matcher: Arc<Mutex<HSCodeMatcher>>,
    pub db_path: Arc<Mutex<PathBuf>>,
    /// revcal 公开接口客户端（全局复用连接池，避免每码重新 TLS 握手）
    pub revcal_client: Arc<commands::revcal::api::RevCalClient>,
    pub revcal_cancel: Arc<AtomicBool>,
    pub revcal_cancel_notify: Arc<Notify>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 初始化日志，设置日志级别
    env_logger::Builder::from_default_env()
        .filter_level(log::LevelFilter::Info)
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            info!("初始化应用...");

            // On Windows, the taskbar button is backed by a native window icon,
            // which is separate from the executable/installer shortcut icon.
            // Explicitly apply the bundled default ICO at startup.
            #[cfg(target_os = "windows")]
            {
                if let (Some(icon), Some(window)) =
                    (app.default_window_icon().cloned(), app.get_webview_window("main"))
                {
                    window.set_icon(icon)?;
                } else {
                    log::warn!("Windows main window or bundled application icon is unavailable");
                }
            }

            // 获取应用数据目录
            let app_data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to get app data directory");

            // 确保目录存在
            std::fs::create_dir_all(&app_data_dir)
                .expect("Failed to create app data directory");

            // 数据库路径
            let db_path = app_data_dir.join("alta_cache.db");
            info!("数据库路径: {:?}", db_path);

            // 初始化数据库
            let db_manager = DatabaseManager::new(&db_path)
                .expect("Failed to initialize database");
            let db = Arc::new(Mutex::new(db_manager));

            // 初始化匹配器
            let matcher = Arc::new(Mutex::new(HSCodeMatcher::new(db.clone())));

            // 创建应用状态
            let revcal_client = Arc::new(
                commands::revcal::api::RevCalClient::new()
                    .expect("Failed to create revcal client"),
            );
            let state = AppState {
                db,
                matcher,
                db_path: Arc::new(Mutex::new(db_path)),
                revcal_client,
                revcal_cancel: Arc::new(AtomicBool::new(false)),
                revcal_cancel_notify: Arc::new(Notify::new()),
            };

            // 设置状态
            app.manage(state);
            app.manage(sticky_notes::NoteWindowManager::new());
            app.manage(commands::translate::commands::TranslateRunState::default());

            if let Err(error) = sticky_notes::register_global_shortcuts(app.handle()) {
                log::warn!("注册 Todo 全局快捷键失败: {}", error);
            }

            info!("应用初始化完成");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            query_hs_code,
            update_alta_database,
            check_alta_update,
            batch_process_excel,
            get_database_info,
            download_template,
            test_database_connection,
            test_alta_connection,
            // Tax commands
            tax_exact_search,
            tax_fuzzy_search,
            tax_batch_query,
            tax_batch_query_codes,
            tax_export_code_results,
            tax_download_template,
            tax_calc_estimate,
            tax_calc_batch,
            tax_calc_template,
            tax_check_update,
            tax_get_data_stats,
            tax_get_update_events,
            tax_clear_update_events,
            tax_has_local_data,
            tax_get_local_version,
            tax_download_update,
            tax_import_preview,
            tax_preview_lookup,
            tax_verify_signed_review,
            tax_read_ni_review,
            tax_has_signed_review_trust_key,
            tax_open_url,
            tax_update_single_row,
            // CBM commands
            cbm_calculate,
            cbm_loading_estimate,
            cbm_batch,
            cbm_template,
            // Tracking commands
            tracking_batch_query,
            commands::tracking::evergreen::tracking_evergreen_query,
            commands::tracking::cul::tracking_cul_query,
            commands::tracking::slg::tracking_slg_query,
            commands::tracking::nnsl::tracking_nnsl_query,
            commands::tracking::one::tracking_one_query,
            commands::tracking::apify::tracking_hpl_available_at,
            commands::tracking::apify::tracking_apify_query,
            tracking_export_results,
            tracking_embed_open,
            tracking_embed_set_bounds,
            tracking_embed_set_visible,
            tracking_embed_reload,
            tracking_embed_back,
            tracking_embed_close,
            // Shipping commands
            shipping_track_lookup,
            // Exchange commands
            exchange_latest,
            exchange_cn_parity,
            // Update history commands
            get_update_sessions,
            get_update_details,
            clear_update_history,
            // RevCal commands
            revcal_search,
            revcal_batch_search,
            revcal_cancel_batch,
            revcal_read_excel_codes,
            revcal_export_excel,
            // Excel commands
            process_excel_file,
            get_excel_config,
            save_excel_config,
            // UPS/DPD commands
            process_ups_dpd_file,
            get_template_config,
            save_template_config,
            validate_template_file,
            reset_to_default_template,
            // Updater commands
            check_for_updates,
            load_update_settings,
            save_update_settings,
            update_last_check_time,
            get_current_version,
            get_platform_info,
            download_update,
            install_update,
            restart_app,
            quit_app,
            // File utils commands
            open_file_with_default_app,
            // System tools commands
            get_system_tools,
            launch_system_tool,
            check_tool_available,
            // User tools commands
            get_all_tools,
            add_user_tool,
            update_user_tool,
            delete_user_tool,
            reorder_tools,
            launch_custom_tool,
            get_recent_programs,
            record_program_launch,
            // Icon extractor commands
            extract_icon,
            // Installed apps commands
            get_installed_apps,
            // Todo commands
            sticky_notes::load_sticky_notes,
            sticky_notes::save_sticky_notes,
            sticky_notes::save_todo_widget_layout,
            sticky_notes::detach_note_window,
            sticky_notes::attach_note_window,
            sticky_notes::update_note_window_state,
            sticky_notes::set_desktop_mode,
            sticky_notes::start_window_dragging,
            sticky_notes::toggle_pin_all_notes,
            sticky_notes::show_hide_all_notes,
            sticky_notes::toggle_todo_widget_visibility,
            sticky_notes::show_todo_widget_and_focus_input,
            sticky_notes::toggle_todo_widget_pin,
            // Usage stats commands
            usage_record,
            usage_summary,
            // Translate commands
            translate_run,
            translate_abort,
            translate_get_provider_status,
            translate_save_provider,
            translate_list_history,
            translate_delete_history,
            translate_clear_history,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
