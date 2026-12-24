//! Desktop shell behaviour. OWNER: A02.
//!
//! - single instance (plugin registered FIRST in `lib.rs` via
//!   [`register_single_instance`]): a second launch only restores + focuses the
//!   existing main window.
//! - tray icon with menu 「打开夜函」, the first accounts (choosing one signs it in) and
//!   「退出」; left click / double click restores the window. If tray creation fails, the
//!   window stays visible and close always exits.
//! - close request: `close_to_tray && tray_ok` → hide to tray; otherwise quit.
//! - the main window starts hidden (`visible:false`) and is shown when the UI
//!   calls `ui_ready`, or after a 2.5 s safety timeout, whichever comes first.
//! - the window is built here (`create: false` in `tauri.conf.json`) after all state is
//!   registered, sized to the monitor's work area, and may only show the app's own pages.
//! - while it is hidden or minimised the WebView is told so (`yehan://visibility`).
//! - when the WebView's page or browser crashes, it is reloaded or the window rebuilt.
//! - quitting never touches the game process.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{
    App, AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Runtime, Url,
    WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry,
};
use yehan_core::contract::{ProfileId, ThemePref};
use yehan_platform::WebViewFailure;

use crate::{commands, runtime};

/// Label of the main window in `tauri.conf.json`.
pub const MAIN_WINDOW: &str = "main";
/// Id of the tray icon.
pub const TRAY_ID: &str = "yehan-tray";
/// Safety net: show the window even if the UI never reports `ui_ready`.
const SHOW_FALLBACK: Duration = Duration::from_millis(2500);

/// Payload `{ "visible": bool }`: hidden to tray / minimised, or back on screen.
pub const EV_VISIBILITY: &str = "yehan://visibility";

/// Behind the page while the window grows: `--ground` of the light theme (the dark one is in
/// `tauri.conf.json`).
const PAPER: Color = Color(242, 242, 246, 255);

/// A WebView that crashes more often than this within `CRASH_SPAN` will not recover.
const CRASHES: usize = 3;
const CRASH_SPAN: Duration = Duration::from_secs(120);

const MENU_OPEN: &str = "yehan-open";
const MENU_QUIT: &str = "yehan-quit";
/// Followed by the id of the account.
const MENU_LOGIN: &str = "yehan-login:";
/// As many accounts as the tray menu offers.
pub const TRAY_ACCOUNTS: usize = 5;

/// Managed desktop state.
#[derive(Default)]
pub struct DesktopPrefs {
    /// User setting `CloseBehavior::Tray`.
    pub close_to_tray: AtomicBool,
    /// A tray icon was created successfully.
    pub tray_ok: AtomicBool,
    /// The window is to be light, see `is_light`.
    light: AtomicBool,
    /// The accounts in the tray menu, with the text of their items.
    tray_accounts: Mutex<Vec<(ProfileId, String)>>,
    /// The present menu and the one before it, which may still be open.
    tray_menus: Mutex<[Option<Menu<Wry>>; 2]>,
    /// The main window has been shown at least once.
    shown: AtomicBool,
    /// Last state reported to the WebView (`true` = not visible).
    webview_hidden: AtomicBool,
    /// The window is being replaced; its disappearance is not the end.
    rebuilding: AtomicBool,
    crashes: Mutex<Vec<Instant>>,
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

/// Register the desktop state. Call before anything else in `setup`.
pub fn manage_state<R: Runtime>(app: &mut App<R>) {
    app.manage(DesktopPrefs::default());
}

/// Create window and tray. All other managed state must exist already: the page may call
/// commands as soon as the window has been built.
pub fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    create_window(&handle)?;

    match build_tray(&handle) {
        Ok(()) => {
            if let Some(p) = prefs(&handle) {
                p.tray_ok.store(true, Ordering::SeqCst);
            }
        }
        Err(e) => tracing::warn!("托盘图标创建失败，关闭窗口将直接退出：{e}"),
    }

    show_soon(&handle);
    Ok(())
}

/// Show the window even if the UI never signals readiness.
fn show_soon<R: Runtime>(app: &AppHandle<R>) {
    let h = app.clone();
    let spawned = std::thread::Builder::new()
        .name("yehan-show-fallback".into())
        .spawn(move || {
            std::thread::sleep(SHOW_FALLBACK);
            if prefs(&h).is_some_and(|p| !p.shown.load(Ordering::SeqCst)) {
                tracing::info!("界面未及时就绪，按超时显示窗口");
                show_first_time(&h);
            }
        });
    if spawned.is_err() {
        show_first_time(app);
    }
}

/// Is `t` one crash too many? Forgets the old ones.
fn too_many(crashes: &mut Vec<Instant>, t: Instant) -> bool {
    crashes.retain(|old| t.saturating_duration_since(*old) < CRASH_SPAN);
    crashes.push(t);
    crashes.len() > CRASHES
}

