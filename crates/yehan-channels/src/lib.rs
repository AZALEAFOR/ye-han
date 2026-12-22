//! Channel (渠道服) accounts without a phone: the player signs in once on the channel's
//! own page, 夜函 keeps the result on this computer and confirms the game's sign-in with
//! it from then on.
//!
//! This crate holds the protocols only. It draws nothing (`Host` does), so every channel
//! can be tested offline with `testing::{FakeHost, FakeHttp}`.
//!
//! The protocols were worked out by the GPL-3.0 project idv-login
//! (https://github.com/KKeygen/idv-login, `src/channelHandler`, commit of 2026-12);
//! this is a Rust implementation of them under the same licence.
//!
//! HARD RULES
//! - Passwords and codes typed into a form are used for that one request; never stored.
//! - Credentials leave this computer only towards the channel itself and NetEase.
//! - Nothing personal in errors: they name the step and the server's code.
//! - No channel account was available while this was written. Do not call any of it
//!   tested against the real service.

pub mod adapters;
pub mod codec;
pub mod confirm;
pub mod cookies;
pub mod device;
pub mod host;
pub mod http;
pub mod params;
pub mod sauth;
#[cfg(test)]
pub mod testing;
mod types;

pub use types::*;
