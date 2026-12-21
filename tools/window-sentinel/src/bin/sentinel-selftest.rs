//! Helper for window-sentinel's self-test. GUI subsystem on purpose: like yehan.exe it
//! has no console, so a console child started WITHOUT CREATE_NO_WINDOW gets a brand-new,
//! visible console window — exactly the defect the sentinel must catch.
//!
//!   sentinel-selftest              spawn `cmd.exe /c exit` with no flags   (must be flagged)
//!   sentinel-selftest --hidden-console
//!                                  spawn `cmd.exe /c exit` + CREATE_NO_WINDOW
//!                                  (no window, but still a console child: must be flagged)
//!   sentinel-selftest --quiet      spawn a GUI copy of itself + CREATE_NO_WINDOW (must be clean)
//!   sentinel-selftest --child      internal: sleep briefly and exit
#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let code = match mode.as_str() {
        "--child" => {
            std::thread::sleep(Duration::from_millis(300));
            0
        }
        "--quiet" => {
            let exe = std::env::current_exe().expect("current_exe");
            run(Command::new(exe)
                .arg("--child")
                .creation_flags(CREATE_NO_WINDOW))
        }
        "--hidden-console" => run(Command::new("cmd.exe")
            .args(["/c", "exit"])
            .creation_flags(CREATE_NO_WINDOW)),
        _ => run(Command::new("cmd.exe").args(["/c", "exit"])),
    };
    // Linger so the sentinel's poller certainly sees this process too.
    std::thread::sleep(Duration::from_millis(300));
    std::process::exit(code);
}

fn run(cmd: &mut Command) -> i32 {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    std::thread::sleep(Duration::from_millis(200));
    match cmd.status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(_) => 1,
    }
}
