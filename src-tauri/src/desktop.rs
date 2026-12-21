//! Desktop shell behaviour. OWNER: A02.
//!
//! - single instance (plugin registered FIRST in `lib.rs` via
//!   [`register_single_instance`]): a second launch only restores + focuses the
//!   existing main window.
//! - tray icon with menu 「打开夜函」「退出」; left click / double click restores the
//!   window. If tray creation fails, the window stays visible and close always exits.
//! - close request: `close_to_tray && tray_ok` → hide to tray; otherwise quit.
//! - the main window starts hidden (`visible:false`) and is shown when the UI
//!   calls `ui_ready`, or after a 2.5 s safety timeout, whichever comes first.
//! - quitting never touches the game process.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Manager, Runtime, WebviewWindow, WindowEvent};

/// Label of the main window in `tauri.conf.json`.
pub const MAIN_WINDOW: &str = "main";
/// Id of the tray icon.
pub const TRAY_ID: &str = "yehan-tray";
/// Safety net: show the window even if the UI never reports `ui_ready`.
const SHOW_FALLBACK: Duration = Duration::from_millis(2500);

const MENU_OPEN: &str = "yehan-open";
const MENU_QUIT: &str = "yehan-quit";

/// Managed desktop state.
#[derive(Default)]
pub struct DesktopPrefs {
    /// User setting `CloseBehavior::Tray`.
    pub close_to_tray: AtomicBool,
    /// A tray icon was created successfully.
    pub tray_ok: AtomicBool,
    /// The main window has been shown at least once.
    shown: AtomicBool,
}

fn prefs<R: Runtime>(app: &AppHandle<R>) -> Option<tauri::State<'_, DesktopPrefs>> {
    app.try_state::<DesktopPrefs>()
}

fn main_window<R: Runtime>(app: &AppHandle<R>) -> Option<WebviewWindow<R>> {
    app.get_webview_window(MAIN_WINDOW)
}

/// Add the single-instance plugin. Call this FIRST on the builder, before any
/// other plugin: `desktop::register_single_instance(tauri::Builder::default())`.
pub fn register_single_instance<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
        reveal_main(app);
    }))
}

/// Called from the builder's `setup` hook.
pub fn setup<R: Runtime>(app: &mut App<R>) -> Result<(), Box<dyn std::error::Error>> {
    app.manage(DesktopPrefs::default());
    let handle = app.handle().clone();

    match build_tray(&handle) {
        Ok(()) => {
            if let Some(p) = prefs(&handle) {
                p.tray_ok.store(true, Ordering::SeqCst);
            }
        }
        Err(e) => tracing::warn!("托盘图标创建失败，关闭窗口将直接退出：{e}"),
    }

    if let Some(win) = main_window(&handle) {
        let h = handle.clone();
        win.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if should_hide_on_close(&h) {
                    api.prevent_close();
                    hide_window(&h);
                }
            }
        });
    } else {
        tracing::error!("找不到主窗口 `{MAIN_WINDOW}`");
    }

    // Show the window even if the UI never signals readiness.
    let h = handle.clone();
    std::thread::Builder::new()
        .name("yehan-show-fallback".into())
        .spawn(move || {
            std::thread::sleep(SHOW_FALLBACK);
            if prefs(&h).is_some_and(|p| !p.shown.load(Ordering::SeqCst)) {
                tracing::info!("界面未及时就绪，按超时显示窗口");
                show_first_time(&h);
            }
        })?;
    Ok(())
}

fn build_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, MENU_OPEN, "打开夜函", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit_item])?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("夜函")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_OPEN => reveal_main(app),
            MENU_QUIT => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => reveal_main(tray.app_handle()),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn should_hide_on_close<R: Runtime>(app: &AppHandle<R>) -> bool {
    prefs(app)
        .is_some_and(|p| p.close_to_tray.load(Ordering::SeqCst) && p.tray_ok.load(Ordering::SeqCst))
}

fn hide_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = main_window(app) {
        if let Err(e) = w.hide() {
            tracing::warn!("隐藏窗口失败：{e}");
        }
    }
}

fn show_first_time<R: Runtime>(app: &AppHandle<R>) {
    let Some(p) = prefs(app) else { return };
    if p.shown.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(w) = main_window(app) {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Restore, unminimize, show and focus the main window.
pub fn reveal_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(p) = prefs(app) {
        p.shown.store(true, Ordering::SeqCst);
    }
    if let Some(w) = main_window(app) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Hide the main window to the tray (no-op + reveal if the tray is unavailable).
pub fn hide_to_tray<R: Runtime>(app: &AppHandle<R>) {
    if tray_available(app) {
        hide_window(app);
    } else {
        reveal_main(app);
    }
}

/// Whether a tray icon exists right now.
pub fn tray_available<R: Runtime>(app: &AppHandle<R>) -> bool {
    prefs(app).is_some_and(|p| p.tray_ok.load(Ordering::SeqCst))
        && app.tray_by_id(TRAY_ID).is_some()
}

/// Mark the UI as painted: shows the window the first time (idempotent).
pub fn ui_ready<R: Runtime>(app: &AppHandle<R>) {
    show_first_time(app);
}

/// Apply the user's `CloseBehavior` (`true` = `Tray`).
pub fn set_close_to_tray<R: Runtime>(app: &AppHandle<R>, on: bool) {
    if let Some(p) = prefs(app) {
        p.close_to_tray.store(on, Ordering::SeqCst);
    }
}

/// The UI's own close button: same decision as the native close request —
/// hide to tray when enabled and a tray exists, otherwise quit.
pub fn request_close<R: Runtime>(app: &AppHandle<R>) {
    if should_hide_on_close(app) {
        hide_window(app);
    } else {
        quit(app);
    }
}

/// Quit the launcher (tray 「退出」). Never touches the game process.
pub fn quit<R: Runtime>(app: &AppHandle<R>) {
    app.exit(0);
}

/// Pre-flight before Tauri starts: if WebView2 is missing, show a native dialog
/// with repair guidance and return false (the caller exits cleanly).
pub fn preflight() -> bool {
    if yehan_platform::webview2_version().is_some() {
        return true;
    }
    let open = yehan_platform::native_confirm_box(
        "夜函",
        "夜函需要 Microsoft Edge WebView2 运行时才能显示界面。\n\n选择「是」打开微软官方下载页，安装后重新打开夜函。",
    );
    if open {
        if let Err(e) = yehan_platform::open_allowed_url(yehan_platform::WEBVIEW2_DOWNLOAD_URL) {
            yehan_platform::native_error_box("夜函", &format!("无法打开下载页：{e}"));
        }
    }
    false
}
