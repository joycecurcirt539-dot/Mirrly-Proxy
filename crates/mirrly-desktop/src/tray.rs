//! Custom MirrlyUI system tray popup (LMB quick widget + RMB dark context menu)
//! and zero-idle WebView2 main window lifecycle management.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder,
    image::Image,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::{state::AppState, windows_os};

const TRAY_PNG: &[u8] = include_bytes!("../../../assets/icons/32x32.png");
const TRAY_ID: &str = "mirrly_tray";
pub const TRAY_POPUP_LABEL: &str = "tray_popup";

const WIDGET_WIDTH_LOGICAL: f64 = 300.0;
const WIDGET_HEIGHT_LOGICAL: f64 = 345.0;
const MENU_WIDTH_LOGICAL: f64 = 232.0;
const MENU_HEIGHT_LOGICAL: f64 = 340.0;

static LAST_SHOW_EPOCH_MS: AtomicU64 = AtomicU64::new(0);
static ACTIVE_TRAY_MODE: Mutex<Option<&'static str>> = Mutex::new(None);
static LAST_TOOLTIP: Mutex<Option<String>> = Mutex::new(None);
static LAST_ANCHOR_POS: Mutex<Option<(i32, i32)>> = Mutex::new(None);
static LAST_POPUP_SIZE: Mutex<(i32, i32)> = Mutex::new((0, 0));

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn normalized_mode(raw: &str) -> &'static str {
    if raw.eq_ignore_ascii_case("menu") {
        "menu"
    } else {
        "widget"
    }
}

fn default_size_for_mode(mode: &str) -> (f64, f64) {
    if mode == "menu" {
        (MENU_WIDTH_LOGICAL, MENU_HEIGHT_LOGICAL)
    } else {
        (WIDGET_WIDTH_LOGICAL, WIDGET_HEIGHT_LOGICAL)
    }
}

fn position_popup_win(
    win: &tauri::WebviewWindow,
    anchor: Option<(i32, i32)>,
    logical_w: f64,
    logical_h: f64,
) {
    let scale = win.scale_factor().unwrap_or(1.0);
    let phys_w = (logical_w * scale).round() as i32;
    let phys_h = (logical_h * scale).round() as i32;
    let (px, py) = windows_os::compute_tray_popup_position_for_anchor(anchor, phys_w, phys_h);
    let _ = win.set_position(PhysicalPosition::new(px, py));
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let icon = Image::from_bytes(TRAY_PNG)?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("Mirrly Proxy")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                match button {
                    MouseButton::Left => toggle_or_show_tray_popup(tray.app_handle(), "widget"),
                    MouseButton::Right => toggle_or_show_tray_popup(tray.app_handle(), "menu"),
                    _ => {}
                }
            }
        })
        .build(app)?;

    let state = app.state::<Arc<AppState>>();
    sync_tray_tooltip(app, &state);
    Ok(())
}

pub fn toggle_or_show_tray_popup(app: &AppHandle, raw_mode: &str) {
    let mode = normalized_mode(raw_mode);
    if let Some(win) = app.get_webview_window(TRAY_POPUP_LABEL) {
        let visible = win.is_visible().unwrap_or(false);
        let current_mode = *ACTIVE_TRAY_MODE.lock().expect("tray mode");
        if visible && current_mode == Some(mode) {
            hide_tray_popup(app);
            return;
        }
    }
    show_tray_popup(app, mode);
}

pub fn show_tray_popup(app: &AppHandle, raw_mode: &str) {
    let mode = normalized_mode(raw_mode);
    *ACTIVE_TRAY_MODE.lock().expect("tray mode") = Some(mode);
    LAST_SHOW_EPOCH_MS.store(now_epoch_ms(), Ordering::Relaxed);

    let anchor = windows_os::current_cursor_pos();
    *LAST_ANCHOR_POS.lock().expect("tray anchor") = anchor;

    let (def_w, def_h) = default_size_for_mode(mode);
    *LAST_POPUP_SIZE.lock().expect("tray sz") = (def_w.round() as i32, def_h.round() as i32);

    if let Some(win) = app.get_webview_window(TRAY_POPUP_LABEL) {
        let _ = win.set_size(LogicalSize::new(def_w, def_h));
        position_popup_win(&win, anchor, def_w, def_h);
        let _ = win.emit("mirrly://tray-mode", mode);
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }

    let url = format!("index.html?view=tray&mode={mode}");
    if let Ok(win) = WebviewWindowBuilder::new(app, TRAY_POPUP_LABEL, WebviewUrl::App(url.into()))
        .title("Mirrly Proxy Tray")
        .inner_size(def_w, def_h)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .background_color(tauri::window::Color(11, 14, 20, 255))
        .build()
    {
        if let Ok(hwnd) = win.hwnd() {
            windows_os::apply_tray_popup_window_style(hwnd.0 as isize);
        }
        position_popup_win(&win, anchor, def_w, def_h);
        let _ = win.show();
        let _ = win.set_focus();
    }
}

pub fn hide_tray_popup(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(TRAY_POPUP_LABEL) {
        let _ = win.hide();
    }
}

pub fn on_tray_popup_blur(app: &AppHandle) {
    // Ignore spurious Win32 taskbar handoff blur right after opening the popup.
    let elapsed = now_epoch_ms().saturating_sub(LAST_SHOW_EPOCH_MS.load(Ordering::Relaxed));
    if elapsed < 220 {
        return;
    }
    hide_tray_popup(app);
}

