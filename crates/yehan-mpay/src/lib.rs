//! Login host. NetEase accounts: NetEase's own signed login component (`mpay.dll`, read
//! from the user's game folder) shows its own window. Channel accounts: the channel's own
//! login page in a window of 夜函 (`direct`, protocols in `yehan-channels`), or a scan
//! with the phone in NetEase's window. Either way the one-time ticket is handed to the
//! game over the window message protocol the game itself uses with its launcher.
//!
//! The approach and the wire format were first worked out by the GPL-3.0 project
//! idv-login (https://github.com/KKeygen/idv-login, `src/fever_bridge.py` and
//! `src/fever_ipc.py`, v6.3.4); this is an independent Rust implementation of it
//! under the same licence.
//!
//! HARD RULES
//! - NetEase passwords and codes are typed into NetEase's window only; this crate never
//!   sees them. The few channels without a login page get a form of 夜函: what is typed
//!   there goes to that channel once and is never stored.
//! - Tickets are never logged or stored and go to the game only. What a channel login
//!   leaves behind is stored encrypted (`store`) and never logged.
//! - Must run in its own process: the component cannot be unloaded safely.

#[cfg(not(windows))]
compile_error!("yehan-mpay only supports Windows");

pub mod channel;
pub mod component;
pub mod courier;
mod direct;
pub mod gate;
mod helper;
pub mod link;
pub mod proto;
mod pump;
pub mod signin;
mod store;
pub mod web;
pub mod wire;

pub(crate) const COURIER_ARG: &str = "--courier";
pub(crate) const SIGN_IN_ARG: &str = "--sign-in";

/// 夜函's program file also serves as courier and sign-in process. Call first thing in
/// `main`; returns `false` when this is an ordinary start. `assets` reads the files of
/// the built frontend, for the header of the channel login window.
pub fn run_helper_process(assets: web::Assets) -> bool {
    let args: Vec<String> = std::env::args().skip(1).take(2).collect();
    match args.as_slice() {
        [mode, name] if mode == COURIER_ARG => {
            if let Some((commands, events, launcher)) = link::connect(name) {
                courier::run(commands, events, launcher);
            }
            true
        }
        [mode, options] if mode == SIGN_IN_ARG => match serde_json::from_str(options) {
            Ok(options) => signin::run(&options, assets),
            Err(_) => true,
        },
        _ => false,
    }
}
