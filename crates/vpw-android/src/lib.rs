//! Native Android host for the Rust player.
#[cfg(target_os = "android")]
mod android;
pub mod application;
pub mod library;
pub mod session;
