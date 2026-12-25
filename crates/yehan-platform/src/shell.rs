//! ShellExecuteExW wrappers: allow-listed URLs, Explorer, installer, elevated start.

use std::path::Path;

use windows_sys::Win32::Foundation::{GetLastError, ERROR_CANCELLED};
use windows_sys::Win32::System::Threading::GetProcessId;
use windows_sys::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::util::{wide, with_com_thread};
use crate::{PlatformError, Result};

/// https URLs the launcher may ever open. Entries ending in `/` are prefixes;
/// others must match exactly.
pub const ALLOWED_URLS: &[&str] = &[
    "https://id5.163.com/",
    // The notice about the end of the channel 果盘 (`yehan_core::providers`).
    "https://www.233leyuan.com/post-detail/2135918434438127616",
    "https://go.microsoft.com/fwlink/p/?LinkId=2124703",
    "https://developer.microsoft.com/microsoft-edge/webview2/",
    // The pages with new versions of 夜函.
    concat!(env!("CARGO_PKG_HOMEPAGE"), "/releases"),
    concat!(env!("CARGO_PKG_REPOSITORY"), "/releases"),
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
    shell_open_with(file, "")
}

fn shell_open_with(file: &std::ffi::OsStr, args: &str) -> Result<()> {
    let (file, args, verb) = (wide(file), wide(args), wide("open"));
    let res = with_com_thread(move || {
        // SAFETY: zeroed POD; cbSize set below as required.
        let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.lpParameters = args.as_ptr();
        sei.nShow = SW_SHOWNORMAL;
        // SAFETY: `verb`/`file`/`args` are NUL-terminated and live until the call returns;
        // SEE_MASK_NOCLOSEPROCESS is not set, so no process handle is returned to close.
        if unsafe { ShellExecuteExW(&mut sei) } != 0 {
            return Ok(());
        }
        // SAFETY: reads the thread's last error, set by the call directly above.
        Err(if unsafe { GetLastError() } == ERROR_CANCELLED {
            "你没有允许 Windows 的权限提示".to_string()
        } else {
            crate::util::last_error_text("系统未能打开目标")
        })
    });
    res.unwrap_or_else(|| Err("无法创建系统调用线程".into()))
        .map_err(PlatformError::Os)
}

/// Why a program could not be started with administrator rights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevateError {
    /// The user answered 「否」 in the Windows prompt.
    Declined,
    Failed(String),
}

/// Start `exe args` with administrator rights through the Windows prompt and return
/// its process id. Blocks until the user has answered.
pub(crate) fn start_self_elevated(
    exe: &Path,
    args: &str,
) -> std::result::Result<u32, ElevateError> {
    let (file, args, verb) = (wide(exe.as_os_str()), wide(args), wide("runas"));
    let res = with_com_thread(move || {
        // SAFETY: zeroed POD; cbSize set below as required.
        let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.lpParameters = args.as_ptr();
        sei.nShow = SW_SHOWNORMAL;
        // SAFETY: the strings are NUL-terminated and live until the call returns.
        if unsafe { ShellExecuteExW(&mut sei) } == 0 {
            // SAFETY: reads the thread's last error, set by the call directly above.
            return Err(if unsafe { GetLastError() } == ERROR_CANCELLED {
                ElevateError::Declined
            } else {
                ElevateError::Failed(crate::util::last_error_text("系统未能启动程序"))
            });
        }
        let process = crate::util::OwnedHandle::new(sei.hProcess)
            .ok_or_else(|| ElevateError::Failed("系统没有返回进程".into()))?;
        // SAFETY: valid process handle owned above.
        Ok(unsafe { GetProcessId(process.raw()) })
    });
    res.unwrap_or_else(|| Err(ElevateError::Failed("无法创建系统调用线程".into())))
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
    // Only a progress window, over the installed version, and 夜函 starts again afterwards.
    shell_open_with(path.as_os_str(), "/P /UPDATE /R").map_err(|e| match e {
        PlatformError::Os(m) => PlatformError::Launch(m),
        other => other,
    })
}
