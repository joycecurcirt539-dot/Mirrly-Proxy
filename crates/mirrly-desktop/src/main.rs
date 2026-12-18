#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cloudflare;
mod commands;
mod config;
mod engine;
mod history;
mod logs;
mod state;
mod timer_schedule;
mod tray;
mod updater;
mod windows_os;

use std::{fs, io::Read, sync::Arc};

use tauri::{
    Manager, RunEvent, WindowEvent,
    http::{Response, StatusCode, header::CONTENT_TYPE},
};

use crate::{
    state::AppState,
    windows_os::InstanceCheck,
};

fn main() {
    if std::env::args().any(|a| a == "--grant-uwp-loopback") {
        let code = match mirrly_uwp::grant_unigram_loopback() {
            Ok(_) => 0,
            Err(err) => {
                eprintln!("grant_unigram_loopback failed: {err}");
                1
            }
        };
        std::process::exit(code);
    }

    let start_minimized_flag = std::env::args().any(|a| a == "--minimized");

    let _single_instance_guard = match windows_os::acquire_single_instance() {
        InstanceCheck::Primary(guard) => guard,
        InstanceCheck::AlreadyRunning => {
            if !start_minimized_flag {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    rt.block_on(windows_os::signal_existing_instance_to_wake());
                }
            }
            return;
        }
    };

    let app_state = AppState::initialize();
    let cfg_start_min = app_state
        .config
        .lock()
        .expect("cfg")
        .system
        .start_minimized;
    let should_start_minimized = start_minimized_flag || cfg_start_min;
    let wallpaper_root = app_state.data_dir.join("wallpapers");

    let builder = tauri::Builder::default()
        .manage(Arc::clone(&app_state))
        .register_uri_scheme_protocol("mirrlylocal", move |_ctx, req| {
            serve_custom_wallpaper(&wallpaper_root, req)
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_dashboard_state,
            commands::update_config,
            commands::regenerate_secret,
            commands::set_active_mode,
            commands::start_proxy,
            commands::stop_proxy,
            commands::warm_proxy_pool,
            commands::reset_proxy_sockets,
            commands::start_auto_calibration,
            commands::cancel_auto_calibration,
            commands::reset_auto_calibration_cache,
            commands::get_auto_calibration_status,
            commands::get_engine_settings_json,
            commands::start_masque,
            commands::stop_masque,
            commands::recover_masque,
            commands::get_masque_account,
            commands::masque_register_free,
            commands::masque_bind_license,
            commands::masque_unbind_license,
            commands::masque_refresh_account,
            commands::masque_import_secret,
            commands::masque_export_secret,
            commands::masque_clear_account,
            commands::connect_telegram_deep_link,
            commands::copy_text_to_clipboard,
            commands::open_external_url,
            commands::open_app_data_folder,
            commands::set_sleep_timer,
            commands::get_session_history,
            commands::clear_session_history,
            commands::get_logs,
            commands::clear_logs,
            commands::export_logs,
            commands::ping_worker_domain,
            commands::probe_transport_health,
            commands::run_network_diagnostics,
            commands::get_uwp_loopback_status,
            commands::grant_uwp_loopback_exemption,
            commands::add_or_update_worker,
            commands::remove_worker,
            commands::get_cloudflare_status,
            commands::start_cloudflare_oauth,
            commands::set_cloudflare_api_token,
            commands::logout_cloudflare,
            commands::cloudflare_list_accounts,
            commands::cloudflare_list_workers,
            commands::cloudflare_deploy_worker,
            commands::cloudflare_delete_worker,
            commands::pick_and_install_custom_wallpaper,
            commands::pick_custom_svg_file,
            commands::check_for_updates,
            commands::snake_init,
            commands::snake_set_walls_kill,
            commands::snake_step,
            commands::snake_reset,
            commands::window_minimize,
            commands::window_close_to_tray,
            commands::tray_get_window_state,
            commands::tray_open_main,
            commands::tray_toggle_main_window,
            commands::tray_hide_popup,
            commands::tray_resize_popup,
            commands::tray_exit_app,
        ])
        .setup(move |app| {
            tray::setup_tray(app.handle())?;

            if let Some(win) = app.get_webview_window("main") {
                if should_start_minimized {
                    // Immediately destroy WebView2 when launching minimized so idle tray overhead is zero.
                    let _ = win.destroy();
                } else if let Ok(hwnd) = win.hwnd() {
                    windows_os::apply_win11_rounded_corners(hwnd.0 as isize);
                }
            }

            let wake_handle = app.handle().clone();
            windows_os::spawn_wake_listener(Arc::new(move || {
                let h = wake_handle.clone();
                let h_inner = wake_handle.clone();
                let _ = h.run_on_main_thread(move || {
                    tray::reopen_or_focus_window(&h_inner);
                });
            }));

            state::spawn_background_supervisors(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == tray::TRAY_POPUP_LABEL {
                match event {
                    WindowEvent::Focused(false) => {
                        tray::on_tray_popup_blur(window.app_handle());
                    }
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        tray::hide_tray_popup(window.app_handle());
                    }
                    _ => {}
                }
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let st = app.state::<Arc<AppState>>();
                let min_to_tray = st.config.lock().expect("cfg").system.minimize_to_tray;
                if min_to_tray {
                    // Allow closing the WebView2 window while RunEvent::ExitRequested keeps tray alive.
                    let _ = api;
                } else {
                    st.stop_proxy_sync();
                    let s2 = Arc::clone(&st);
                    tauri::async_runtime::block_on(async move {
                        let _ = s2.masque.stop().await;
                    });
                    app.exit(0);
                }
            }
        });

    let app = builder
        .build(tauri::generate_context!())
        .expect("failed to build Mirrly TG Proxy desktop app");

    app.run(|_app, event| {
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                // Keep daemon + tray alive when WebView2 window is destroyed to save resources.
                api.prevent_exit();
            }
        }
    });
}

fn serve_custom_wallpaper(
    wallpaper_root: &std::path::Path,
    request: tauri::http::Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let raw_name = request.uri().path().trim_start_matches('/');
    if raw_name.is_empty() || raw_name.contains("..") || raw_name.contains('/') || raw_name.contains('\\') {
        return Response::builder()
            .status(StatusCode::FORBIDDEN)
            .body(Vec::new())
            .unwrap();
    }
    let candidate = wallpaper_root.join(raw_name);
    let (Ok(canon_root), Ok(canon_file)) = (fs::canonicalize(wallpaper_root), fs::canonicalize(&candidate)) else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new())
            .unwrap();
    };
    if !canon_file.starts_with(&canon_root) {
        return Response::builder()
            .status(StatusCode::FORBIDDEN)
            .body(Vec::new())
            .unwrap();
    }

    let mut data = Vec::new();
    let Ok(mut file) = fs::File::open(&canon_file) else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new())
            .unwrap();
    };
    if file.read_to_end(&mut data).is_err() {
        return Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .body(Vec::new())
            .unwrap();
    }

    let ext = canon_file
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, mime)
        .body(data)
        .unwrap()
}
