//! Daily + size based log files.
//!
//! Names: `yehan.YYYY-MM-DD.log`, then `yehan.YYYY-MM-DD.1.log`,
//! `yehan.YYYY-MM-DD.2.log`, … once the current file would exceed `max_bytes`.
//! At most `max_files` files are kept; the oldest (by date, then index) are
//! deleted whenever a new file is opened.
//!
//! Dates are UTC (see crate docs for why), computed from `SystemTime`
//! without any time-zone database.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Size limit per file.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Files kept in the log dir.
pub const MAX_FILES: usize = 7;

/// `yehan.<date>.log` / `yehan.<date>.<index>.log`.
pub fn file_name(date: &str, index: u32) -> String {
    if index == 0 {
        format!("yehan.{date}.log")
    } else {
        format!("yehan.{date}.{index}.log")
    }
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        })
}

/// Inverse of [`file_name`].
pub fn parse_file_name(name: &str) -> Option<(String, u32)> {
    let rest = name.strip_prefix("yehan.")?.strip_suffix(".log")?;
    let (date, index) = match rest.split_once('.') {
        None => (rest, 0),
        Some((d, i)) => {
            if i.is_empty() || !i.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (d, i.parse().ok()?)
        }
    };
    is_date(date).then(|| (date.to_string(), index))
}

/// Our log files in `dir`, oldest first.
pub fn list_log_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, u32, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            let (date, idx) = parse_file_name(&name)?;
            Some((date, idx, e.path()))
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    files.into_iter().map(|f| f.2).collect()
}

/// Current UTC date as `YYYY-MM-DD`.
pub fn utc_date_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    utc_date(secs)
}

