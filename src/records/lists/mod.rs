//! Lists: tables whose rows share an id, and nothing else. A loot table *is* its rows in
//! `creature_loot_template` with that `entry`; a creature's `loot_id` only points at it, and every
//! creature pointing at the same id drops from the same list. Vendor and trainer lists, equipment
//! sets and the shared drop lists (`reference_loot_template`, which loot rows point at with a
//! negative `mincountOrRef`) work the same way. A creature's own vendor items and trainer spells
//! are lists too, under its own entry.
//!
//! A list is edited inside its owner's editor (a creature's loot in the creature editor; the
//! page's `ui/src/lists/`, answered by `web/lists.rs`) through these: the ids of a kind
//! ([`index`]), one list ([`load`]), who uses it ([`users`]), and saving, in the owner's own
//! change ([`save_attached`]).

pub mod gossip;
pub mod loot_suggest;

mod kinds;
mod names;
mod read;
mod save;
mod used_by;

pub use kinds::*;
pub use names::*;
pub use read::*;
pub use save::*;
pub use used_by::*;

use std::collections::HashMap;
use std::path::Path;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, History, HistoryError, Item};
use crate::records::record::{self, int, Record};

/// What a gossip menu's editor reads besides its rows.
#[derive(Clone, Debug, Default)]
pub struct GossipInfo {
    /// Condition id → what it checks ("Quest rewarded (8): 123, 0").
    pub conditions: HashMap<u32, String>,
    /// `gossip_scripts` id → its steps (command and comment), read only.
    pub scripts: HashMap<u32, Vec<String>>,
    /// `npc_text` id → the other menus showing it.
    pub text_others: HashMap<u32, Vec<u32>>,
    /// `broadcast_text` id → how many places outside this menu use it (other texts and menus,
    /// scripts' talk steps).
    pub broadcast_others: HashMap<u32, u32>,
    /// `points_of_interest` id → its name.
    pub poi: HashMap<u32, String>,
    /// The next free `npc_text` and `broadcast_text` ids.
    pub next_text: u32,
    pub next_broadcast: u32,
}

/// Who uses a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum User {
    /// A creature (entry, name).
    Creature(u32, String),
    /// Another list (a loot table using a shared drop list, a menu opening a menu).
    List(&'static str, u32),
    /// A gameobject (entry, name): a quest giver or goober showing a gossip menu.
    Object(u32, String),
    /// An item (entry, name): one opening into its contents, or disenchanting into a table.
    Item(u32, String),
}

impl User {
    /// Whether it is this creature, object or item.
    pub fn is(&self, owner: Owner, entry: u32) -> bool {
        match (self, owner) {
            (User::Creature(e, _), Owner::Creature)
            | (User::Object(e, _), Owner::Object)
            | (User::Item(e, _), Owner::Item) => *e == entry,
            _ => false,
        }
    }

    /// "Hogger (448)", "Battered Chest (object 2843)", "Linen Cloth (item 2589)",
    /// "loot 448".
    pub fn text(&self) -> String {
        match self {
            User::Creature(e, n) => format!("{n} ({e})"),
            User::Object(e, n) => format!("{n} (object {e})"),
            User::Item(e, n) => format!("{n} (item {e})"),
            User::List(k, i) => format!("{k} {i}"),
        }
    }
}

/// A list in the editor's list of ids.
#[derive(Clone, Debug)]
pub struct ListSummary {
    pub id: u32,
    pub rows: u32,
    /// How many creatures (or tables) use it.
    pub users: u32,
    /// The first user's name (or "loot table #N").
    pub first: String,
    /// Every user's name, lowercase, for the search.
    pub names_lc: String,
}

/// A shared drop list's items, for the loot layout's ▸: (item, chance).
pub type RefItems = Vec<(u32, f64)>;

/// One list, loaded.
#[derive(Clone, Debug)]
pub struct ListRecord {
    pub kind: &'static ListKind,
    pub id: u32,
    /// Its rows (one part), with the table's new-row template and ranges.
    pub record: Record,
    pub users: Vec<User>,
    /// The shared drop lists its rows point at, with their items.
    pub references: HashMap<u32, RefItems>,
    /// A gossip menu's texts' and options' extras.
    pub gossip: Option<Box<GossipInfo>>,
    /// A spell list's `creature_spells_scripts` (AI events: `creature_ai_scripts`) steps by
    /// script id (read only).
    pub scripts: HashMap<u32, Vec<String>>,
    /// AI events' extras.
    pub ai: Option<Box<AiInfo>>,
}

/// What the AI events editor reads besides the rows.
#[derive(Clone, Debug, Default)]
pub struct AiInfo {
    /// Condition id → what it checks.
    pub conditions: HashMap<u32, String>,
    /// Event ids free in both DBs for new events: the creature's entry × 100 + 1 … 99 first
    /// (VMaNGOS' habit), then past the highest.
    pub free_ids: Vec<u32>,
}

#[cfg(test)]
mod db_tests;
