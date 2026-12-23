//! 夜函 application shell. OWNER: lead (wiring). Desktop behaviour lives in
//! `desktop.rs` (A02); commands in `commands.rs`; the workflow driver in `runtime.rs`.

mod commands;
mod desktop;
mod entry;
mod finish;
mod runtime;
mod update;

pub fn run() {
    // The same program file also runs as the courier and as the login window's process.
    if yehan_mpay::run_helper_process(runtime::frontend_file) {
        return;
    }
    // Or as the one that puts a new version in its place.
    if finish::run_finisher() {
        return;
    }
    if !desktop::preflight() {
        return;
    }
    runtime::run_app();
}
