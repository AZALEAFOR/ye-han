//! Game installation validation and auto-detection.

use std::path::{Component, Path, PathBuf, Prefix};

use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;

use yehan_core::contract::*;

use crate::signature::{verify, SignatureVerdict};
use crate::util::{
    display_path, file_name_is, now_millis, reg_string, reg_subkeys, same_file, wide,
};
use crate::GAME_EXE;

/// GetDriveTypeW result for a fixed disk.
const DRIVE_FIXED: u32 = 3;

/// Files / folders that mark the reference (third-party) launcher's folder.
const REFERENCE_MARKERS: &[&str] = &["点我启动工具.bat", "python-embed"];

/// Result of checking one candidate directory.
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub signature_ok: bool,
    pub issues: Vec<InstallIssue>,
}

impl Candidate {
    fn is_ready(&self) -> bool {
        self.issues.is_empty() && self.signature_ok
    }
}

/// Normalise a picked folder or picked `dwrg.exe` to (dir, exe).
fn normalise(input: &Path) -> (PathBuf, PathBuf) {
    if input.is_file() {
        let dir = input.parent().map(Path::to_path_buf).unwrap_or_default();
        let exe = if file_name_is(input, GAME_EXE) {
            input.to_path_buf()
        } else {
            dir.join(GAME_EXE)
        };
        (dir, exe)
    } else {
        (input.to_path_buf(), input.join(GAME_EXE))
    }
}

pub(crate) fn check_candidate(input: &Path) -> Candidate {
    let (dir, exe) = normalise(input);
    let mut c = Candidate {
        dir: dir.clone(),
        exe: exe.clone(),
        signature_ok: false,
        issues: Vec::new(),
    };
    if !dir.is_dir() {
        c.issues.push(InstallIssue::DirMissing);
        return c;
    }
    if REFERENCE_MARKERS.iter().any(|m| dir.join(m).exists()) {
        c.issues.push(InstallIssue::NotGameFolder);
    }
    match std::fs::metadata(&exe) {
        Err(_) => {
            c.issues.push(InstallIssue::ExeMissing);
            return c;
        }
        Ok(m) if !m.is_file() => {
            c.issues.push(InstallIssue::NotAFile);
            return c;
        }
        Ok(_) => {}
    }
    if std::fs::File::open(&exe).is_err() {
        c.issues.push(InstallIssue::Unreadable);
        return c;
    }
    match verify(&exe) {
        SignatureVerdict::NetEase => c.signature_ok = true,
        SignatureVerdict::OtherSigner => c.issues.push(InstallIssue::SignerMismatch),
        SignatureVerdict::Invalid => c.issues.push(InstallIssue::SignatureInvalid),
    }
    c
}

fn report(c: Option<&Candidate>, source: Option<InstallSource>) -> InstallationReport {
    let Some(c) = c else {
        return InstallationReport {
            status: InstallStatus::Missing,
            game_dir: None,
            exe_path: None,
            source: None,
            signature_ok: false,
            issues: Vec::new(),
            checked_at: now_millis(),
        };
    };
    let status = if c.is_ready() {
        if crate::process::find_game_processes(Some(&c.exe)).is_empty() {
            InstallStatus::Ready
        } else {
            InstallStatus::Running
        }
    } else if c.issues.contains(&InstallIssue::DirMissing) {
        InstallStatus::Missing
    } else {
        InstallStatus::Invalid
    };
    let exe_known = !c.issues.contains(&InstallIssue::DirMissing);
    InstallationReport {
        status,
        game_dir: Some(display_path(&c.dir)),
        exe_path: exe_known.then(|| display_path(&c.exe)),
        source,
        signature_ok: c.signature_ok,
        issues: c.issues.clone(),
        checked_at: now_millis(),
    }
}

pub(crate) fn validate_game_dir(input: &Path) -> InstallationReport {
    let c = check_candidate(input);
    report(Some(&c), Some(InstallSource::Manual))
}

/// Fixed drives' `X:\FeverApps\dwrg*\dwrg.exe`.
fn common_path_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    // SAFETY: no arguments; returns a bitmask of logical drives.
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let wroot = wide(&root);
        // SAFETY: NUL-terminated root path such as "C:\".
        if unsafe { GetDriveTypeW(wroot.as_ptr()) } != DRIVE_FIXED {
            continue;
        }
        let base = PathBuf::from(&root).join("FeverApps");
        let Ok(rd) = std::fs::read_dir(&base) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .starts_with("dwrg")
            })
            .map(|e| e.path())
            .filter(|d| d.join(GAME_EXE).is_file())
            .collect();
        dirs.sort();
        out.extend(dirs);
    }
    out
}