/// `YYYY-MM-DD` of a Unix timestamp in seconds (proleptic Gregorian, UTC).
pub fn utc_date(unix_secs: i64) -> String {
    // Howard Hinnant's civil_from_days.
    let z = unix_secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

struct Current {
    date: String,
    index: u32,
    file: File,
    size: u64,
}

/// The file sink behind the tracing writer.
pub struct RollingFiles {
    dir: PathBuf,
    max_bytes: u64,
    max_files: usize,
    cur: Option<Current>,
}

impl RollingFiles {
    pub fn new(dir: &Path, max_bytes: u64, max_files: usize) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        Ok(RollingFiles {
            dir: dir.to_path_buf(),
            max_bytes: max_bytes.max(1),
            max_files: max_files.max(1),
            cur: None,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn open(&mut self, date: &str, index: u32) -> io::Result<()> {
        let path = self.dir.join(file_name(date, index));
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        self.cur = Some(Current {
            date: date.to_string(),
            index,
            file,
            size,
        });
        self.prune();
        Ok(())
    }

    /// Open the newest existing file for `date` (or a new one).
    fn open_for_date(&mut self, date: &str) -> io::Result<()> {
        let index = list_log_files(&self.dir)
            .iter()
            .filter_map(|p| parse_file_name(p.file_name()?.to_str()?))
            .filter(|(d, _)| d == date)
            .map(|(_, i)| i)
            .max()
            .unwrap_or(0);
        self.open(date, index)
    }

    fn prune(&self) {
        let files = list_log_files(&self.dir);
        if files.len() > self.max_files {
            for old in &files[..files.len() - self.max_files] {
                let _ = fs::remove_file(old);
            }
        }
    }

    /// Append `data` to the file for `date`, rolling as needed. `data` is
    /// never split across files.
    pub fn write_at(&mut self, date: &str, data: &[u8]) -> io::Result<()> {
        if self.cur.as_ref().map(|c| c.date.as_str()) != Some(date) {
            self.open_for_date(date)?;
        }
        let needs_roll = self
            .cur
            .as_ref()
            .map(|c| c.size > 0 && c.size + data.len() as u64 > self.max_bytes)
            .unwrap_or(false);
        if needs_roll {
            let next = self.cur.as_ref().map(|c| c.index + 1).unwrap_or(0);
            self.open(date, next)?;
        }
        let cur = self
            .cur
            .as_mut()
            .ok_or_else(|| io::Error::other("log file not open"))?;
        cur.file.write_all(data)?;
        cur.size += data.len() as u64;
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        match self.cur.as_mut() {
            Some(c) => c.file.flush(),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(951_782_400), "2000-02-29");
        assert_eq!(utc_date(1_766_361_600), "2025-12-22");
        assert_eq!(utc_date(1_798_000_000), "2026-12-23");
        assert_eq!(utc_date(-1), "1969-12-31");
    }

    #[test]
    fn names() {
        assert_eq!(file_name("2026-12-22", 0), "yehan.2026-12-22.log");
        assert_eq!(file_name("2026-12-22", 2), "yehan.2026-12-22.2.log");
        assert_eq!(
            parse_file_name("yehan.2026-12-22.log"),
            Some(("2026-12-22".into(), 0))
        );
        assert_eq!(
            parse_file_name("yehan.2026-12-22.12.log"),
            Some(("2026-12-22".into(), 12))
        );
        for bad in [
            "yehan.db",
            "yehan.2026-12-22.log.bak",
            "yehan.2026-1-22.log",
            "yehan.2026-12-22..log",
            "yehan.2026-12-22.x.log",
            "other.2026-12-22.log",
        ] {
            assert_eq!(parse_file_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn rolls_by_size_and_day_and_keeps_n() {
        let tmp = tempfile::tempdir().unwrap();
        let mut r = RollingFiles::new(tmp.path(), 100, 7).unwrap();
        let line = [b'x'; 40];
        for _ in 0..5 {
            r.write_at("2026-12-20", &line).unwrap();
        }
        // 40+40 fits, third would exceed 100 → .1, then .2
        let names: Vec<String> = list_log_files(tmp.path())
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap().to_string())
            .collect();
        assert_eq!(
            names,
            vec![
                "yehan.2026-12-20.log",
                "yehan.2026-12-20.1.log",
                "yehan.2026-12-20.2.log"
            ]
        );
        for p in list_log_files(tmp.path()) {
            assert!(fs::metadata(&p).unwrap().len() <= 100);
        }
        // a new day starts a new file
        r.write_at("2026-12-21", b"day two\n").unwrap();
        assert!(tmp.path().join("yehan.2026-12-21.log").is_file());
        // an oversized single write still goes somewhere (never split)
        r.write_at("2026-12-21", &[b'y'; 300]).unwrap();
        assert_eq!(
            fs::metadata(tmp.path().join("yehan.2026-12-21.1.log"))
                .unwrap()
                .len(),
            300
        );

        // retention
        for day in 22..=30 {
            r.write_at(&format!("2026-12-{day}"), b"x\n").unwrap();
        }
        let left = list_log_files(tmp.path());
        assert_eq!(left.len(), 7);
        assert!(left[0].ends_with("yehan.2026-12-24.log"));
        assert!(left[6].ends_with("yehan.2026-12-30.log"));
        // unrelated files are never touched
        fs::write(tmp.path().join("notes.txt"), "keep").unwrap();
        r.write_at("2026-12-31", b"x\n").unwrap();
        assert!(tmp.path().join("notes.txt").is_file());
    }

    #[test]
    fn resumes_newest_existing_file_for_today() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("yehan.2026-12-22.log"), [b'a'; 90]).unwrap();
        fs::write(tmp.path().join("yehan.2026-12-22.1.log"), b"b\n").unwrap();
        let mut r = RollingFiles::new(tmp.path(), 100, 7).unwrap();
        r.write_at("2026-12-22", b"c\n").unwrap();
        let s = fs::read_to_string(tmp.path().join("yehan.2026-12-22.1.log")).unwrap();
        assert_eq!(s, "b\nc\n");
    }
}
