//! Diagnostics. OWNER: A05.
//!
//! - `init_logging` installs a global `tracing` subscriber writing to
//!   `<log_dir>/yehan.YYYY-MM-DD.log`, rotating daily and by size (2 MiB),
//!   keeping 7 files. Every line passes through `redact` BEFORE it is written.
//! - Release builds never write to stdout/stderr (there is no console).
//! - `export_bundle` writes a user-chosen .zip with redacted logs + report JSON.
//!   It never includes the database.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use yehan_core::contract::*;

#[derive(Debug, thiserror::Error)]
pub enum DiagError {
    #[error("日志目录不可用：{0}")]
    Io(String),
}

/// Keeps the background writer alive; drop flushes.
pub struct LogGuard {
    // A05
}

/// Install the global subscriber. Safe to call once; later calls return an error.
pub fn init_logging(log_dir: &Path) -> Result<LogGuard, DiagError> {
    let _ = log_dir;
    unimplemented!("A05")
}

/// Remove sensitive material from one log line:
/// - query strings and fragments of URLs (`?…`, `#…`) → `?<redacted>`
/// - tokens / long base64-ish or hex runs (>= 24 chars) → `<token>`
/// - phone numbers (CN mobile 1[3-9]\d{9}) → `<phone>`
/// - e-mail addresses → `<email>`
/// - long digit runs (>= 7) → `<n>`
/// - Windows user profile segment `C:\Users\<name>\` → `C:\Users\<user>\`
/// Idempotent: `redact(redact(x)) == redact(x)`.
pub fn redact(line: &str) -> Cow<'_, str> {
    let _ = line;
    unimplemented!("A05")
}

/// Last `limit` lines across the newest log files, parsed and redacted.
pub fn recent_lines(log_dir: &Path, limit: usize) -> Vec<LogLine> {
    let _ = (log_dir, limit);
    unimplemented!("A05")
}

/// Write `<dest>` (.zip): redacted logs + `report.json`. Returns the final path.
pub fn export_bundle(log_dir: &Path, report: &DiagnosticsReport, dest: &Path) -> Result<PathBuf, DiagError> {
    let _ = (log_dir, report, dest);
    unimplemented!("A05")
}
