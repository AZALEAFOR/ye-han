//! Game installation validation and auto-detection; 网易发烧游戏平台 detection.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows_sys::Win32::System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};

use yehan_core::contract::*;

use crate::signature::{verify, SignatureVerdict};
use crate::util::{display_path, file_name_is, now_millis, reg_string, same_path, wide};
use crate::{GAME_EXE, IDV_GAME_ID};

/// GetDriveTypeW result for a fixed disk.
const DRIVE_FIXED: u32 = 3;

/// Files / folders that mark the reference (third-party) launcher's folder.
const REFERENCE_MARKERS: &[&str] = &["点我启动工具.bat", "python-embed"];

/// Result of checking one candidate directory (without platform info).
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

fn report(
    c: Option<&Candidate>,
    source: Option<InstallSource>,
    platform: PlatformReport,
) -> InstallationReport {
    let Some(c) = c else {
        return InstallationReport {
            status: InstallStatus::Missing,
            game_dir: None,
            exe_path: None,
            source: None,
            signature_ok: false,
            issues: Vec::new(),
            platform,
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
        platform,
        checked_at: now_millis(),
    }
}

pub(crate) fn validate_game_dir(input: &Path) -> InstallationReport {
    let c = check_candidate(input);
    report(Some(&c), Some(InstallSource::Manual), detect_platform())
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
    let platform = detect_platform();
    let mut configured_report: Option<Candidate> = None;
    if let Some(cfg) = configured {
        let c = check_candidate(cfg);
        if c.is_ready() {
            return report(Some(&c), Some(InstallSource::Manual), platform);
        }
        configured_report = Some(c);
    }

    let mut tried: Vec<PathBuf> = configured_report.iter().map(|c| c.dir.clone()).collect();
    let mut first_invalid: Option<(Candidate, InstallSource)> = None;
    let mut try_dir = |dir: PathBuf, source: InstallSource| -> Option<Candidate> {
        if tried.iter().any(|t| same_path(t, &dir)) {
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
                return report(Some(&c), Some(InstallSource::RunningProcess), platform);
            }
        }
    }
    // 2. shortcuts
    for target in crate::shortcut::shortcut_targets(GAME_EXE) {
        if let Some(dir) = target.parent() {
            if let Some(c) = try_dir(dir.to_path_buf(), InstallSource::Shortcut) {
                return report(Some(&c), Some(InstallSource::Shortcut), platform);
            }
        }
    }
    // 3. common layout
    for dir in common_path_candidates() {
        if let Some(c) = try_dir(dir, InstallSource::CommonPath) {
            return report(Some(&c), Some(InstallSource::CommonPath), platform);
        }
    }

    // Nothing valid: show the user's configured folder with its issues, else the
    // first invalid candidate, else "missing".
    if let Some(c) = configured_report {
        return report(Some(&c), Some(InstallSource::Manual), platform);
    }
    if let Some((c, source)) = first_invalid {
        return report(Some(&c), Some(source), platform);
    }
    report(None, None, platform)
}

// ─────────────────────────────── platform ───────────────────────────────

/// Extract the executable from a shell `open\command` value such as
/// `"D:\Games\FeverGames\FeverGamesLauncher.exe" "%1"`.
pub(crate) fn parse_command_exe(cmd: &str) -> Option<PathBuf> {
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        let end = rest.find('"')?;
        let p = rest[..end].trim();
        return (!p.is_empty()).then(|| PathBuf::from(p));
    }
    // Unquoted: take up to the first ".exe" (paths with spaces are then ambiguous,
    // but the extension anchors it).
    let lower = cmd.to_lowercase();
    let end = lower.find(".exe")? + 4;
    Some(PathBuf::from(&cmd[..end]))
}

pub(crate) fn detect_platform() -> PlatformReport {
    let cmd = reg_string(HKEY_CLASSES_ROOT, r"fevergames\shell\open\command", None).or_else(|| {
        reg_string(
            HKEY_CURRENT_USER,
            r"Software\Classes\fevergames\shell\open\command",
            None,
        )
    });
    let Some(cmd) = cmd else {
        return PlatformReport {
            status: PlatformStatus::Missing,
            launcher_path: None,
            protocol_registered: false,
            game_id: IDV_GAME_ID,
        };
    };
    let exe = parse_command_exe(&cmd);
    let ok = exe
        .as_deref()
        .map(|p| p.is_file() && verify(p) == SignatureVerdict::NetEase)
        .unwrap_or(false);
    PlatformReport {
        status: if ok {
            PlatformStatus::Ready
        } else {
            PlatformStatus::Invalid
        },
        launcher_path: exe.as_deref().map(display_path),
        protocol_registered: ok,
        game_id: IDV_GAME_ID,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_and_unquoted_commands() {
        assert_eq!(
            parse_command_exe(r#""D:\Games\Fever Games\FeverGamesLauncher.exe" "%1""#),
            Some(PathBuf::from(
                r"D:\Games\Fever Games\FeverGamesLauncher.exe"
            ))
        );
        assert_eq!(
            parse_command_exe(r"C:\x\Launcher.EXE %1"),
            Some(PathBuf::from(r"C:\x\Launcher.EXE"))
        );
        assert_eq!(parse_command_exe(r#""""#), None);
        assert_eq!(parse_command_exe("nothing"), None);
    }
}
