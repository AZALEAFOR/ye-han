//! Windows platform layer. OWNER: A02.
//!
//! HARD RULES
//! - Never spawn `cmd.exe`, `powershell.exe`, `conhost.exe`, `wscript`, BAT/VBS, or
//!   any console program. Use `ShellExecuteExW` / `CreateProcessW` directly. Any
//!   `std::process::Command` must set `CREATE_NO_WINDOW` (tests included).
//! - Never write to the game directory or the reference launcher directory.
//! - Never read other programs' credential stores, browser profiles or caches.
//! - All paths are `Path`/`OsStr` (wide APIs) — Chinese and spaces must work.
//! - The only URLs ever opened: `https://` URLs from a compile-time allowlist.

#[cfg(not(windows))]
compile_error!("yehan-platform only supports Windows");

mod install;
mod installer;
mod monitor;
mod net;
mod process;
mod relaunch;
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
pub use relaunch::Signal;
pub use shell::{is_allowed_url, ElevateError, ALLOWED_URLS, WEBVIEW2_DOWNLOAD_URL};
pub use signature::SignatureVerdict;
pub use sysinfo::VersionStrings;
pub use webview::WebViewFailure;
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

/// Open `path` so that nobody can change, replace or delete it while the returned handle
/// lives, then check its signature afresh; `None` unless it is NetEase's.
///
/// Call it immediately before starting or loading the file with administrator rights and
/// drop the handle afterwards: a check without the hold would leave a gap in which any
/// program of the user could swap the file. Reads the whole file, so not on the UI thread.
pub fn hold_netease_signed(path: &Path) -> Option<std::fs::File> {
    signature::hold_netease_signed(path)
}

/// Whether two paths lead to the same file or folder: equal once normalised, or both exist
/// and are one on disk (folder junctions, `subst` drives, 8.3 names, hard links).
pub fn same_file(a: &Path, b: &Path) -> bool {
    util::same_file(a, b)
}

/// Start 夜函's own program file with administrator rights (Windows shows its prompt).
/// Returns the process id. Worker threads only.
pub fn start_self_elevated(exe: &Path, args: &str) -> std::result::Result<u32, ElevateError> {
    shell::start_self_elevated(exe, args)
}

/// Full path of the program `pid` runs, when Windows lets us see it.
pub fn process_image(pid: u32) -> Option<PathBuf> {
    process::image_path(pid)
}

/// Block until `pid` has ended (immediately when it cannot be opened).
pub fn wait_for_exit(pid: u32) {
    process::wait_for_exit(pid)
}

/// The same with a limit; `false` when it still runs.
pub fn wait_for_exit_within(pid: u32, patience: Duration) -> bool {
    relaunch::wait_for_exit_within(pid, patience)
}

/// Does any process run this program file?
pub fn is_running(program: &Path) -> bool {
    process::is_running(program)
}

/// How a program that was started turned out, see [`Signal::wait`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    /// It says so itself.
    Works,
    Ended,
    /// It runs, but has not said anything.
    Silent,
}

/// Let process `pid` bring its window to the front. Only counts while 夜函 itself is there.
pub fn let_come_forward(pid: u32) {
    relaunch::let_come_forward(pid)
}

/// Tell Explorer that a program file has been replaced, so that it shows the new icon.
pub fn program_changed(program: &Path) {
    relaunch::program_changed(program)
}

/// Correct the version Windows lists for the installed `product`, if `program` is the
/// installed one. Returns whether it was changed.
pub fn note_installed_version(product: &str, program: &Path, version: &str) -> bool {
    relaunch::note_installed_version(product, program, version)
}

/// Does process `pid` run as the same Windows user as this one? `None` when it cannot be
/// told (the process has ended, or Windows does not let us look at it).
pub fn same_user(pid: u32) -> Option<bool> {
    process::same_user(pid)
}

/// Wait until no other process runs this process's own program file. `true` when none is
/// left, `false` after `timeout`. One of our session that Windows does not let us look at
/// (e.g. with administrator rights) counts as ours when its file name is the same.
pub fn wait_for_helpers(timeout: Duration) -> bool {
    process::wait_for_helpers(timeout)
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
/// or elevated process) counts as the wanted one.
pub fn find_game_processes(exe: Option<&Path>) -> Vec<ProcInfo> {
    process::find_game_processes(exe)
}

/// Restore and bring to front the main window of `pid`. Returns false if none found
/// (or Windows refused the foreground change). Only call in response to a user click.
pub fn focus_process_window(pid: u32) -> bool {
    window::focus_first(&[pid])
}

/// Point the user to our own top-level window through its taskbar button, never taking the
/// focus. A window hidden to the tray has no button, so it is shown minimised first (the
/// caller restores it when the user comes). Does nothing for the foreground window.
pub fn call_attention(window: isize) {
    window::call_attention(window)
}

/// Open a folder in Explorer (ShellExecuteExW "open"); a file path opens its folder.
pub fn reveal_in_explorer(path: &Path) -> Result<()> {
    shell::reveal_in_explorer(path)
}

/// Open an allow-listed https URL in the default browser; anything else → `UrlNotAllowed`.
pub fn open_allowed_url(url: &str) -> Result<()> {
    shell::open_allowed_url(url)
}

/// Is this program file an NSIS installer? (Its uninstaller is not.) Judged by content.
pub fn is_installer(path: &Path) -> bool {
    installer::is_installer(path)
}

/// Start a user-picked installer of 夜函 (`.exe`) via ShellExecuteExW "open" with
/// `/P /UPDATE /R`: only a progress window, over the installed version, and 夜函 starts
/// again afterwards. Returns once it has been started. The caller validates it first
/// (`is_installer` and `exe_version_strings(..).product_name == "夜函"`).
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

/// Have `report` called whenever the page or the whole browser of a WebView has died. It
/// runs on the WebView's thread, inside the event. Same thread rule as above.
pub fn on_webview_failed(
    controller: &ICoreWebView2Controller,
    report: impl Fn(WebViewFailure) + 'static,
) -> Result<()> {
    webview::on_failed(controller, report).map_err(PlatformError::Os)
}

/// Installed Evergreen WebView2 runtime version, if any (registry, both hives).
pub fn webview2_version() -> Option<String> {
    sysinfo::webview2_version()
}

/// e.g. "Windows 10 Pro 22H2 (19045.6466)".
pub fn os_description() -> String {
    sysinfo::os_description()
}

/// Does Windows show its apps in light colours (设置 › 个性化 › 颜色)?
pub fn system_light() -> bool {
    sysinfo::system_light()
}

/// Show a native Win32 message box (used when WebView2 is missing, before any webview exists).
pub fn native_error_box(title: &str, text: &str) {
    sysinfo::error_box(title, text)
}

/// Native Yes/No warning box; `true` when the user chose 「是」.
pub fn native_confirm_box(title: &str, text: &str) -> bool {
    sysinfo::yes_no_box(title, text)
}

/// Path of the log a client writes (read-only use). `instance`: 0 for the first client,
/// counting up while others run (多开).
pub fn client_log_path(game_dir: &Path, instance: u32) -> PathBuf {
    match instance {
        0 => game_dir.join("log.txt"),
        n => game_dir.join(format!("log_inst{n}.txt")),
    }
}