pub(crate) fn detect_installation(configured: Option<&Path>) -> InstallationReport {
    let mut configured_report: Option<Candidate> = None;
    if let Some(cfg) = configured {
        let c = check_candidate(cfg);
        if c.is_ready() {
            return report(Some(&c), Some(InstallSource::Manual));
        }
        configured_report = Some(c);
    }

    let mut tried: Vec<PathBuf> = configured_report.iter().map(|c| c.dir.clone()).collect();
    let mut first_invalid: Option<(Candidate, InstallSource)> = None;
    let mut try_dir = |dir: PathBuf, source: InstallSource| -> Option<Candidate> {
        if tried.iter().any(|t| same_file(t, &dir)) {
            return None;
        }
        tried.push(dir.clone());
        let c = check_candidate(&dir);
        if c.is_ready() {
            return Some(c);
        }
        if first_invalid.is_none() && !c.issues.contains(&InstallIssue::DirMissing) {
            first_invalid = Some((c, source));
        }
        None
    };

    // 1. running game processes
    for p in crate::process::find_game_processes(None) {
        if let Some(dir) = p.exe.parent().filter(|d| d.is_absolute()) {
            if let Some(c) = try_dir(dir.to_path_buf(), InstallSource::RunningProcess) {
                return report(Some(&c), Some(InstallSource::RunningProcess));
            }
        }
    }
    // 2. the installer's record
    for dir in recorded_dirs() {
        if let Some(c) = try_dir(dir, InstallSource::InstallRecord) {
            return report(Some(&c), Some(InstallSource::InstallRecord));
        }
    }
    // 3. shortcuts
    for target in crate::shortcut::shortcut_targets(GAME_EXE) {
        if let Some(dir) = target.parent() {
            if let Some(c) = try_dir(dir.to_path_buf(), InstallSource::Shortcut) {
                return report(Some(&c), Some(InstallSource::Shortcut));
            }
        }
    }
    // 4. common layout
    for dir in common_path_candidates() {
        if let Some(c) = try_dir(dir, InstallSource::CommonPath) {
            return report(Some(&c), Some(InstallSource::CommonPath));
        }
    }

    // Nothing valid: show the user's configured folder with its issues, else the
    // first invalid candidate, else "missing".
    if let Some(c) = configured_report {
        return report(Some(&c), Some(InstallSource::Manual));
    }
    if let Some((c, source)) = first_invalid {
        return report(Some(&c), Some(source));
    }
    report(None, None)
}

// ──────────────────────────── install record ────────────────────────────

/// Where the official installer records installed games (one subkey per game id).
const INSTALL_RECORDS: &str = r"Software\FeverGames\FeverGamesInstaller\game";

/// Folders the installer recorded for a `dwrg.exe`. Only used to locate the game; every
/// result still goes through the same exe and signature checks as any other candidate.
fn recorded_dirs() -> Vec<PathBuf> {
    reg_subkeys(HKEY_CURRENT_USER, INSTALL_RECORDS)
        .iter()
        .filter_map(|id| {
            let key = format!(r"{INSTALL_RECORDS}\{id}");
            let install = reg_string(HKEY_CURRENT_USER, &key, Some("LastInstallPath"));
            let startup = reg_string(HKEY_CURRENT_USER, &key, Some("StartupPath"));
            record_dir(install.as_deref(), startup.as_deref())
        })
        .collect()
}

/// Game folder from one record's `LastInstallPath` (folder) and `StartupPath` (program,
/// normally relative to it). `None` for other games and for anything malformed. Only
/// local absolute paths count: probing a network path could block for a long time.
fn record_dir(install: Option<&str>, startup: Option<&str>) -> Option<PathBuf> {
    let clean = |v: Option<&str>| {
        let v = v.unwrap_or("").trim().trim_matches('"').trim();
        (!v.is_empty() && !v.contains(char::is_control)).then(|| PathBuf::from(v))
    };
    let exe = clean(startup)?;
    if !file_name_is(&exe, GAME_EXE) {
        return None;
    }
    // Joining an absolute StartupPath replaces the folder, which is what we want.
    let exe = match clean(install) {
        Some(dir) => dir.join(exe),
        None => exe,
    };
    let mut parts = exe.components();
    let local = matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && matches!(parts.next(), Some(Component::RootDir));
    if !local || parts.any(|c| c == Component::ParentDir) {
        return None;
    }
    exe.parent().map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_records() {
        let dir = |i, s| record_dir(i, s).map(|p| p.display().to_string());
        // As observed on a real installation.
        assert_eq!(
            dir(Some(r"D:\FeverApps\dwrg2"), Some("dwrg.exe")).as_deref(),
            Some(r"D:\FeverApps\dwrg2")
        );
        assert_eq!(
            dir(Some(r#" "E:\游戏 目录\第五人格\" "#), Some(r"bin\DWRG.exe")).as_deref(),
            Some(r"E:\游戏 目录\第五人格\bin")
        );
        assert_eq!(
            dir(None, Some(r"E:\游戏\dwrg.exe")).as_deref(),
            Some(r"E:\游戏")
        );
        for (i, s) in [
            (None, None),
            (Some(""), Some("")),
            (Some(r"D:\Games\other"), Some("other.exe")),
            (Some(r"D:\Games\other"), None),
            (None, Some("dwrg.exe")),
            (Some("dwrg2"), Some("dwrg.exe")),
            (Some(r"D:dwrg2"), Some("dwrg.exe")),
            (Some(r"\dwrg2"), Some("dwrg.exe")),
            (Some(r"\\server\share\dwrg2"), Some("dwrg.exe")),
            (Some(r"D:\FeverApps\dwrg2"), Some(r"..\dwrg.exe")),
            (Some("D:\\a\u{1}b"), Some("dwrg.exe")),
        ] {
            assert_eq!(dir(i, s), None, "{i:?} {s:?}");
        }
    }

    #[test]
    fn missing_registry_key_is_no_error() {
        assert!(reg_subkeys(HKEY_CURRENT_USER, r"Software\夜函 不存在的键").is_empty());
        let _ = recorded_dirs();
    }
}
