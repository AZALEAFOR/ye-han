//! Global subscriber test: one test per process (own integration-test binary).

use std::fs;

use yehan_diag::{init_logging, recent_lines, rolling};

#[test]
fn init_writes_redacted_filtered_lines_and_rejects_second_init() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("日志 目录");
    let guard = init_logging(&dir).expect("first init");
    assert_eq!(guard.log_dir(), dir);

    // Targets are `yehan*` (info) vs others (warn). Integration-test crate
    // name is `logging`, so use explicit targets.
    tracing::info!(target: "yehan_core::flow", "打开 fevergames://mygame/?gameId=73 手机13812345678");
    tracing::debug!(target: "yehan_core::flow", "debug is filtered");
    tracing::info!(target: "hyper::client", "foreign info is filtered");
    tracing::warn!(target: "hyper::client", "foreign warn kept");
    tracing::error!(target: "yehan_store", path = "C:\\Users\\张三\\AppData", "写入失败");

    // second init fails without panicking
    assert!(init_logging(&dir).is_err());
    drop(guard);

    let files = rolling::list_log_files(&dir);
    assert_eq!(files.len(), 1);
    let name = files[0].file_name().unwrap().to_str().unwrap().to_string();
    assert_eq!(name, format!("yehan.{}.log", rolling::utc_date_now()));
    let text = fs::read_to_string(&files[0]).unwrap();
    assert!(!text.contains('\u{1b}'), "no ANSI escapes");
    assert!(text.contains("fevergames://mygame/?<redacted>"), "{text}");
    assert!(text.contains("<phone>"));
    assert!(!text.contains("13812345678"));
    assert!(!text.contains("gameId=73"));
    assert!(!text.contains("张三"));
    assert!(!text.contains("debug is filtered"));
    assert!(!text.contains("foreign info is filtered"));
    assert!(text.contains("foreign warn kept"));
    assert_eq!(text.lines().count(), 3, "{text}");

    let lines = recent_lines(&dir, 10);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].level, "INFO");
    assert_eq!(lines[0].target, "yehan_core::flow");
    assert!(lines[0].at.ends_with('Z'));
    assert!(lines[0]
        .message
        .starts_with("打开 fevergames://mygame/?<redacted>"));
    assert_eq!(lines[2].level, "ERROR");
    assert_eq!(lines[2].target, "yehan_store");
    assert!(
        lines[2]
            .message
            .contains("C:\\\\Users\\\\<user>\\\\AppData")
            || lines[2].message.contains("C:\\Users\\<user>\\AppData"),
        "{}",
        lines[2].message
    );
}
