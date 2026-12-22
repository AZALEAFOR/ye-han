//! WebView2 settings that Tauri's window configuration does not expose.
//!
//! Every function must run on the thread that owns the WebView (Tauri's
//! `with_webview` guarantees that). Optional interfaces missing from an older
//! runtime are skipped: the page then simply keeps WebView2's defaults.

use webview2_com::ContextMenuRequestedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, ICoreWebView2Settings4, ICoreWebView2_11, ICoreWebView2_19,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows_core::Interface;

/// No browser context menu, no form autofill, no "save password" prompt.
pub(crate) fn harden(controller: &ICoreWebView2Controller) -> Result<(), String> {
    // SAFETY: COM calls on a live controller, on its owning thread (see module docs);
    // the out-token is a valid local.
    let run = || -> windows_core::Result<()> {
        unsafe {
            let core = controller.CoreWebView2()?;
            let settings = core.Settings()?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
                s4.SetIsGeneralAutofillEnabled(false)?;
                s4.SetIsPasswordAutosaveEnabled(false)?;
            }
            // Most settings only apply from the *next* top-level navigation, and the
            // first one has already been requested here. The event works immediately.
            if let Ok(core11) = core.cast::<ICoreWebView2_11>() {
                let mut token = 0i64;
                core11.add_ContextMenuRequested(
                    &ContextMenuRequestedEventHandler::create(Box::new(|_, args| match args {
                        Some(args) => args.SetHandled(true),
                        None => Ok(()),
                    })),
                    &mut token,
                )?;
            }
            Ok(())
        }
    };
    run().map_err(|e| e.to_string())
}

/// Stop / resume rendering and let the browser processes give memory back while hidden.
/// Scripts keep running (throttled), so state events are not lost.
pub(crate) fn set_visible(
    controller: &ICoreWebView2Controller,
    visible: bool,
) -> Result<(), String> {
    // SAFETY: as in `harden`.
    let run = || -> windows_core::Result<()> {
        unsafe {
            controller.SetIsVisible(visible)?;
            if let Ok(core19) = controller.CoreWebView2()?.cast::<ICoreWebView2_19>() {
                core19.SetMemoryUsageTargetLevel(if visible {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                })?;
            }
            Ok(())
        }
    };
    run().map_err(|e| e.to_string())
}
