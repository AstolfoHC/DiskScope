//! DiskScope library: all business logic lives here, front-ends (CLI/TUI)
//! only render it.

#![forbid(unsafe_code)]

pub mod alerts;
pub mod cli;
pub mod config;
pub mod device;
pub mod health;
pub mod history;
pub mod smart;
pub mod tui;
pub mod util;
pub mod wear;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
