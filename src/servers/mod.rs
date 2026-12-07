//! The programs forge starts and stops: the login server, the world server and the game.
//!
//! - [`process`]: one program forge runs (its console, how it is stopped, its port);
//! - [`realmd`]: the login server;
//! - [`play`]: ▶ Play, ↻ Restart and ■ Stop: the world server and the game.

pub mod play;
pub mod process;
pub mod realmd;
