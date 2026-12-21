//! 夜函 core crate. Pure logic only: no file system, no processes, no network.
//! Everything here is deterministic and unit-testable; time is passed in.

pub mod clientlog;
pub mod contract;
pub mod flow;
pub mod providers;
pub mod search;

pub use contract::*;
