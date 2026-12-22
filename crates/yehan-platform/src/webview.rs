//! WebView2 settings that Tauri's window configuration does not expose.
//!
//! Every function must run on the thread that owns the WebView (Tauri's
//! `with_webview` guarantees that). Optional interfaces missing from an older
//! runtime are skipped: the page then simply keeps WebView2's defaults.

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, ICoreWebView2Settings4, ICoreWebView2_11, ICoreWebView2_19,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
};
use webview2_com::{ContextMenuRequestedEventHandler, ProcessFailedEventHandler};
use windows_core::Interface;

/// What is left of a WebView after one of its processes ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebViewFailure {
    /// The page is gone and shows an error; reloading brings it back.
    Page,
    /// The whole browser is gone; the WebView is closed and must be created anew.
    Browser,
}

/// `None` for what WebView2 gets over by itself: GPU, utility and frame processes are
/// restarted, and an unresponsive page is only slow (if it dies, its exit is reported).
fn failure(kind: COREWEBVIEW2_PROCESS_FAILED_KIND) -> Option<WebViewFailure> {
    match kind {
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => Some(WebViewFailure::Page),
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => Some(WebViewFailure::Browser),
        _ => None,
    }
}

pub(crate) fn on_failed(
    controller: &ICoreWebView2Controller,
    report: impl Fn(WebViewFailure) + 'static,
) -> Result<(), String> {
    let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: live event arguments on their own thread; `kind` is a valid local.
            unsafe { args.ProcessFailedKind(&mut kind)? };
            if let Some(failure) = failure(kind) {
                report(failure);
            }
        }
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: as in `harden`; the WebView keeps the handler alive.
    unsafe {
        controller
            .CoreWebView2()
            .and_then(|core| core.add_ProcessFailed(&handler, &mut token))
    }
    .map_err(|e| e.to_string())
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    };

    #[test]
    fn only_lost_pages_and_browsers_are_failures() {
        assert_eq!(
            failure(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED),
            Some(WebViewFailure::Page)
        );
        assert_eq!(
            failure(COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED),
            Some(WebViewFailure::Browser)
        );
        for harmless in [
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
            COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED,
        ] {
            assert_eq!(failure(harmless), None);
        }
    }
}