/// Runs inside the WebView's event: anything done to the WebView has to wait.
fn webview_failed(app: &AppHandle, failure: WebViewFailure) {
    tracing::error!("界面进程意外结束：{failure:?}");
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        let Some(p) = prefs(&app) else { return };
        let hopeless = {
            let mut crashes = p.crashes.lock().unwrap_or_else(PoisonError::into_inner);
            too_many(&mut crashes, Instant::now())
        };
        let done = match (hopeless, failure) {
            (true, _) => Err("界面反复意外结束。".to_string()),
            (false, WebViewFailure::Page) => main_window(&app)
                .ok_or("窗口已关闭。".to_string())
                .and_then(|w| w.reload().map_err(|e| e.to_string())),
            (false, WebViewFailure::Browser) => {
                p.rebuilding.store(true, Ordering::SeqCst);
                let built = rebuild_window(&app);
                p.rebuilding.store(false, Ordering::SeqCst);
                built
            }
        };
        if let Err(e) = done {
            tracing::error!("界面没有恢复：{e}");
            yehan_platform::native_error_box(
                "夜函",
                "界面无法继续显示，夜函将退出。\n\n正在运行的游戏不受影响，重新打开夜函即可。",
            );
            app.exit(1);
        }
    });
}

/// A WebView cannot outlive its browser process. Not on the main thread: that one has to
/// create the window meanwhile.
fn rebuild_window(app: &AppHandle) -> Result<(), String> {
    let p = prefs(app).ok_or("no state")?;
    let mut on_screen = true;
    if let Some(old) = main_window(app) {
        on_screen = old.is_visible().unwrap_or(true);
        old.destroy().map_err(|e| e.to_string())?;
        for _ in 0..50 {
            if main_window(app).is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    p.webview_hidden.store(false, Ordering::SeqCst);
    // In the tray it stays there; otherwise it appears once the page has been painted.
    p.shown.store(!on_screen, Ordering::SeqCst);
    create_window(app).map_err(|e| e.to_string())?;
    if on_screen {
        show_soon(app);
    } else {
        sync_visibility(app);
    }
    Ok(())
}

/// See `DesktopPrefs::rebuilding`.
pub fn rebuilding<R: Runtime>(app: &AppHandle<R>) -> bool {
    prefs(app).is_some_and(|p| p.rebuilding.load(Ordering::SeqCst))
}

fn create_window(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_WINDOW)
        .cloned()
        .ok_or("tauri.conf.json 缺少主窗口配置")?;
    let ground = ground(app, config.background_color);
    let mut builder = WebviewWindowBuilder::from_config(app, &config)?;
    if let Some(color) = ground {
        builder = builder.background_color(color);
    }
    let win = builder
        .devtools(cfg!(debug_assertions))
        .on_navigation(|url| {
            let ok = is_app_url(url);
            if !ok {
                // Scheme only: the address may be a dropped file's path.
                tracing::warn!("已阻止页面跳转（{}:）", url.scheme());
            }
            ok
        })
        .build()?;

    let h = app.clone();
    if let Err(e) = win.with_webview(move |w| {
        if let Err(e) = yehan_platform::harden_webview(&w.controller()) {
            tracing::warn!("WebView 设置未完全生效：{e}");
        }
        let watched =
            yehan_platform::on_webview_failed(&w.controller(), move |f| webview_failed(&h, f));
        if let Err(e) = watched {
            tracing::warn!("无法监视 WebView：{e}");
        }
    }) {
        tracing::warn!("无法访问 WebView：{e}");
    }
    let min = config
        .min_width
        .zip(config.min_height)
        .unwrap_or((0.0, 0.0));
    if let Err(e) = fit_to_monitor(&win, (config.width, config.height), min) {
        tracing::warn!("无法按屏幕调整窗口大小：{e}");
    }

    let h = app.clone();
    win.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } if should_hide_on_close(&h) => {
            api.prevent_close();
            hide_window(&h);
        }
        // Minimise and restore arrive as size changes.
        WindowEvent::Resized(_) => sync_visibility(&h),
        // The page hears of it by itself.
        WindowEvent::ThemeChanged(_) => runtime::apply_theme(&h),
        _ => {}
    });
    Ok(())
}

/// The page may only ever show the bundled app (in development also the dev server).
fn is_app_url(url: &Url) -> bool {
    match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost")) => true,
        ("http", Some("localhost")) => tauri::is_dev() && url.port() == Some(1420),
        _ => false,
    }
}

/// Room kept free around the window when it has to shrink (logical px, both sides).
const SCREEN_MARGIN: f64 = 24.0;

