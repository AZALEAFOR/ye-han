//! Holding a signed file: checked against the installed game when there is one (read-only).

use std::path::{Path, PathBuf};
use std::time::Instant;

use yehan_platform::hold_netease_signed;

/// NetEase files of an installed game; empty on a computer without it.
fn game_files() -> Vec<PathBuf> {
    ["dwrg.exe", "mpay.dll"]
        .iter()
        .map(|name| Path::new(r"D:\FeverApps\dwrg2").join(name))
        .filter(|p| p.is_file())
        .collect()
}

#[test]
fn a_held_file_cannot_change() {
    let tmp = tempfile::tempdir().unwrap();
    for original in game_files() {
        let t0 = Instant::now();
        assert!(hold_netease_signed(&original).is_some(), "{original:?}");
        println!("{original:?}: {:?}", t0.elapsed());

        let copy = tmp.path().join("副 本.bin");
        let other = tmp.path().join("other.bin");
        std::fs::copy(&original, &copy).unwrap();
        std::fs::write(&other, b"x").unwrap();
        let held = hold_netease_signed(&copy).expect("signature of the copy");
        assert!(std::fs::OpenOptions::new().write(true).open(&copy).is_err());
        assert!(std::fs::remove_file(&copy).is_err());
        assert!(std::fs::rename(&copy, tmp.path().join("moved.bin")).is_err());
        assert!(std::fs::rename(&other, &copy).is_err(), "replaced");
        assert!(std::fs::read(&copy).is_ok(), "reading stays possible");
        drop(held);

        // One changed byte in the middle; the verdict is not remembered.
        let mut data = std::fs::read(&copy).unwrap();
        let middle = data.len() / 2;
        data[middle] ^= 0xFF;
        std::fs::write(&copy, data).unwrap();
        assert!(hold_netease_signed(&copy).is_none());
        std::fs::remove_file(&copy).unwrap();
    }
}

#[test]
fn other_files_are_not_held() {
    let tmp = tempfile::tempdir().unwrap();
    let plain = tmp.path().join("无 签名.exe");
    std::fs::write(&plain, b"MZ").unwrap();
    assert!(hold_netease_signed(&plain).is_none());
    std::fs::remove_file(&plain).expect("not kept open");
    assert!(hold_netease_signed(tmp.path()).is_none(), "folder");
    assert!(hold_netease_signed(&plain).is_none(), "missing");
    assert!(hold_netease_signed(Path::new(r"C:\Windows\explorer.exe")).is_none());
}
