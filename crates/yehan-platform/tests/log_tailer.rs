//! Log tailer on temp files (Chinese path): append, partial lines, truncate,
//! replacement by a new file, stale logs, panicking classifier.

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use yehan_core::contract::ClientStage;
use yehan_platform::{LogTailer, StageClassifier};

fn fake() -> StageClassifier {
    Arc::new(|line: &str| {
        if line.contains("BOOT") {
            Some(ClientStage::Booting)
        } else if line.contains("PATCH") {
            Some(ClientStage::Patching)
        } else if line.contains("SDK") {
            Some(ClientStage::LoginPage)
        } else if line.contains("EXIT") {
            Some(ClientStage::Exiting)
        } else {
            None
        }
    })
}

fn append(path: &std::path::Path, s: &str) {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    f.write_all(s.as_bytes()).unwrap();
}

#[test]
fn append_partial_and_dedupe() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("测试 目录");
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("log.txt");
    let mut t = LogTailer::new(log.clone(), fake());
    t.restart(None);
    assert!(t.poll().is_empty(), "missing file");

    append(&log, "hello\r\nBOOT 1\r\nBOOT 2\n账号 123 无关\n");
    assert_eq!(t.poll(), vec![ClientStage::Booting]);
    assert!(t.poll().is_empty(), "nothing new");

    append(&log, "PAT");
    assert!(t.poll().is_empty(), "partial line waits");
    append(&log, "CH ok\nSDK\nSDK again\n");
    assert_eq!(
        t.poll(),
        vec![ClientStage::Patching, ClientStage::LoginPage]
    );

    // Invalid UTF-8 is tolerated.
    append(&log, "\u{0}");
    std::fs::OpenOptions::new()
        .append(true)
        .open(&log)
        .unwrap()
        .write_all(&[0xff, 0xfe, b'E', b'X', b'I', b'T', b'\n'])
        .unwrap();
    assert_eq!(t.poll(), vec![ClientStage::Exiting]);
}

#[test]
fn truncate_rereads_from_start() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("log.txt");
    append(
        &log,
        "BOOT\nPATCH and a long tail to make the file bigger............\n",
    );
    let mut t = LogTailer::new(log.clone(), fake());
    t.restart(None);
    assert_eq!(t.poll(), vec![ClientStage::Booting, ClientStage::Patching]);
    std::fs::write(&log, "SDK\n").unwrap(); // shrinks
    assert_eq!(t.poll(), vec![ClientStage::LoginPage]);
}

#[test]
fn replaced_file_is_read_from_start() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("log.txt");
    append(&log, "BOOT\n");
    let mut t = LogTailer::new(log.clone(), fake());
    t.restart(None);
    assert_eq!(t.poll(), vec![ClientStage::Booting]);
    // New file, longer than the old one (size alone would not reveal it).
    std::fs::remove_file(&log).unwrap();
    append(&log, "PATCH.................................\n");
    assert_eq!(t.poll(), vec![ClientStage::Patching]);
}

#[test]
fn new_process_restart_and_stale_log() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("log.txt");
    append(&log, "BOOT\nEXIT\n");
    let mut t = LogTailer::new(log.clone(), fake());
    t.restart(None);
    assert_eq!(t.poll(), vec![ClientStage::Booting, ClientStage::Exiting]);

    // A new process starting now: the existing content is from the old run.
    std::thread::sleep(Duration::from_millis(50));
    t.restart(Some(SystemTime::now() + Duration::from_secs(5)));
    assert!(t.poll().is_empty(), "stale content skipped");
    append(&log, "SDK\n");
    assert_eq!(t.poll(), vec![ClientStage::LoginPage]);

    // Restart without staleness: everything re-read, stage reported again.
    t.restart(None);
    assert_eq!(
        t.poll(),
        vec![
            ClientStage::Booting,
            ClientStage::Exiting,
            ClientStage::LoginPage
        ]
    );
}

/// Game already running when 夜函 starts: history is not replayed, news is.
#[test]
fn restart_at_end_reports_only_new_lines() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("log.txt");
    append(&log, "BOOT\nSDK\nPATCH\n");
    let mut t = LogTailer::new(log.clone(), fake());
    t.restart_at_end();
    assert!(t.poll().is_empty(), "history skipped");
    append(&log, "EXIT\n");
    assert_eq!(t.poll(), vec![ClientStage::Exiting]);

    // The file appears only after the first poll: all of it is new.
    let late = tmp.path().join("late.txt");
    let mut t = LogTailer::new(late.clone(), fake());
    t.restart_at_end();
    assert!(t.poll().is_empty());
    append(&late, "BOOT\n");
    assert_eq!(t.poll(), vec![ClientStage::Booting]);
}

#[test]
fn file_stays_writable_and_deletable_while_tailing() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("log.txt");
    append(&log, "BOOT\n");
    let mut t = LogTailer::new(log.clone(), fake());
    t.restart(None);
    t.poll();
    append(&log, "x\n");
    std::fs::remove_file(&log).unwrap();
    assert!(t.poll().is_empty());
}

#[test]
fn panicking_classifier_is_contained() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("log.txt");
    append(&log, "BOOT\nPATCH\n");
    let mut t = LogTailer::new(
        log,
        Arc::new(|_: &str| -> Option<ClientStage> { panic!("not implemented") }),
    );
    t.restart(None);
    assert!(t.poll().is_empty());
    assert!(t.poll().is_empty());
}