/// Logical (size, minimum size) for a work area of `area` logical px. Shrinks with the
/// aspect ratio kept; below `min` only if the screen itself is smaller than that.
fn fit_size(want: (f64, f64), min: (f64, f64), area: (f64, f64)) -> ((f64, f64), (f64, f64)) {
    let min = (min.0.min(area.0), min.1.min(area.1));
    let factor = ((area.0 - SCREEN_MARGIN) / want.0)
        .min((area.1 - SCREEN_MARGIN) / want.1)
        .clamp(0.0, 1.0);
    let size = (
        (want.0 * factor).floor().max(min.0),
        (want.1 * factor).floor().max(min.1),
    );
    (size, min)
}

/// Size and centre the (still hidden) window on the monitor the user is working on.
fn fit_to_monitor<R: Runtime>(
    win: &WebviewWindow<R>,
    want: (f64, f64),
    min: (f64, f64),
) -> tauri::Result<()> {
    let under_cursor = win
        .cursor_position()
        .and_then(|p| win.monitor_from_point(p.x, p.y))
        .ok()
        .flatten();
    let monitor = match under_cursor {
        Some(m) => m,
        None => match win.primary_monitor()? {
            Some(m) => m,
            None => return Ok(()),
        },
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let (aw, ah) = (area.size.width as f64, area.size.height as f64);
    let (size, min) = fit_size(want, min, (aw / scale, ah / scale));

    // Move first, so that the window has the target monitor's scale before it is sized.
    win.set_position(area.position)?;
    win.set_min_size(Some(LogicalSize::new(min.0, min.1)))?;
    win.set_size(PhysicalSize::new(
        (size.0 * scale).round() as u32,
        (size.1 * scale).round() as u32,
    ))?;
    let outer = win.outer_size()?;
    win.set_position(PhysicalPosition::new(
        area.position.x + (area.size.width as i32 - outer.width as i32) / 2,
        area.position.y + (area.size.height as i32 - outer.height as i32) / 2,
    ))
}

/// Tell WebView2 and the page whether the window can be seen. Always evaluated on the
/// main thread from the real window state, so concurrent hide/show calls cannot leave a
/// visible window with a sleeping WebView. Before the first show the WebView stays
/// awake: it has to paint and report `ui_ready`.
fn sync_visibility<R: Runtime>(app: &AppHandle<R>) {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (Some(p), Some(w)) = (prefs(&h), main_window(&h)) else {
            return;
        };
        if !p.shown.load(Ordering::SeqCst) {
            return;
        }
        let visible = w.is_visible().unwrap_or(true) && !w.is_minimized().unwrap_or(false);
        if p.webview_hidden.swap(!visible, Ordering::SeqCst) == !visible {
            return;
        }
        let _ = h.emit(EV_VISIBILITY, serde_json::json!({ "visible": visible }));
        let _ = w.with_webview(move |w| {
            if let Err(e) = yehan_platform::set_webview_visible(&w.controller(), visible) {
                tracing::warn!("WebView 可见状态未更新：{e}");
            }
        });
    });
}

fn tray_menu(app: &AppHandle, accounts: &[(ProfileId, String)]) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(app, &[&item(MENU_OPEN, "打开夜函")?])?;
    if !accounts.is_empty() {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        for (id, text) in accounts {
            // A single & would underline the next letter.
            menu.append(&item(
                &format!("{MENU_LOGIN}{id}"),
                &text.replace('&', "&&"),
            )?)?;
        }
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    menu.append(&item(MENU_QUIT, "退出")?)?;
    Ok(menu)
}

/// Offer these accounts in the tray menu, each with the text of its item.
pub fn set_tray_accounts(app: &AppHandle, accounts: Vec<(ProfileId, String)>) {
    let Some(p) = prefs(app) else { return };
    {
        let mut shown = p
            .tray_accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *shown == accounts {
            return;
        }
        *shown = accounts;
    }
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (Some(p), Some(tray)) = (prefs(&h), h.tray_by_id(TRAY_ID)) else {
            return;
        };
        let accounts = p
            .tray_accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let changed = tray_menu(&h, &accounts).and_then(|menu| {
            tray.set_menu(Some(menu.clone()))?;
            Ok(menu)
        });
        match changed {
            Ok(menu) => {
                let mut menus = p.tray_menus.lock().unwrap_or_else(PoisonError::into_inner);
                *menus = [Some(menu), menus[0].take()];
            }
            Err(e) => tracing::warn!("托盘菜单没有更新：{e}"),
        }
    });
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = tray_menu(app, &[])?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("夜函")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_OPEN => reveal_main(app),
            MENU_QUIT => quit(app),
            other => {
                if let Some(id) = other.strip_prefix(MENU_LOGIN) {
                    commands::login_from_tray(app, id.to_owned());
                }
            }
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
    let scale = app.primary_monitor()?.map_or(1.0, |m| m.scale_factor());
    builder = builder.icon(tray_icon(scale));
    builder.build(app)?;
    Ok(())
}

