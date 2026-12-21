//! Diagnostics. OWNER: A05.
//!
//! - `init_logging` installs a global `tracing` subscriber writing to
//!   `<log_dir>/yehan.YYYY-MM-DD.log`, rotating daily and by size (2 MiB),
//!   keeping 7 files. Every line passes through `redact` BEFORE it is written.
//! - Release builds never write to stdout/stderr (there is no console).
//! - `export_bundle` writes a user-chosen .zip with redacted logs + report JSON.
//!   It never includes the database.
//!
//! Timestamps: every line starts with an RFC 3339 **UTC** timestamp with an
//! explicit `Z` (tracing-subscriber's `SystemTime` timer), and the daily file
//! boundary is the UTC date. This deliberately avoids the `time` crate's
//! local-offset lookup (unsound/refused in multi-threaded processes) and any
//! time-zone guessing; for China (UTC+8) the file switches at 08:00 local.
//! The UI may convert `LogLine::at` to local time for display.
//!
//! Line format (parsed back by `recent_lines`):
//! `2026-12-22T08:00:00.123456Z  INFO yehan_store: message key=value`

use std::borrow::Cow;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use yehan_core::contract::*;

mod redact;
pub mod rolling;

use rolling::RollingFiles;

#[derive(Debug, thiserror::Error)]
pub enum DiagError {
    #[error("日志目录不可用：{0}")]
    Io(String),
}

fn io_err(e: io::Error) -> DiagError {
    DiagError::Io(e.to_string())
}

type Shared = Arc<Mutex<RollingFiles>>;

fn lock(shared: &Shared) -> MutexGuard<'_, RollingFiles> {
    shared.lock().unwrap_or_else(|p| p.into_inner())
}

/// Keeps the background writer alive; drop flushes.
pub struct LogGuard {
    files: Shared,
}

impl LogGuard {
    /// Directory the logs are written to.
    pub fn log_dir(&self) -> PathBuf {
        lock(&self.files).dir().to_path_buf()
    }
}

impl Drop for LogGuard {
    fn drop(&mut self) {
        let _ = lock(&self.files).flush();
    }
}

/// `MakeWriter` that redacts each formatted event and appends it to the
/// rolling files. Each event is buffered by its `EventWriter` and written in
/// one piece when the writer is dropped, so lines are never interleaved.
#[derive(Clone)]
pub struct RedactingWriter {
    files: Shared,
}

impl RedactingWriter {
    /// A writer over `dir` with explicit limits (used by `init_logging` and tests).
    pub fn new(dir: &Path, max_bytes: u64, max_files: usize) -> io::Result<Self> {
        Ok(RedactingWriter {
            files: Arc::new(Mutex::new(RollingFiles::new(dir, max_bytes, max_files)?)),
        })
    }
}

pub struct EventWriter {
    buf: Vec<u8>,
    files: Shared,
}

impl Write for EventWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for EventWriter {
    fn drop(&mut self) {
        if self.buf.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(&self.buf);
        let mut out = String::with_capacity(text.len());
        for line in text.split_inclusive('\n') {
            out.push_str(&redact(line));
        }
        // Nowhere to report a failed log write (no console): drop it.
        let _ = lock(&self.files).write_at(&rolling::utc_date_now(), out.as_bytes());
    }
}

impl<'a> MakeWriter<'a> for RedactingWriter {
    type Writer = EventWriter;
    fn make_writer(&'a self) -> EventWriter {
        EventWriter {
            buf: Vec::new(),
            files: self.files.clone(),
        }
    }
}

/// `info` for every `yehan*` target (all 夜函 crates), `warn` for everything else.
pub fn default_filter() -> Targets {
    Targets::new()
        .with_target("yehan", LevelFilter::INFO)
        .with_default(LevelFilter::WARN)
}

/// Install the global subscriber. Safe to call once; later calls return an error.
pub fn init_logging(log_dir: &Path) -> Result<LogGuard, DiagError> {
    let writer = RedactingWriter::new(log_dir, rolling::MAX_FILE_BYTES, rolling::MAX_FILES)
        .map_err(io_err)?;
    let files = writer.files.clone();
    let layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_target(true)
        .with_writer(writer);
    let subscriber = tracing_subscriber::registry()
        .with(default_filter())
        .with(layer);
    tracing::subscriber::set_global_default(subscriber)
        .map_err(|_| DiagError::Io("日志已初始化".into()))?;
    Ok(LogGuard { files })
}

/// Remove sensitive material from one log line:
/// - query strings and fragments of URLs (`?…`, `#…`) → `?<redacted>`
/// - tokens / long base64-ish or hex runs (>= 24 chars) → `<token>`
/// - phone numbers (CN mobile 1[3-9]\d{9}) → `<phone>`
/// - e-mail addresses → `<email>`
/// - long digit runs (>= 7) → `<n>`
/// - Windows user profile segment `C:\Users\<name>\` → `C:\Users\<user>\`
///
/// Idempotent: `redact(redact(x)) == redact(x)`. Details in `redact.rs`.
pub fn redact(line: &str) -> Cow<'_, str> {
    redact::redact(line)
}

const LEVELS: [&str; 5] = ["TRACE", "DEBUG", "INFO", "WARN", "ERROR"];

