//! Login host. NetEase's own signed login component (`mpay.dll`, read from the
//! user's game folder) shows its own window; the one-time ticket it returns is
//! handed to the game over the window message protocol the game itself uses with
//! its launcher.
//!
//! The approach and the wire format were first worked out by the GPL-3.0 project
//! idv-login (https://github.com/KKeygen/idv-login, `src/fever_bridge.py` and
//! `src/fever_ipc.py`, v6.3.4); this is an independent Rust implementation of it
//! under the same licence.
//!
//! HARD RULES
//! - Passwords and SMS codes are typed into NetEase's window only; this crate never
//!   sees them.
//! - Tickets and tokens are never logged, stored or sent anywhere but to the game.
//! - Must run in its own process: the component cannot be unloaded safely.

#[cfg(not(windows))]
compile_error!("yehan-mpay only supports Windows");

pub mod channel;
pub mod component;
pub mod courier;
pub mod gate;
pub mod http;
pub mod link;
pub mod proto;
mod pump;
pub mod signin;
pub mod wire;

pub(crate) const COURIER_ARG: &str = "--courier";
pub(crate) const SIGN_IN_ARG: &str = "--sign-in";

/// 夜函's program file also serves as courier and sign-in process. Call first thing in
/// `main`; returns `false` when this is an ordinary start.
pub fn run_helper_process() -> bool {
    let args: Vec<String> = std::env::args().skip(1).take(2).collect();
    match args.as_slice() {
        [mode, name] if mode == COURIER_ARG => {
            if let Some((commands, events)) = link::connect(name) {
                courier::run(commands, events);
            }
            true
        }
        [mode, options] if mode == SIGN_IN_ARG => match serde_json::from_str(options) {
            Ok(options) => signin::run(&options),
            Err(_) => true,
        },
        _ => false,
    }
}