/// The icon in the size the notification area shows: scaled by Windows it loses its lines.
fn tray_icon(scale: f64) -> Image<'static> {
    match (16.0 * scale).round() as u32 {
        ..=16 => tauri::include_image!("icons/tray-16.png"),
        17..=20 => tauri::include_image!("icons/tray-20.png"),
        21..=24 => tauri::include_image!("icons/tray-24.png"),
        _ => tauri::include_image!("icons/32x32.png"),
    }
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
        sync_visibility(app);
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
        sync_visibility(app);
    }
}

/// An account needs the user, who may be in the game or anywhere else: let the taskbar
/// button blink. Never takes the focus.
pub fn call_attention<R: Runtime>(app: &AppHandle<R>) {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let shown = prefs(&h).is_some_and(|p| p.shown.load(Ordering::SeqCst));
        if let Some(Ok(window)) = main_window(&h).filter(|_| shown).map(|w| w.hwnd()) {
            yehan_platform::call_attention(window.0 as isize);
        }
    });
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

/// Is the main window on the screen, not in the tray or minimised?
pub fn on_screen<R: Runtime>(app: &AppHandle<R>) -> bool {
    main_window(app)
        .is_some_and(|w| w.is_visible().unwrap_or(true) && !w.is_minimized().unwrap_or(false))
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

/// Colour behind the page. `dark` is the one of `tauri.conf.json`.
fn ground<R: Runtime>(app: &AppHandle<R>, dark: Option<Color>) -> Option<Color> {
    if prefs(app).is_some_and(|p| p.light.load(Ordering::SeqCst)) {
        Some(PAPER)
    } else {
        dark
    }
}

/// Are 夜函's own windows light with this setting?
pub fn is_light(theme: ThemePref) -> bool {
    match theme {
        ThemePref::Dark => false,
        ThemePref::Light => true,
        ThemePref::System => yehan_platform::system_light(),
    }
}

/// Apply the outcome of `is_light` to the window; the page colours itself.
pub fn set_light<R: Runtime>(app: &AppHandle<R>, on: bool) {
    let changed = prefs(app).is_some_and(|p| p.light.swap(on, Ordering::SeqCst) != on);
    let (true, Some(win)) = (changed, main_window(app)) else {
        return;
    };
    let windows = &app.config().app.windows;
    let dark = windows.iter().find(|w| w.label == MAIN_WINDOW);
    let color = ground(app, dark.and_then(|w| w.background_color));
    if let Err(e) = win.set_background_color(color) {
        tracing::warn!("无法设置窗口底色：{e}");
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

#[cfg(test)]
mod tests {
    use super::*;

    const WANT: (f64, f64) = (960.0, 560.0);
    const MIN: (f64, f64) = (720.0, 450.0);

    #[test]
    fn window_size_fits_common_screens() {
        // 1920×1080 at 100 %, 40 px taskbar: full size.
        assert_eq!(fit_size(WANT, MIN, (1920.0, 1040.0)), (WANT, MIN));
        // 1366×768 at 125 %, 50 px taskbar; 1920×1080 at 200 %; 1280×720 at 100 %.
        for area in [(1092.8, 574.4), (960.0, 500.0), (1280.0, 680.0)] {
            let ((w, h), min) = fit_size(WANT, MIN, area);
            assert!(w <= area.0 && h <= area.1, "{w}×{h} in {area:?}");
            assert!(w >= MIN.0 && h >= MIN.1);
            assert!((w / h - WANT.0 / WANT.1).abs() < 0.01, "{w}×{h}");
            assert_eq!(min, MIN);
        }
        // Smaller than the minimum (1024×768 at 200 %): the screen wins.
        let area = (512.0, 344.0);
        assert_eq!(fit_size(WANT, MIN, area), (area, area));
    }

    #[test]
    fn a_webview_that_keeps_crashing_is_given_up() {
        let (mut crashes, t) = (Vec::new(), Instant::now());
        assert!(!(0..3).any(|_| too_many(&mut crashes, t)));
        assert!(too_many(&mut crashes, t + Duration::from_secs(60)));
        assert!(!too_many(&mut crashes, t + Duration::from_secs(150)));
    }

    #[test]
    fn only_app_pages_may_be_shown() {
        let ok = |s: &str| is_app_url(&s.parse().unwrap());
        assert!(ok("http://tauri.localhost/"));
        assert!(ok("tauri://localhost/index.html"));
        for bad in [
            "https://id5.163.com/",
            "file:///C:/x.html",
            "http://tauri.localhost.evil.com/",
            "http://localhost:8080/",
            "data:text/html,x",
            "other-app://open",
        ] {
            assert!(!ok(bad), "{bad}");
        }
    }
}
