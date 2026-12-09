// Generated from the real world DB (effective creature rows, patch <= 10, spawned in the open
// world or a dungeon, critters left out) by forge's creature stats analysis; Blizzard's own
// numbers. Don't edit by hand.

/// The levels the tables cover: 1 to this.
pub const LEVELS: usize = 63;

/// Per level, the health multiplier most normal creatures of that level have (rares follow it
/// too): 83% of them sit exactly on it.
pub const NORMAL_HEALTH: [f32; LEVELS] = [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.02, 1.02, 1.02, 1.02, 1.02, 1.05, 1.05, 1.05, 1.05, 1.05,
    1.1, 1.1, 1.1, 1.1, 1.1, 1.15, 1.15, 1.15, 1.15, 1.15,
    1.2, 1.2, 1.2, 1.2, 1.2, 1.25, 1.25, 1.25, 1.25, 1.25,
    1.3, 1.3, 1.3, 1.3, 1.3, 1.35, 1.35, 1.35, 1.35, 1.35,
    1.35, 1.35, 1.35,
];

/// Per level, the damage multiplier most normal creatures that fight have (no NPC flag, not
/// civilian).
pub const NORMAL_DAMAGE: [f32; LEVELS] = [
    1.3, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0,
];

/// An elite's health multiplier at every level: 59% of world and dungeon elites, 80% of
/// dungeon trash.
pub const ELITE_HEALTH: f32 = 3.0;

/// Per level, the damage multiplier most elites with the usual health have.
pub const ELITE_DAMAGE: [f32; LEVELS] = [
    1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7,
    1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7,
    1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7,
    1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.7, 1.9, 2.0, 2.0,
    2.1, 2.1, 2.4, 2.5, 2.6, 2.7, 2.8, 2.9, 3.0, 3.1,
    3.1, 3.3, 3.4, 3.5, 3.25, 3.85, 3.8, 3.9, 4.0, 5.0,
    5.0, 5.0, 5.0,
];

/// A racial leader's health and damage multipliers (all 6 of them).
pub const LEADER: (f32, f32) = (300.0, 15.0);
