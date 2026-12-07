//! The world view: what forge draws with benilla's engine, and what the mouse and keys do
//! in it.
//!
//! - Getting around: [`camera`] (the fly camera), [`nav`] (teleports, the map list, where
//!   the camera is), [`loading`] (the game's loading screen), [`fps`] (the frame cap);
//! - Spawns: [`spawns`] (every spawn of the map and which is picked), [`models`] (their real
//!   models), [`names`] (the names over them), [`reaction`] (their colours), [`ring`] (the
//!   selection ring), [`occlusion`] (what hides what), [`server_areas`] (which zone a spot
//!   is in);
//! - Editing: [`mode`] (what the world keys edit), [`spawn_edit`] (move, turn, place),
//!   [`editing`] (delete, add, undo), [`esc`] (what Esc backs out of);
//! - [`sound`]: the ▶ buttons' sounds, played from the client's files.

pub mod camera;
pub mod editing;
pub mod esc;
pub mod fps;
pub mod loading;
pub mod mode;
pub mod models;
pub mod names;
pub mod nav;
pub mod occlusion;
pub mod reaction;
pub mod ring;
pub mod server_areas;
pub mod sound;
pub mod spawn_edit;
pub mod spawns;