fn looks_like_target(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':' || c == '-')
}

/// Parse one line of our format. Malformed lines become a `LogLine` with empty
/// `at`/`level`/`target` and the (redacted) text as message.
pub fn parse_line(line: &str) -> LogLine {
    let line = line.trim_end_matches(['\r', '\n']);
    let malformed = || LogLine {
        at: String::new(),
        level: String::new(),
        target: String::new(),
        message: redact(line).into_owned(),
    };
    let Some((at, rest)) = line.split_once(' ') else {
        return malformed();
    };
    let at_ok = at.len() >= 20
        && at.as_bytes()[..4].iter().all(u8::is_ascii_digit)
        && at.contains('T')
        && at.ends_with('Z');
    if !at_ok {
        return malformed();
    }
    let rest = rest.trim_start();
    let (level, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    if !LEVELS.contains(&level) {
        return malformed();
    }
    // Optional span context precedes the target: `span{a=1}: other: target: msg`.
    let mut remaining = rest;
    let mut target = "";
    while let Some((head, tail)) = remaining.split_once(": ") {
        if head.contains('{') {
            remaining = tail;
            continue;
        }
        if looks_like_target(head) {
            target = head;
            remaining = tail;
        }
        break;
    }
    if target.is_empty() {
        remaining = rest;
    }
    LogLine {
        at: at.to_string(),
        level: level.to_string(),
        target: target.to_string(),
        message: redact(remaining).into_owned(),
    }
}

/// Last `limit` lines across the newest log files, parsed and redacted.
/// Files are read newest first; the result is in chronological order
/// (oldest of the returned lines first). Blank lines are skipped; malformed
/// lines are kept with empty `at`/`level`/`target`.
pub fn recent_lines(log_dir: &Path, limit: usize) -> Vec<LogLine> {
    let mut out: Vec<LogLine> = Vec::new();
    if limit == 0 {
        return out;
    }
    for path in rolling::list_log_files(log_dir).iter().rev() {
        let Ok(bytes) = fs::read(path) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        for line in text.lines().rev() {
            if line.trim().is_empty() {
                continue;
            }
            out.push(parse_line(line));
            if out.len() >= limit {
                out.reverse();
                return out;
            }
        }
    }
    out.reverse();
    out
}

fn canonical_or_self(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn redact_file(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        out.push_str(&redact(line));
    }
    Ok(out)
}

fn write_zip(
    file: fs::File,
    log_dir: &Path,
    report: &DiagnosticsReport,
) -> Result<fs::File, DiagError> {
    use zip::write::SimpleFileOptions;
    let zip_err = |e: zip::result::ZipError| DiagError::Io(e.to_string());
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut zw = zip::ZipWriter::new(file);
    for path in rolling::list_log_files(log_dir) {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.to_ascii_lowercase().ends_with(".db") {
            continue; // never, even if a future naming scheme matched
        }
        let Ok(content) = redact_file(&path) else {
            continue;
        };
        zw.start_file(format!("logs/{name}"), opts)
            .map_err(zip_err)?;
        zw.write_all(content.as_bytes()).map_err(io_err)?;
    }
    let json = serde_json::to_vec_pretty(report).map_err(|e| DiagError::Io(e.to_string()))?;
    zw.start_file("report.json", opts).map_err(zip_err)?;
    zw.write_all(&json).map_err(io_err)?;
    zw.finish().map_err(zip_err)
}

fn write_and_publish(
    tmp: &Path,
    dest: &Path,
    log_dir: &Path,
    report: &DiagnosticsReport,
) -> Result<(), DiagError> {
    let file = fs::File::create(tmp).map_err(io_err)?;
    let file = write_zip(file, log_dir, report)?;
    file.sync_all().map_err(io_err)?;
    drop(file);
    fs::rename(tmp, dest).map_err(io_err)
}

/// Write `<dest>` (.zip): redacted logs + `report.json`. Returns the final path.
///
/// `.zip` is appended when `dest` has another extension. `dest` must not be
/// inside `log_dir`. The archive is written to a temporary file next to
/// `dest` and renamed into place, so a failed export never leaves a partial zip.
pub fn export_bundle(
    log_dir: &Path,
    report: &DiagnosticsReport,
    dest: &Path,
) -> Result<PathBuf, DiagError> {
    let Some(file_name) = dest.file_name().and_then(|n| n.to_str()) else {
        return Err(DiagError::Io("导出位置无效".into()));
    };
    let dest: PathBuf = if dest
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        dest.to_path_buf()
    } else {
        dest.with_file_name(format!("{file_name}.zip"))
    };
    let parent = match dest.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    if !parent.is_dir() {
        return Err(DiagError::Io("导出目录不存在".into()));
    }
    let canon_parent = canonical_or_self(&parent);
    let canon_logs = canonical_or_self(log_dir);
    if canon_parent.starts_with(&canon_logs) {
        return Err(DiagError::Io("不能导出到日志目录内".into()));
    }
    let final_name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("yehan-diagnostics.zip");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let tmp = parent.join(format!(".{final_name}.{}-{nanos}.tmp", std::process::id()));
    if let Err(e) = write_and_publish(&tmp, &dest, log_dir, report) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(dest)
}
