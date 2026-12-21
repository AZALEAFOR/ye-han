//! End-to-end self-test: the sentinel must flag a console child of a GUI process and
//! must stay clean for a GUI child started with CREATE_NO_WINDOW.
//!
//! Needs an interactive desktop session (the flash case really opens a console window
//! for a few milliseconds). Run with: cargo test --release -- --nocapture

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const SENTINEL: &str = env!("CARGO_BIN_EXE_window-sentinel");
const HELPER: &str = env!("CARGO_BIN_EXE_sentinel-selftest");

struct Outcome {
    code: i32,
    report: String,
    summary: String,
}

fn wait_for(path: &Path, limit: Duration) -> bool {
    let t = Instant::now();
    while t.elapsed() < limit {
        if path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn scenario(tag: &str, helper_args: &[&str]) -> Outcome {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("selftest");
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(format!("{tag}.jsonl"));
    let stop = dir.join(format!("{tag}.stop"));
    let ready = dir.join(format!("{tag}.ready"));
    for p in [&out, &stop, &ready] {
        let _ = std::fs::remove_file(p);
    }
    let mut rec = Command::new(SENTINEL)
        .args([
            "record",
            "--watch",
            "sentinel-selftest.exe",
            "--seconds",
            "30",
            "--out",
        ])
        .arg(&out)
        .arg("--stop-file")
        .arg(&stop)
        .arg("--ready-file")
        .arg(&ready)
        .spawn()
        .expect("spawn sentinel");
    assert!(
        wait_for(&ready, Duration::from_secs(15)),
        "sentinel never became ready"
    );
    std::thread::sleep(Duration::from_millis(300));
    let st = Command::new(HELPER)
        .args(helper_args)
        .status()
        .expect("run helper");
    eprintln!("[{tag}] helper exit status: {st}");
    std::thread::sleep(Duration::from_millis(1500));
    std::fs::write(&stop, b"stop").unwrap();
    let code = rec.wait().unwrap().code().unwrap_or(-1);
    let report = std::fs::read_to_string(&out).unwrap();
    let sum = Command::new(SENTINEL)
        .arg("summarize")
        .arg(&out)
        .output()
        .unwrap();
    let summary = String::from_utf8_lossy(&sum.stdout).into_owned();
    eprintln!("[{tag}] record exit code {code}\n{summary}");
    assert_eq!(
        sum.status.code(),
        Some(code),
        "summarize must agree with record"
    );
    Outcome {
        code,
        report,
        summary,
    }
}

#[test]
fn detects_console_children_and_passes_clean_gui_child() {
    // 1. GUI process spawns `cmd.exe /c exit` without CREATE_NO_WINDOW: a real console flash.
    let flash = scenario("flash", &[]);
    assert_eq!(flash.code, 2, "flash scenario must be a violation");
    assert!(flash.report.contains("\"kind\":\"console_process\""));
    assert!(flash.report.contains("cmd.exe"));
    let saw_window = flash.report.contains("\"kind\":\"console_window\"");
    eprintln!("[flash] console window caught by the window hook: {saw_window}");

    // 2. Console child with CREATE_NO_WINDOW: invisible, but still a console program in the tree.
    let hidden = scenario("hidden-console", &["--hidden-console"]);
    assert_eq!(hidden.code, 2);
    assert!(hidden.report.contains("\"kind\":\"console_process\""));
    assert!(
        !hidden.report.contains("\"kind\":\"console_window\""),
        "no console window expected"
    );

    // 3. GUI child with CREATE_NO_WINDOW: must be clean.
    let quiet = scenario("quiet", &["--quiet"]);
    assert_eq!(
        quiet.code, 0,
        "quiet scenario must be clean:\n{}",
        quiet.summary
    );
    assert!(quiet.report.contains("\"type\":\"process_start\""));
    assert!(quiet.summary.contains("sentinel-selftest.exe"));
    assert!(quiet.summary.contains("PASS"));
}
