//! ShellExecuteExW wrappers: allow-listed URLs, Explorer, installer, elevated start.

use std::path::Path;

use windows_sys::Win32::Foundation::{GetLastError, ERROR_CANCELLED};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::util::{wide, with_com_thread};
use crate::{PlatformError, Result};

/// https URLs the launcher may ever open. Entries ending in `/` are prefixes;
/// others must match exactly.
pub const ALLOWED_URLS: &[&str] = &[
    "https://id5.163.com/",
    "https://go.microsoft.com/fwlink/p/?LinkId=2124703",
    "https://developer.microsoft.com/microsoft-edge/webview2/",
];

/// The WebView2 Evergreen bootstrapper download page.
pub const WEBVIEW2_DOWNLOAD_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

pub fn is_allowed_url(url: &str) -> bool {
    if url.is_empty()
        || url.len() > 2048
        || url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '"' || c == '\\')
    {
        return false;
    }
    ALLOWED_URLS.iter().any(|allowed| {
        if allowed.ends_with('/') {
            url.starts_with(allowed)
        } else {
            url == *allowed
        }
    })
}

/// `ShellExecuteExW(open, file)` on a private COM thread, synchronous, no error UI.
pub(crate) fn shell_open(file: &std::ffi::OsStr) -> Result<()> {
    execute(file, None).map_err(PlatformError::Os)
}

/// Start a program whose manifest demands administrator rights. Windows shows its own
/// elevation prompt; returns when the user has answered it.
pub(crate) fn start_elevated(exe: &Path, dir: &Path) -> Result<()> {
    execute(exe.as_os_str(), Some(dir)).map_err(PlatformError::Launch)
}

fn execute(file: &std::ffi::OsStr, dir: Option<&Path>) -> std::result::Result<(), String> {
    let file = wide(file);
    let dir = dir.map(wide);
    let verb = wide("open");
    let res = with_com_thread(move || {
        // SAFETY: zeroed POD; cbSize set below as required.
        let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.lpDirectory = dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
        sei.nShow = SW_SHOWNORMAL;
        // SAFETY: `verb`/`file`/`dir` are NUL-terminated and live until the call returns;
        // SEE_MASK_NOCLOSEPROCESS is not set, so no process handle is returned to close.
        let ok = unsafe { ShellExecuteExW(&mut sei) };
        // SAFETY: reads the thread's last error, set by the call directly above.
        if ok == 0 && unsafe { GetLastError() } == ERROR_CANCELLED {
            Err("你没有允许 Windows 的权限提示".to_string())
        } else if ok == 0 {
            Err(crate::util::last_error_text("系统未能打开目标"))
        } else {
            Ok(())
        }
    });
    res.unwrap_or_else(|| Err("无法创建系统调用线程".into()))
}

pub(crate) fn open_allowed_url(url: &str) -> Result<()> {
    if !is_allowed_url(url) {
        return Err(PlatformError::UrlNotAllowed);
    }
    shell_open(std::ffi::OsStr::new(url))
}

pub(crate) fn reveal_in_explorer(path: &Path) -> Result<()> {
    let dir = if path.is_file() {
        path.parent()
    } else {
        Some(path)
    };
    let Some(dir) = dir.filter(|d| d.is_dir()) else {
        return Err(PlatformError::Os("文件夹不存在".into()));
    };
    shell_open(dir.as_os_str())
}

pub(crate) fn launch_installer(path: &Path) -> Result<()> {
    let is_exe = path
        .extension()
        .map(|e| e.to_string_lossy().eq_ignore_ascii_case("exe"))
        .unwrap_or(false);
    if !is_exe || !path.is_file() {
        return Err(PlatformError::Launch(
            "安装程序不存在或不是可执行文件".into(),
        ));
    }
    shell_open(path.as_os_str()).map_err(|e| match e {
        PlatformError::Os(m) => PlatformError::Launch(m),
        other => other,
    })
}
