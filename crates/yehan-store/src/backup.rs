//! Backup files in `<dir>/backups/`.
//!
//! Names: `yehan-<reason>-<ts>.db` (manual / pre-restore) and
//! `yehan-v<N>-<ts>.db` (pre-migration). `<ts>` is epoch millis and is what
//! "newest" means; files whose name carries no timestamp fall back to the file
//! modification time.

use std::fs;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use yehan_core::contract::BackupInfo;

use crate::{migrate, StoreError};

/// How many backup files to keep.
pub const KEEP_BACKUPS: usize = 10;

/// Write a consistent copy of `conn`'s main database to `dir/name`.
pub(crate) fn backup_to(conn: &Connection, dir: &Path, name: &str) -> Result<String, StoreError> {
    fs::create_dir_all(dir).map_err(|e| StoreError::Io(e.to_string()))?;
    let target = dir.join(name);
    if target.exists() {
        return Err(StoreError::Io(format!("备份文件已存在：{name}")));
    }
    if let Err(e) = conn.backup(rusqlite::MAIN_DB, &target, None) {
        let _ = fs::remove_file(&target);
        return Err(StoreError::Db(format!("备份失败：{e}")));
    }
    Ok(name.to_string())
}

/// Pick a free `yehan-<reason>-<ts>[-k].db` name.
pub(crate) fn free_name(dir: &Path, reason: &str, now: i64) -> String {
    let reason = sanitize_reason(reason);
    let base = format!("yehan-{reason}-{now}");
    let mut name = format!("{base}.db");
    let mut k = 1;
    while dir.join(&name).exists() {
        name = format!("{base}-{k}.db");
        k += 1;
    }
    name
}

fn sanitize_reason(reason: &str) -> String {
    let s: String = reason
        .chars()
        .take(32)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "manual".into()
    } else {
        s
    }
}

/// Timestamp embedded in a backup name: the last `-<digits>` group that has
/// at least 10 digits (so the `-k` collision suffix and `v1` are skipped).
pub(crate) fn name_timestamp(name: &str) -> Option<i64> {
    let stem = name.strip_suffix(".db")?;
    stem.split('-')
        .rev()
        .find(|p| p.len() >= 10 && p.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|p| p.parse().ok())
}

/// A backup name must be a plain `*.db` file name: no separators, no `..`,
/// no drive prefix, no stream suffix.
pub(crate) fn validate_name(name: &str) -> Result<(), StoreError> {
    let bad = name.is_empty()
        || name.len() > 128
        || !name.ends_with(".db")
        || name.starts_with('.')
        || name.contains("..")
        || name.chars().any(|c| {
            matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()
        })
        || Path::new(name).file_name().and_then(|n| n.to_str()) != Some(name);
    if bad {
        Err(StoreError::Invalid(format!("备份文件名无效：{name}")))
    } else {
        Ok(())
    }
}

fn created_at(path: &Path, name: &str) -> i64 {
    name_timestamp(name).unwrap_or_else(|| {
        fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    })
}

/// Schema version of a database file, opened read-only. `-1` if unreadable.
pub(crate) fn file_schema_version(path: &Path) -> i64 {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .and_then(|c| migrate::user_version(&c))
    .unwrap_or(-1)
}

/// All backups, newest first.
pub(crate) fn list(dir: &Path) -> Result<Vec<BackupInfo>, StoreError> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(StoreError::Io(e.to_string())),
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() || validate_name(&name).is_err() {
            continue;
        }
        out.push(BackupInfo {
            created_at: created_at(&path, &name),
            schema_version: file_schema_version(&path),
            size_bytes: meta.len(),
            file_name: name,
        });
    }
    out.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.file_name.cmp(&a.file_name))
    });
    Ok(out)
}

/// Delete all but the newest `KEEP_BACKUPS` files. Errors are logged, not returned.
pub(crate) fn prune(dir: &Path) {
    let Ok(all) = list(dir) else { return };
    for old in all.iter().skip(KEEP_BACKUPS) {
        if let Err(e) = fs::remove_file(dir.join(&old.file_name)) {
            tracing::warn!(file = %old.file_name, error = %e, "could not prune old backup");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(
            name_timestamp("yehan-manual-1766400000000.db"),
            Some(1_766_400_000_000)
        );
        assert_eq!(
            name_timestamp("yehan-v1-1766400000000-3.db"),
            Some(1_766_400_000_000)
        );
        assert_eq!(name_timestamp("other.db"), None);
        assert!(validate_name("yehan-manual-1.db").is_ok());
        for bad in [
            "..\\x",
            "../x.db",
            "..\\x.db",
            "a\\b.db",
            "C:x.db",
            "x.txt",
            "",
            ".db",
            "x.db:stream",
            "a/b.db",
        ] {
            assert!(validate_name(bad).is_err(), "{bad}");
        }
        assert_eq!(sanitize_reason("Pre Restore!"), "pre_restore_");
        assert_eq!(sanitize_reason(""), "manual");
    }
}
