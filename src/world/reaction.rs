//! How a spawn feels about "you", for the colours of its selection ring and overhead name.
//!
//! The client paints both with one selector (benilla's `target/ring.rs`, the reference's
//! `GetSelectionCircleColor`): an NPC by its reaction rank toward the player (0-1 red, 2 orange,
//! 3 yellow, 4+ green), a dead one gray. The rank comes from the unit's `FactionTemplate.dbc` row:
//! a faction with a reputation slot by the player's standing (the race's base, the wire's 0 for a
//! new character), any other by the template comparator against the player's race template.
//!
//! forge has no player, so it asks both sides: a new Human and a new Orc warrior, and keeps the
//! friendlier answer. Alliance and Horde NPCs both read green; anything else reads as it does in
//! game for either side (Booty Bay's goblins yellow, wild beasts red). That is the only place
//! forge's colours differ from the client's.

use bevy::prelude::*;

use benilla_assets::{AssetSet, LockRecover, WorldAssets};
use benilla_formats::{load_faction_catalog, reputation_rank, FactionCatalog, Reaction};

use crate::db::Spawn;
use crate::records::spawns::SpawnKind;

pub struct ReactionPlugin;

impl Plugin for ReactionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_factions.after(AssetSet::Open)).add_systems(Update, follow_factions);
    }
}

/// `FactionTemplate.dbc` and friends; absent if they failed to load, and every unit then reads
/// neutral, as in the client.
#[derive(Resource)]
pub struct Factions(pub FactionCatalog);

fn load_factions(mut commands: Commands, world_assets: Option<Res<WorldAssets>>) {
    let Some(world_assets) = world_assets else {
        return;
    };
    let mut chain = world_assets.chain.lock_recover();
    match load_faction_catalog(&mut chain) {
        Ok(catalog) => commands.insert_resource(Factions(catalog)),
        Err(e) => warn!("forge: faction tables unavailable, rings and names read neutral ({e:#})"),
    }
}

/// The world follows the faction tables as the game has them now: when they change (a faction
/// editor save, an undo, the changes folder read again), they are read again from the client
/// (forge's patch included), and so are the faction names the editors show. The rings and names
/// take their colours from [`Factions`] each frame, so they follow at once.
pub fn follow_factions(
    mut commands: Commands,
    db: Res<crate::db::Db>,
    folder: Option<Res<crate::changes::folder::ChangesFolder>>,
    mut catalogs: ResMut<crate::client::catalog::Catalogs>,
    mut seen: Local<u64>,
) {
    let Some(folder) = folder else { return };
    if *seen == db.factions_gen {
        return;
    }
    *seen = db.factions_gen;
    match folder.client().chain() {
        Ok(mut chain) => {
            match load_faction_catalog(&mut chain) {
                Ok(catalog) => commands.insert_resource(Factions(catalog)),
                Err(e) => warn!("forge: reading the faction tables: {e:#}"),
            }
            catalogs.read_factions(&mut chain);
        }
        Err(e) => warn!("forge: reading the faction tables: {e:#}"),
    }
}

/// The selector's colour classes that can occur without a player, plus forge's own for
/// gameobjects, which the client never rings or names.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tint {
    Hostile,
    Unfriendly,
    Neutral,
    Friendly,
    Dead,
    /// forge only: a gameobject's ring and name.
    Object,
}

impl Tint {
    /// The selector's palette. `linear_rgb` passes the authored bytes raw, as benilla does: the
    /// framebuffer is gamma-encoded.
    pub fn color(self) -> Color {
        match self {
            Tint::Hostile => Color::linear_rgb(1.0, 0.0, 0.0),
            Tint::Unfriendly => Color::linear_rgb(1.0, 0.502, 0.0),
            Tint::Neutral => Color::linear_rgb(1.0, 1.0, 0.0),
            Tint::Friendly => Color::linear_rgb(0.0, 1.0, 0.0),
            Tint::Dead => Color::linear_rgb(0.498, 0.498, 0.498),
            Tint::Object => Color::linear_rgb(1.0, 1.0, 1.0),
        }
    }
}

/// `UNIT_STAND_STATE_DEAD`: a creature spawned as a corpse.
const STAND_DEAD: u8 = 7;
/// The client caps the unit reaction at Revered.
const REACTION_CAP: u8 = 6;

/// The stand-in characters' race and class bytes (1-based): a Human and an Orc warrior.
const VIEWERS: [(u8, u8); 2] = [(1, 1), (2, 1)];

/// The spawn's colour: its friendlier reaction toward a new Alliance or Horde character.
pub fn tint(s: &Spawn, factions: Option<&Factions>) -> Tint {
    if s.kind == SpawnKind::GameObject {
        return Tint::Object;
    }
    if s.stand_state == STAND_DEAD {
        return Tint::Dead;
    }
    faction_tint(s.faction, factions)
}

/// A faction template's colour: its friendlier reaction toward a new Alliance or Horde
/// character (the creature editor shows it beside the faction).
pub fn faction_tint(faction: u32, factions: Option<&Factions>) -> Tint {
    let catalog = factions.map(|f| &f.0);
    let best = VIEWERS
        .iter()
        .map(|&viewer| rank(faction, catalog, viewer))
        .max()
        .unwrap_or(Reaction::Neutral as u8);
    match best.min(REACTION_CAP) {
        0..=1 => Tint::Hostile,
        2 => Tint::Unfriendly,
        3 => Tint::Neutral,
        _ => Tint::Friendly,
    }
}

/// The unit template's reaction rank toward a new character of `race`/`class` (benilla's
/// `template_reaction` with no forced reactions, no PvP flag and a standing of 0 everywhere).
fn rank(template: u32, catalog: Option<&FactionCatalog>, (race, class): (u8, u8)) -> u8 {
    let neutral = Reaction::Neutral as u8;
    let Some(catalog) = catalog else {
        return neutral;
    };
    let (Some(unit), Some(me)) = (catalog.template(template), catalog.race_template(race)) else {
        return neutral;
    };
    if let Some(info) = catalog.reputation_faction(unit.faction) {
        return reputation_rank(info.base_for(race, class));
    }
    unit.reaction_toward(me) as u8
}
