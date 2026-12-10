//! Records: what the editors edit, as rows of the world database and the client's tables.
//!
//! [`record`] is the shape they share: one thing as its rows in several tables, edited as a
//! copy and saved as the rows that differ. Each kind of record has a module that lists,
//! reads, saves and makes them, with its own pieces under it:
//!
//! - [`quests`] (`delete`, and Blizzard's reward tables in `rewards`);
//! - [`creatures`] (`delete`);
//! - [`gameobjects`] (`delete`, and what each type's numbers mean in `types`);
//! - [`items`] (`delete`, what the numbers mean in `types`, Blizzard's weapon damage in
//!   `weapon_damage`);
//! - [`displays`]: creature displays, most of them rows of the client's tables;
//! - [`factions`]: factions and their templates, saved to the server's rows and the client's
//!   tables together;
//! - [`item_sets`]: item sets, saved to the client's table and to each piece's own Set
//!   together;
//! - [`suffixes`]: random suffixes ("of the Owl"), rows of the client's table;
//! - [`enchants`]: enchantments ("+3 Intellect"), rows of the client's table;
//! - [`spells`]: spells, saved to the server's row and the client's table together
//!   (`corrections`: the server's tables that replace some of a spell's columns; `users`:
//!   what names a spell);
//! - [`lists`]: loot tables, vendor and trainer lists, gossip menus, spell lists, AI events:
//!   edited inside the record that names them (`gossip`, and `loot_suggest` for Suggest);
//! - [`locks`]: `Lock.dbc` rows, edited inside the object or item that names them;
//! - [`pages`]: readable text (`page_text`), edited inside the item or object that shows it;
//! - [`conditions`]: checks (`conditions`) that loot, gossip, AI events, scripts and quests
//!   name by id (`types`: what each type checks);
//! - [`scripts`]: script steps (`*_scripts`), edited inside what runs them or in the Scripts
//!   editor (`commands`: what a step can do);
//! - [`spawns`]: a spawn's rows (add, move, delete, with everything that hangs off it);
//! - [`names`]: names for ids nothing edits yet (game events, area triggers).
//!
//! Shared by the kinds: [`delete`] (the plan a delete fills in: what goes, what else changes,
//! what blocks it), [`sql`] (the next free id, whether a table has a column…) and [`broadcast`]
//! (the words creatures say, shown by gossip and scripts alike).
//!
//! None of these writes anything: each returns the rows to change as
//! [`crate::changes::history::Item`]s, and the database worker ([`crate::db`]) records them.

pub mod broadcast;
pub mod conditions;
pub mod creatures;
pub mod delete;
pub mod displays;
pub mod factions;
pub mod gameobjects;
pub mod item_sets;
pub mod enchants;
pub mod suffixes;
pub mod items;
pub mod lists;
pub mod locks;
pub mod names;
pub mod pages;
pub mod quests;
pub mod record;
pub mod scripts;
pub mod spawns;
pub mod spells;
pub mod sql;

/// Who uses something others can share (a lock, a text): (what, entry, name), e.g.
/// ("object", 2843, "Battered Chest").
pub type Users = Vec<(&'static str, u32, String)>;
