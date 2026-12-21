//! Installation validation on temp folders with Chinese names and spaces, plus the
//! real local install when present. Never launches anything.

use std::path::{Path, PathBuf};

use yehan_core::contract::{InstallIssue, InstallSource, InstallStatus, PlatformStatus};
use yehan_platform::*;

fn game_dir(root: &Path) -> PathBuf {
    let d = root.join("测试 目录").join("第五人格 游戏");
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn missing_dir() {
    let tmp = tempfile::tempdir().unwrap();
    let r = validate_game_dir(&tmp.path().join("不存在 的目录"));
    assert_eq!(r.status, InstallStatus::Missing);
    assert_eq!(r.issues, vec![InstallIssue::DirMissing]);
    assert!(!r.signature_ok);
    assert_eq!(r.source, Some(InstallSource::Manual));
}

#[test]
fn missing_exe() {
    let tmp = tempfile::tempdir().unwrap();
    let d = game_dir(tmp.path());
    let r = validate_game_dir(&d);
    assert_eq!(r.status, InstallStatus::Invalid);
    assert_eq!(r.issues, vec![InstallIssue::ExeMissing]);
    assert!(r.game_dir.unwrap().contains("第五人格 游戏"));
}

#[test]
fn exe_is_a_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let d = game_dir(tmp.path());
    std::fs::create_dir(d.join("dwrg.exe")).unwrap();
    let r = validate_game_dir(&d);
    assert_eq!(r.issues, vec![InstallIssue::NotAFile]);
}

#[test]
fn zero_byte_exe_is_signature_invalid() {
    let tmp = tempfile::tempdir().unwrap();
    let d = game_dir(tmp.path());
    let exe = d.join("dwrg.exe");
    std::fs::write(&exe, b"").unwrap();
    let r = validate_game_dir(&d);
    assert_eq!(r.status, InstallStatus::Invalid);
    assert_eq!(r.issues, vec![InstallIssue::SignatureInvalid]);
    // Picking the exe itself normalises to the folder.
    let r2 = validate_game_dir(&exe);
    assert_eq!(r2.game_dir, r.game_dir);
    assert_eq!(r2.issues, vec![InstallIssue::SignatureInvalid]);
    assert!(!is_netease_signed(&exe));
    // Never launched: rejected before CreateProcessW.
    assert!(matches!(launch_direct(&exe), Err(PlatformError::Launch(_))));
}

#[test]
fn microsoft_signed_copy_is_signer_mismatch() {
    let src = Path::new(r"C:\Windows\System32\notepad.exe");
    if !src.is_file() {
        eprintln!("skip: notepad.exe not present");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let d = game_dir(tmp.path());
    let exe = d.join("dwrg.exe");
    std::fs::copy(src, &exe).unwrap();
    let r = validate_game_dir(&d);
    assert_eq!(r.issues, vec![InstallIssue::SignerMismatch], "{r:?}");
    assert_eq!(r.status, InstallStatus::Invalid);
    assert_eq!(signature_verdict(&exe), SignatureVerdict::OtherSigner);
    // Cached second call agrees.
    assert_eq!(signature_verdict(&exe), SignatureVerdict::OtherSigner);
    assert!(matches!(launch_direct(&exe), Err(PlatformError::Launch(_))));
}

#[test]
fn reference_launcher_folder_is_flagged() {
    let tmp = tempfile::tempdir().unwrap();
    let d = game_dir(tmp.path());
    std::fs::write(
        d.join("点我启动工具.bat"),
        b"rem test marker - never executed",
    )
    .unwrap();
    let r = validate_game_dir(&d);
    assert!(r.issues.contains(&InstallIssue::NotGameFolder), "{r:?}");
    assert_eq!(r.status, InstallStatus::Invalid);

    let tmp2 = tempfile::tempdir().unwrap();
    let d2 = game_dir(tmp2.path());
    std::fs::create_dir(d2.join("python-embed")).unwrap();
    assert!(validate_game_dir(&d2)
        .issues
        .contains(&InstallIssue::NotGameFolder));
}

#[test]
fn configured_invalid_dir_falls_back_or_reports_it() {
    let tmp = tempfile::tempdir().unwrap();
    let d = game_dir(tmp.path());
    let r = detect_installation(Some(&d));
    match r.status {
        // Another real install was found by auto-detection.
        InstallStatus::Ready | InstallStatus::Running => {
            assert_ne!(r.source, Some(InstallSource::Manual));
            assert!(r.signature_ok);
        }
        _ => {
            assert_eq!(r.source, Some(InstallSource::Manual));
            assert_eq!(r.issues, vec![InstallIssue::ExeMissing]);
        }
    }
}

const REAL_DIR: &str = r"D:\FeverApps\dwrg2";

#[test]
fn real_local_install_if_present() {
    let dir = Path::new(REAL_DIR);
    if !dir.join("dwrg.exe").is_file() {
        eprintln!("skip: no local install at {REAL_DIR}");
        return;
    }
    let r = validate_game_dir(dir);
    println!("validate: {r:?}");
    assert!(r.signature_ok);
    assert!(r.issues.is_empty());
    assert!(matches!(
        r.status,
        InstallStatus::Ready | InstallStatus::Running
    ));
    assert!(is_netease_signed(&dir.join("dwrg.exe")));

    let auto = detect_installation(None);
    println!(
        "detect(None): status={:?} source={:?} dir={:?}",
        auto.status, auto.source, auto.game_dir
    );
    assert!(matches!(
        auto.status,
        InstallStatus::Ready | InstallStatus::Running
    ));
    assert!(auto.signature_ok);

    let configured = detect_installation(Some(dir));
    assert_eq!(configured.source, Some(InstallSource::Manual));
}

#[test]
fn platform_detection_is_consistent() {
    let p = detect_platform();
    println!("platform: {p:?}");
    assert_eq!(p.game_id, IDV_GAME_ID);
    match p.status {
        PlatformStatus::Ready => {
            assert!(p.protocol_registered);
            assert!(is_netease_signed(Path::new(
                p.launcher_path.as_deref().unwrap()
            )));
        }
        PlatformStatus::Invalid => assert!(!p.protocol_registered),
        PlatformStatus::Missing => {
            assert!(!p.protocol_registered);
            assert!(p.launcher_path.is_none());
        }
    }
}

#[test]
fn find_processes_does_not_panic() {
    for p in find_game_processes(None) {
        assert!(p.pid != 0);
    }
    assert!(find_game_processes(Some(Path::new(r"Z:\不存在\dwrg.exe"))).is_empty());
}
