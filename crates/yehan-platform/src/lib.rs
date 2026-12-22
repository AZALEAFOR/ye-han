//! Windows platform layer. OWNER: A02.
//!
//! HARD RULES
//! - Never spawn `cmd.exe`, `powershell.exe`, `conhost.exe`, `wscript`, BAT/VBS, or
//!   any console program. Use `ShellExecuteExW` / `CreateProcessW` directly. Any
//!   `std::process::Command` must set `CREATE_NO_WINDOW` (tests included).
//! - Never write to the game directory or the reference launcher directory. Read-only access only.
//! - Never read credential stores (e.g. `*mpay*.db`), browser profiles or caches.
//! - All paths are `Path`/`OsStr` (wide APIs) — Chinese and spaces must work.
//! - The only URLs ever opened: `https://` URLs from a compile-time allowlist.

#[cfg(not(windows))]
compile_error!("yehan-platform only supports Windows");

mod install;
mod monitor;
mod net;
mod process;
mod shell;
mod shortcut;
mod signature;
mod sysinfo;
mod util;
mod webview;
mod window;

use std::path::{Path, PathBuf};
use std::time::Duration;

use yehan_core::contract::*;

pub use monitor::{
    EventSink, GameMonitor, LogTailer, MonitorOptions, MonitorWaiter, StageClassifier,
};
pub use net::{PROBE_HOST, PROBE_PORT};
pub use shell::{is_allowed_url, ALLOWED_URLS, WEBVIEW2_DOWNLOAD_URL};
pub use signature::SignatureVerdict;
pub use sysinfo::VersionStrings;
pub use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller;

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("没有找到可用的游戏程序")]
    GameMissing,
    #[error("启动失败：{0}")]
    Launch(String),
    #[error("不允许打开该地址")]
    UrlNotAllowed,
    #[error("系统调用失败：{0}")]
    Os(String),
}

pub type Result<T> = std::result::Result<T, PlatformError>;

pub const GAME_EXE: &str = "dwrg.exe";

/// Auto-detect, preferring `configured` (validated, never trusted blindly), then
/// running process, the installer's registry record, shortcuts, common paths. Read-only.
///
/// When nothing valid is found, the configured folder (with its issues) is
/// reported if one was given, else the first invalid candidate, else `Missing`.
pub fn detect_installation(configured: Option<&Path>) -> InstallationReport {
    install::detect_installation(configured)
}

/// Validate a user-picked directory (or a picked `dwrg.exe`, normalised to its folder).
pub fn validate_game_dir(dir: &Path) -> InstallationReport {
    install::validate_game_dir(dir)
}

/// Authenticode check via WinVerifyTrust; `true` only when valid AND the signer
/// subject's O= / CN= names a NetEase entity. Cached by (path, len, mtime).
pub fn is_netease_signed(path: &Path) -> bool {
    signature::verify(path) == SignatureVerdict::NetEase
}

/// Full verdict (NetEase / other signer / invalid), cached like `is_netease_signed`.
pub fn signature_verdict(path: &Path) -> SignatureVerdict {
    signature::verify(path)
}

/// Start the validated, NetEase-signed `dwrg.exe` with its folder as working dir.
/// No arguments, unchanged environment. When the program demands administrator rights
/// that 夜函 does not have, Windows shows its normal elevation prompt; the call then
/// blocks until the user answers. Worker threads only.
pub fn launch_direct(exe: &Path) -> Result<StartedBy> {
    process::launch_direct(exe)
}

/// How [`launch_direct`] started the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartedBy {
    CreateProcess,
    /// Through the Windows elevation (UAC) prompt.
    Elevation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: u32,
    pub exe: PathBuf,
    pub started_at: Option<Millis>,
}

/// Running processes whose image path equals `exe` (case-insensitive, normalised).
/// When `exe` is `None`, any process named `dwrg.exe`. Oldest first.
///
/// A `dwrg.exe` of the current logon session whose image path cannot be read (protected
/// or elevated process) counts as the wanted one: missing it would start a second client.
pub fn find_game_processes(exe: Option<&Path>) -> Vec<ProcInfo> {
    process::find_game_processes(exe)
}

/// Does `pid` own a visible, unowned, non-tool top-level window?
pub fn has_visible_window(pid: u32) -> bool {
    window::has_visible_window(pid)
}

/// Restore and bring to front the main window of `pid`. Returns false if none found
/// (or Windows refused the foreground change). Only call in response to a user click.
pub fn focus_process_window(pid: u32) -> bool {
    window::focus_first(&[pid])
}

/// Open a folder in Explorer (ShellExecuteExW "open"); a file path opens its folder.
pub fn reveal_in_explorer(path: &Path) -> Result<()> {
    shell::reveal_in_explorer(path)
}

/// Open an allow-listed https URL in the default browser; anything else → `UrlNotAllowed`.
pub fn open_allowed_url(url: &str) -> Result<()> {
    shell::open_allowed_url(url)
}

/// Start a user-picked GUI installer (`.exe`) via ShellExecuteExW "open", no
/// arguments. Returns once it has been started. The caller validates it first
/// (e.g. `exe_version_strings(..).product_name == "夜函"`).
pub fn launch_installer(path: &Path) -> Result<()> {
    shell::launch_installer(path)
}

/// `StringFileInfo` values (ProductName, CompanyName, FileDescription,
/// ProductVersion) of an executable. `None` when it has no version resource.
pub fn exe_version_strings(path: &Path) -> Option<VersionStrings> {
    sysinfo::exe_version_strings(path)
}

/// DNS + TCP connect to the NetEase update host, all within `timeout`.
pub fn probe_network(timeout: Duration) -> NetworkState {
    net::probe(PROBE_HOST, PROBE_PORT, timeout)
}

/// Same as `probe_network` against an arbitrary host (tests / diagnostics).
pub fn probe_host(host: &str, port: u16, timeout: Duration) -> NetworkState {
    net::probe(host, port, timeout)
}

/// Disable the browser context menu, form autofill and password saving of a WebView.
/// Call on the WebView's own thread (Tauri: inside `with_webview`).
pub fn harden_webview(controller: &ICoreWebView2Controller) -> Result<()> {
    webview::harden(controller).map_err(PlatformError::Os)
}

/// Tell a WebView whether it can be seen. Hidden: rendering stops, `document.hidden`
/// becomes true and the memory target is lowered. Same thread rule as above.
pub fn set_webview_visible(controller: &ICoreWebView2Controller, visible: bool) -> Result<()> {
    webview::set_visible(controller, visible).map_err(PlatformError::Os)
}

/// Installed Evergreen WebView2 runtime version, if any (registry, both hives).
pub fn webview2_version() -> Option<String> {
    sysinfo::webview2_version()
}

/// e.g. "Windows 10 Pro 22H2 (19045.6466)".
pub fn os_description() -> String {
    sysinfo::os_description()
}

/// Show a native Win32 message box (used when WebView2 is missing, before any webview exists).
pub fn native_error_box(title: &str, text: &str) {
    sysinfo::error_box(title, text)
}

/// Native Yes/No warning box; `true` when the user chose 「是」.
pub fn native_confirm_box(title: &str, text: &str) -> bool {
    sysinfo::yes_no_box(title, text)
}

/// Path of the game's own log file for an install (read-only use).
pub fn client_log_path(game_dir: &Path) -> PathBuf {
    game_dir.join("log.txt")
}
