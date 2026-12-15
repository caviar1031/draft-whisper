mod agent_install;
mod commands;
mod native_file;

use std::sync::Mutex;

use dw_core::{start_sync_server, DraftWhisperEngine, StoragePaths};
use tauri::{Emitter, Manager};

use crate::commands::AppState;

#[cfg(target_os = "macos")]
use objc2_app_kit::NSWindow;
#[cfg(target_os = "macos")]
use window_vibrancy::{apply_vibrancy, NSVisualEffectMaterial};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let log_level = if cfg!(debug_assertions) {
                log::LevelFilter::Info
            } else {
                log::LevelFilter::Warn
            };
            app.handle().plugin(
                tauri_plugin_log::Builder::default()
                    .level(log_level)
                    .build(),
            )?;

            // Initialize shared core engine with Tauri-resolved directories.
            // Do NOT attach `with_event_hook` here so desktop UI saves never echo back
            // as remote CoreEvents; external `dw` CLI / `dw mcp` notifications arrive
            // exclusively over the local live-sync socket.
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("Failed to resolve app_data_dir: {e}"))?;
            let cache_dir = app.path().app_cache_dir().ok();
            let paths = StoragePaths::from_tauri_dirs(data_dir, cache_dir);
            let engine = DraftWhisperEngine::new(paths);

            let app_handle = app.handle().clone();
            let store_for_sync = engine.store().clone();
            let sync_handle = tauri::async_runtime::block_on(async move {
                match start_sync_server(store_for_sync, move |event| {
                    let _ = app_handle.emit("dw:core-event", &event);
                })
                .await
                {
                    Ok(handle) => Some(handle),
                    Err(err) => {
                        log::warn!("Failed to start local live-sync server: {err}");
                        None
                    }
                }
            });

            app.manage(AppState {
                engine,
                sync_handle: Mutex::new(sync_handle),
            });

            // ===== macOS 动态毛玻璃 (Vibrancy) =====
            #[cfg(target_os = "macos")]
            if let Some(window) = app.get_webview_window("main") {
                apply_vibrancy(
                    &window,
                    NSVisualEffectMaterial::UnderWindowBackground,
                    None,
                    Some(16.0),
                )
                .expect("apply_vibrancy 仅支持 macOS");

                let ns_window_ptr = window
                    .ns_window()
                    .expect("Failed to get NSWindow pointer for setup");
                // SAFETY:
                // - `ns_window_ptr` 由 Tauri 返回，指向当前窗口的有效 NSWindow 实例，
                //   且在 setup 阶段窗口已经创建并完成布局。
                // - 调用发生在应用 `setup` 回调中（主线程），满足 NSWindow / AppKit 的
                //   MainThreadOnly 约束。
                // - `setTitlebarAppearsTransparent:` 是 NSWindow 的属性 setter，不会并发
                //   修改窗口结构或触发重入，调用期间窗口对象不会被释放。
                let ns_window: &NSWindow = unsafe { &*(ns_window_ptr as *const NSWindow) };
                ns_window.setTitlebarAppearsTransparent(true);
            }

            #[cfg(debug_assertions)]
            if let Some(window) = app.get_webview_window("main") {
                window.open_devtools();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::tts_generate,
            commands::tts_preview_voice_clone,
            commands::tts_preview_voice,
            commands::tts_test,
            commands::tts_read_audio,
            commands::tts_delete_audio_files,
            native_file::tts_copy_to_clipboard,
            native_file::tts_show_in_finder,
            native_file::tts_drag_file,
            commands::tts_list_projects,
            commands::tts_create_project,
            commands::tts_delete_project,
            commands::save_voice_sample,
            commands::delete_voice_sample,
            commands::save_api_key,
            commands::load_api_key,
            commands::delete_api_key,
            commands::migrate_legacy_api_key,
            commands::dw_get_settings,
            commands::dw_save_settings,
            commands::dw_get_project,
            commands::dw_save_project,
            commands::dw_list_voice_designs,
            commands::dw_save_voice_designs,
            commands::dw_list_voice_samples,
            commands::dw_save_voice_samples,
            commands::dw_migrate_legacy_storage,
            commands::dw_count_api_config_references,
            commands::dw_reassign_api_config_references,
            commands::dw_clear_voice_sample_references,
            commands::dw_clear_voice_resource_references,
            commands::dw_get_agent_info,
            commands::dw_install_cli,
            commands::dw_uninstall_cli,
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<AppState>() {
                if let Ok(mut guard) = state.sync_handle.lock() {
                    let _ = guard.take();
                }
            }
        }
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } = event
        {
            if let Some(window) = app_handle.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }
    });
}
