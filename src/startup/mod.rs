//! What forge needs before it has a world, and what it keeps between runs.
//!
//! - [`config`]: `forge.toml`, beside the executable (the folders, the database login, the
//!   viewer's settings);
//! - [`setup`]: the start menu. Nothing loads until the folders and the database check out;
//! - [`state`]: where the camera was, to open there again;
//! - [`window_size`]: forge's own window (maximized, or a fixed size, never resized by hand).

pub mod config;
pub mod setup;
pub mod state;
pub mod window_size;
