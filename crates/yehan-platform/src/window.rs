//! Top-level window lookup and user-initiated focusing.

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FlashWindowEx, GetClassNameW, GetForegroundWindow, GetWindow,
    GetWindowLongW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    SetForegroundWindow, ShowWindow, ShowWindowAsync, FLASHWINFO, FLASHW_TRAY, GWL_EXSTYLE,
    GW_OWNER, HWND_MESSAGE, SW_RESTORE, SW_SHOWMINNOACTIVE, WS_EX_TOOLWINDOW,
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

/// Class of the window a game client exchanges messages with its launcher through; the
/// client's number follows (0 for the first one, counting up while others run).
const CLIENT_WINDOW: &str = "LHMW_FG_clientFGph55_i";

/// Which of several running clients `pid` is. `None` until it has opened that window.
pub(crate) fn client_instance(pid: u32) -> Option<u32> {
    let mut window: HWND = std::ptr::null_mut();
    // Far more message-only windows than any session has; ends the walk if one of them
    // vanishes meanwhile and it starts over.
    for _ in 0..20_000 {
        // SAFETY: walks the message-only windows; `window` came from the previous step.
        window = unsafe { FindWindowExW(HWND_MESSAGE, window, std::ptr::null(), std::ptr::null()) };
        if window.is_null() {
            return None;
        }
        let mut owner = 0u32;
        // SAFETY: valid out-pointer; a vanished window yields 0.
        unsafe { GetWindowThreadProcessId(window, &mut owner) };
        if owner != pid {
            continue;
        }
        let mut buf = [0u16; 64];
        // SAFETY: the buffer's length is passed along.
        let n = unsafe { GetClassNameW(window, buf.as_mut_ptr(), buf.len() as i32) };
        let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        if let Some(instance) = class
            .strip_prefix(CLIENT_WINDOW)
            .and_then(|n| n.parse().ok())
        {
            return Some(instance);
        }
    }
    None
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

pub(crate) fn call_attention(window: isize) {
    let hwnd = window as HWND;
    // SAFETY: every call tolerates a handle whose window is gone (it simply fails), and
    // `info` is a filled-in local.
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        if IsWindowVisible(hwnd) == 0 {
            ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
        }
        if GetForegroundWindow() == hwnd {
            return;
        }
        // A few flashes, not FLASHW_TIMERNOFG: that one would blink until the user comes.
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd,
            dwFlags: FLASHW_TRAY,
            uCount: 3,
            dwTimeout: 0,
        };
        FlashWindowEx(&info);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_windows_for_unknown_pid() {
        assert!(main_windows(&[0xFFFF_FFF0]).is_empty());
        assert_eq!(client_instance(0xFFFF_FFF0), None);
        assert!(!focus_first(&[]));
        call_attention(0);
    }
}