pub fn resize_and_reposition_tray_popup(app: &AppHandle, logical_w: f64, logical_h: f64) {
    let Some(win) = app.get_webview_window(TRAY_POPUP_LABEL) else {
        return;
    };
    if !win.is_visible().unwrap_or(true) {
        return;
    }
    let w = logical_w.clamp(210.0, 340.0);
    let h = logical_h.clamp(120.0, 560.0);
    let wi = w.round() as i32;
    let hi = h.round() as i32;
    {
        let mut last_sz = LAST_POPUP_SIZE.lock().expect("tray sz");
        if (last_sz.0 - wi).abs() <= 1 && (last_sz.1 - hi).abs() <= 1 {
            return;
        }
        *last_sz = (wi, hi);
    }
    let anchor = *LAST_ANCHOR_POS.lock().expect("tray anchor");
    let _ = win.set_size(LogicalSize::new(w, h));
    position_popup_win(&win, anchor, w, h);
}

pub fn refresh_tray_menu(app: &AppHandle, _lang: &str) {
    let state = app.state::<Arc<AppState>>();
    sync_tray_tooltip(app, &state);
    if let Some(win) = app.get_webview_window(TRAY_POPUP_LABEL) {
        let _ = win.emit("mirrly://tray-refresh", ());
    }
}

pub fn sync_tray_tooltip(app: &AppHandle, state: &AppState) {
    let (lang, active_mode, mt_port, s5_port) = {
        let g = state.config.lock().expect("cfg");
        (
            g.appearance.language.to_ascii_lowercase(),
            g.active_mode.clone(),
            g.mtproto_port,
            g.socks5_port,
        )
    };
    let tooltip = if active_mode == "VPN" {
        let phase = state.masque.snapshot().phase;
        if phase == "connected" {
            "Mirrly Proxy · WARP MASQUE".to_owned()
        } else if phase == "connecting" || phase == "reconnecting" {
            match lang.as_str() {
                "en" => "Mirrly Proxy · WARP connecting".to_owned(),
                "fa" => "Mirrly Proxy · در حال اتصال WARP".to_owned(),
                _ => "Mirrly Proxy · WARP подключение".to_owned(),
            }
        } else {
            match lang.as_str() {
                "en" => "Mirrly Proxy · WARP disconnected".to_owned(),
                "fa" => "Mirrly Proxy · WARP قطع است".to_owned(),
                _ => "Mirrly Proxy · WARP отключён".to_owned(),
            }
        }
    } else if state.proxy.is_running() {
        if active_mode == "SOCKS5" {
            format!("Mirrly Proxy · SOCKS5 :{s5_port}")
        } else {
            format!("Mirrly Proxy · MTProto :{mt_port}")
        }
    } else {
        match lang.as_str() {
            "en" => "Mirrly Proxy · Disconnected".to_owned(),
            "fa" => "Mirrly Proxy · قطع است".to_owned(),
            _ => "Mirrly Proxy · Отключён".to_owned(),
        }
    };

    let mut last = LAST_TOOLTIP.lock().expect("tray tip");
    if last.as_deref() == Some(tooltip.as_str()) {
        return;
    }
    *last = Some(tooltip.clone());
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_tooltip(Some(&tooltip));
    }
}

fn sanitize_nav_section(section: Option<&str>) -> Option<&'static str> {
    match section.map(str::trim) {
        Some("diagnostics") => Some("diagnostics"),
        Some("settings") => Some("settings"),
        Some("updates") => Some("updates"),
        Some("home") => Some("home"),
        _ => None,
    }
}

pub fn reopen_or_focus_window_with_nav(app: &AppHandle, nav: Option<&str>) {
    let valid_nav = sanitize_nav_section(nav);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        if let Some(sec) = valid_nav {
            let _ = win.emit("mirrly://navigate", sec);
        }
        return;
    }

    let url = match valid_nav {
        Some(sec) => format!("index.html?nav={sec}"),
        None => "index.html".to_owned(),
    };

    if let Ok(win) = WebviewWindowBuilder::new(app, "main", WebviewUrl::App(url.into()))
        .title("Mirrly TG Proxy")
        .inner_size(440.0, 740.0)
        .min_inner_size(390.0, 620.0)
        .resizable(true)
        .maximizable(true)
        .decorations(false)
        .background_color(tauri::window::Color(0, 0, 0, 255))
        .center()
        .build()
    {
        if let Ok(hwnd) = win.hwnd() {
            windows_os::apply_win11_rounded_corners(hwnd.0 as isize);
        }
        let _ = win.set_focus();
    }
}

pub fn reopen_or_focus_window(app: &AppHandle) {
    reopen_or_focus_window_with_nav(app, None);
}

pub fn open_main_and_navigate(app: &AppHandle, section: Option<String>) {
    hide_tray_popup(app);
    reopen_or_focus_window_with_nav(app, section.as_deref());
}

pub fn toggle_main_window(app: &AppHandle) {
    hide_tray_popup(app);
    if let Some(win) = app.get_webview_window("main") {
        let visible = win.is_visible().unwrap_or(false);
        let minimized = win.is_minimized().unwrap_or(false);
        if visible && !minimized {
            let _ = win.destroy();
            return;
        }
    }
    reopen_or_focus_window(app);
}
