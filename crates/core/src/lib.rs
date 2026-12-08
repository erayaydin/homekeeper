//! Watcher engine, config and allowlist for Homekeeper.

/// The program's name as people see it.
pub const TITLE: &str = "Homekeeper";

pub mod accept;
pub mod allow;
pub mod baseline;
pub mod batch;
pub mod check;
pub mod config;
pub mod daemon;
pub mod edit;
pub mod engine;
pub mod expand;
pub mod lists;
pub mod login;
pub mod pause;
pub mod pending;
pub mod roots;
pub mod scan;
pub mod store;
pub mod walk;
pub mod watch;
