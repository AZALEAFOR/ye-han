//! 夜函 application shell. OWNER: lead (wiring). Desktop behaviour lives in
//! `desktop.rs` (A02); commands in `commands.rs`; the workflow driver in `runtime.rs`.

mod commands;
mod desktop;
mod runtime;

pub fn run() {
    if !desktop::preflight() {
        return;
    }
    runtime::run_app();
}
