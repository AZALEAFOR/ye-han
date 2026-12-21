//! Desktop shell behaviour. OWNER: A02.
//!
//! - single instance (plugin registered FIRST in `lib.rs`): a second launch only
//!   restores + focuses the existing main window.
//! - tray icon with menu 「打开夜函」「退出」; left click restores the window.
//!   If tray creation fails, the window stays visible and close always exits.
//! - close request: `CloseBehavior::Exit` → quit; `Tray` → hide to tray.
//! - the main window starts hidden (`visible:false`) and is shown when the UI
//!   calls `ui_ready`, or after a 2.5 s safety timeout, whichever comes first.
//! - quitting never touches the game process.

use tauri::{App, AppHandle, Runtime};

/// Called from the builder's `setup` hook.
pub fn setup<R: Runtime>(app: &mut App<R>) -> Result<(), Box<dyn std::error::Error>> {
    let _ = app;
    unimplemented!("A02")
}

/// Restore, unminimize, show and focus the main window.
pub fn reveal_main<R: Runtime>(app: &AppHandle<R>) {
    let _ = app;
    unimplemented!("A02")
}

/// Hide the main window to the tray (no-op + reveal if the tray is unavailable).
pub fn hide_to_tray<R: Runtime>(app: &AppHandle<R>) {
    let _ = app;
    unimplemented!("A02")
}

/// Whether a tray icon exists right now.
pub fn tray_available<R: Runtime>(app: &AppHandle<R>) -> bool {
    let _ = app;
    unimplemented!("A02")
}

/// Mark the UI as painted: shows the window the first time.
pub fn ui_ready<R: Runtime>(app: &AppHandle<R>) {
    let _ = app;
    unimplemented!("A02")
}

/// Pre-flight before Tauri starts: if WebView2 is missing, show a native dialog
/// with repair guidance and return false (the caller exits cleanly).
pub fn preflight() -> bool {
    unimplemented!("A02")
}
