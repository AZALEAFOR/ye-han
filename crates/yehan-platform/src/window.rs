//! Top-level window lookup and user-initiated focusing.

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowLongW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SetForegroundWindow, ShowWindowAsync, GWL_EXSTYLE, GW_OWNER, SW_RESTORE, WS_EX_TOOLWINDOW,
};

struct EnumCtx<'a> {
    pids: &'a [u32],
    found: Vec<HWND>,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the address of the EnumCtx passed by `main_windows`, which
    // lives for the whole synchronous EnumWindows call.
    let ctx = unsafe { &mut *(lparam as *mut EnumCtx) };
    let mut pid = 0u32;
    // SAFETY: `hwnd` comes from EnumWindows; the remaining calls only query it.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        if !ctx.pids.contains(&pid) || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        if !GetWindow(hwnd, GW_OWNER).is_null() {
            return 1;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW != 0 {
            return 1;
        }
    }
    ctx.found.push(hwnd);
    1
}

/// Visible, unowned, non-tool top-level windows of `pids`, in Z order (topmost first).
pub(crate) fn main_windows(pids: &[u32]) -> Vec<HWND> {
    if pids.is_empty() {
        return Vec::new();
    }
    let mut ctx = EnumCtx {
        pids,
        found: Vec::new(),
    };
    // SAFETY: the callback only touches `ctx` through lparam during this call.
    unsafe {
        EnumWindows(Some(enum_proc), &mut ctx as *mut EnumCtx as LPARAM);
    }
    ctx.found
}

pub(crate) fn has_visible_window(pid: u32) -> bool {
    !main_windows(&[pid]).is_empty()
}

/// Restore (if minimised) and bring the first main window of `pids` to the front.
pub(crate) fn focus_first(pids: &[u32]) -> bool {
    let Some(&hwnd) = main_windows(pids).first() else {
        return false;
    };
    // SAFETY: `hwnd` was just enumerated; these calls tolerate a window that has
    // meanwhile been destroyed (they simply fail).
    unsafe {
        // Async: a hung client must not block our worker thread.
        if IsIconic(hwnd) != 0 {
            ShowWindowAsync(hwnd, SW_RESTORE);
        }
        let ok = SetForegroundWindow(hwnd) != 0;
        if !ok {
            tracing::warn!("SetForegroundWindow 未成功（系统前台限制）");
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_windows_for_unknown_pid() {
        assert!(!has_visible_window(0xFFFF_FFF0));
        assert!(!focus_first(&[]));
    }
}
