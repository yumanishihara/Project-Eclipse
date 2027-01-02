//! Shared logic for the Eclipse desktop application.
//!
//! Nothing outside `platform` depends on an operating system. The desktop shell
//! (Tauri) and the Native Messaging Host are thin layers over this crate.

pub mod activity;
pub mod browsers;
pub mod cache;
pub mod cleanup;
pub mod engine;
pub mod framing;
pub mod inference;
pub mod ipc;
pub mod library;
pub mod model;
pub mod platform;
pub mod protocol;
pub mod registration;
pub mod rules;
pub mod schedule;
pub mod store;
pub mod ui;
pub mod usage;
pub mod util;

pub use engine::Engine;
