//! What the world view's keys edit. The mode bar that picked it is gone (another idea is planned
//! for that spot), so forge is always in Spawn edit:
//!
//! - **Spawn edit:** G move, R turn, B snap to ground, N add, Del delete ([`crate::world::spawn_edit`]).
//!
//! The `spawns()` checks stay, for modes to come.
//!
//! Rule: editing in forge is always deliberate. Nothing changes by dragging; every world
//! edit starts with a key or button.

use bevy::prelude::*;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorldMode {
    #[default]
    SpawnEdit,
}

impl WorldMode {
    /// Whether spawns can be changed in the world view.
    pub fn spawns(self) -> bool {
        self == WorldMode::SpawnEdit
    }
}

/// Why a world edit is greyed out in another mode.
pub const NEEDS_SPAWN_EDIT: &str = "Switch to Spawn edit to change spawns";
