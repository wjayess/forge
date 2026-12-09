//! Creature templates for the creature editor (the page's `ui/src/editors/creature/`,
//! answered by `web/creature.rs`): the list, one template with the rows that belong to it,
//! saving the edits, and new creatures.
//!
//! A creature's record is every `creature_template` patch row of its entry, its translations
//! (`locales_creature`) and reputation on kill (`creature_onkill_reputation`). The lists it names
//! (loot, equipment, vendor and trainer lists) are records of their own ([`crate::records::lists`]),
//! edited in place and saved in the creature's change ([`save_all`]): the creature only holds
//! their ids.
//!
//! The quests it starts and ends are read alongside, read only: the quest editor owns those rows.
//!
//! `delete.rs` plans and makes a creature's deletion; `stats.rs` is what its Combat rows work
//! its health, damage, armor and mana out from, with Blizzard's usual multipliers
//! (`stat_data.rs`, generated).

pub mod delete;
mod stat_data;
pub mod stats;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, History, HistoryError, Item, Row};
use crate::records::record::{self, Record};

pub(crate) const TEMPLATE: &str = "creature_template";

/// The tables a creature's record reads by its entry, and the column holding it.
pub const CREATURE_PARTS: &[(&str, &str)] = &[
    ("creature_template", "entry"),
    ("locales_creature", "entry"),
    ("creature_onkill_reputation", "creature_id"),
];

/// A creature as the list shows it (its effective row).
#[derive(Clone, Debug)]
pub struct CreatureSummary {
    pub entry: u32,
    pub name: String,
    pub subname: String,
    pub level_min: i64,
    pub level_max: i64,
    pub display: u32,
    pub rank: i64,
    pub kind: i64,
}

/// One creature, loaded.
#[derive(Clone, Debug)]
pub struct CreatureRecord {
    pub entry: u32,
    pub record: Record,
    /// Quests it starts and ends (ids).
    pub starts: Vec<u32>,
    pub ends: Vec<u32>,
    /// Quests with it as an objective: (quest, title, "Kill" …), for the header.
    pub objective_of: Vec<(u32, String, &'static str)>,
    /// The server's patch (`WowPatch`): which `creature_template` row it uses.
    pub patch: u32,
}

impl CreatureRecord {
    /// The index of the `creature_template` row the server uses.
    pub fn effective(&self) -> Option<usize> {
        crate::records::quests::effective_index(self.record.rows("creature_template"), self.patch)
    }
}

/// entry, patch, name, subname, level_min, level_max, display_id1, rank, type.
type SummaryRow = (u32, u32, Option<String>, Option<String>, i64, i64, i64, i64, i64);

/// Every creature's effective row, by entry.
pub fn list(conn: &mut Conn, world: &str, patch: u32) -> Result<Vec<CreatureSummary>, HistoryError> {
    let rows: Vec<SummaryRow> = conn.exec(
        format!(
            "SELECT `entry`, `patch`, `name`, `subname`, `level_min`, `level_max`, \
                    `display_id1`, `rank`, `type` \
             FROM {}.`creature_template` WHERE `patch` <= ? ORDER BY `entry`, `patch`",
            q(world)
        ),
        (patch,),
    )?;
    let mut out: Vec<CreatureSummary> = Vec::new();
    for (entry, _, name, subname, level_min, level_max, display, rank, kind) in rows {
        let name = name.unwrap_or_default();
        let subname = subname.unwrap_or_default();
        let s = CreatureSummary {
            entry,
            name,
            subname,
            level_min,
            level_max,
            display: display.max(0) as u32,
            rank,
            kind,
        };
        // Rows come by entry then patch: a later one replaces the earlier.
        match out.last_mut() {
            Some(last) if last.entry == entry => *last = s,
            _ => out.push(s),
        }
    }
    Ok(out)
}

/// One creature with its rows and its quests.
pub fn load(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    entry: u32,
) -> Result<CreatureRecord, HistoryError> {
    let specs: Vec<(&str, &str, Value)> = CREATURE_PARTS
        .iter()
        .map(|(t, c)| (*t, *c, Value::from(entry)))
        .collect();
    let rec = record::load(conn, world, &specs)?;
    if rec.rows("creature_template").is_empty() {
        return Err(HistoryError::Other(format!("there is no creature {entry}")));
    }
    let quests = |conn: &mut Conn, table: &str| -> Result<Vec<u32>, HistoryError> {
        if !crate::records::sql::has_column(conn, world, table, "id")? {
            return Ok(Vec::new());
        }
        Ok(conn.exec(
            format!(
                "SELECT DISTINCT `quest` FROM {}.{} WHERE `id` = ? ORDER BY `quest`",
                q(world),
                q(table)
            ),
            (entry,),
        )?)
    };
    let starts = quests(conn, "creature_questrelation")?;
    let ends = quests(conn, "creature_involvedrelation")?;
    let objective_of = crate::records::quests::objective_of(conn, world, patch, crate::records::quests::ObjectiveOf::Creature(entry))?;
    Ok(CreatureRecord {
        entry,
        record: rec,
        starts,
        ends,
        objective_of,
        patch,
    })
}

/// Other creatures (not `except`) whose template rows have `column` = `id`: (entry, name of
/// the effective row).
pub fn users_of(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    column: &str,
    id: u32,
    except: u32,
) -> Result<Vec<(u32, String)>, HistoryError> {
    let rows: Vec<(u32, Option<String>)> = conn.exec(
        format!(
            "SELECT t.`entry`, (SELECT n.`name` FROM {w}.`creature_template` n \
                WHERE n.`entry` = t.`entry` AND n.`patch` <= ? ORDER BY n.`patch` DESC LIMIT 1) \
             FROM {w}.`creature_template` t WHERE t.{c} = ? AND t.`entry` <> ? \
             GROUP BY t.`entry` ORDER BY t.`entry`",
            w = q(world),
            c = q(column)
        ),
        (patch, id, except),
    )?;
    Ok(rows
        .into_iter()
        .map(|(e, n)| (e, n.unwrap_or_default()))
        .collect())
}

/// The next free creature entry.
pub fn next_creature_entry(conn: &mut Conn, world: &str) -> Result<u32, HistoryError> {
    crate::records::sql::next_id(conn, world, TEMPLATE, "entry")
}

/// The items that save `after` over `before` (empty when nothing changed).
pub fn save_items(
    h: &mut History,
    conn: &mut Conn,
    before: &CreatureRecord,
    after: &Record,
) -> Result<Vec<Item>, HistoryError> {
    record::diff_record(h, conn, &before.record, after)
}

pub use crate::records::lists::AttachedSave;

/// The items that save a creature and the lists edited with it
/// ([`crate::records::lists::save_attached`]).
#[allow(clippy::too_many_arguments)]
pub fn save_all(
    h: &mut History,
    conn: &mut Conn,
    world: &str,
    patch: u32,
    before: &CreatureRecord,
    after: &Record,
    lists: &[AttachedSave],
    promotes: &[crate::records::lists::Promote],
) -> Result<Vec<Item>, HistoryError> {
    let mut after = after.clone();
    let mut items =
        crate::records::lists::save_attached(h, conn, world, patch, TEMPLATE, &mut after, lists)?;
    items.extend(crate::records::lists::save_promotes(h, conn, world, patch, TEMPLATE, &mut after, promotes)?);
    items.extend(save_items(h, conn, before, &after)?);
    Ok(items)
}

/// A new creature, as the New creature wizard describes it.
#[derive(Clone, Debug, Default)]
pub struct NewCreature {
    pub entry: u32,
    pub name: String,
    pub subname: String,
    pub level_min: i64,
    pub level_max: i64,
    /// `FactionTemplate` id.
    pub faction: i64,
    pub display: i64,
    /// Equipment set to use (0 = none): copied from the creature whose look was taken.
    pub equipment: i64,
    pub rank: i64,
    pub kind: i64,
    /// `unit_class`: 1, 2, 4 or 8 (mangosd won't start with another).
    pub class: i64,
    pub npc_flags: i64,
    /// Its health and damage multipliers: the usual for its rank and level, which the page
    /// works out ([`stats`]).
    pub health_multiplier: f64,
    pub damage_multiplier: f64,
}

/// The history items that add `nc` to `world`: one `creature_template` row (patch 0, the
/// table's defaults, then the wizard's values). Refused when the id is taken.
pub fn new_creature(
    conn: &mut Conn,
    world: &str,
    nc: &NewCreature,
) -> Result<Vec<Item>, HistoryError> {
    if crate::records::sql::has_row(conn, world, TEMPLATE, "entry", nc.entry)? {
        return Err(HistoryError::Other(format!("creature {} already exists", nc.entry)));
    }
    if nc.entry == 0 || nc.name.trim().is_empty() {
        return Err(HistoryError::Other("a creature needs an id and a name".into()));
    }
    if nc.display <= 0 {
        return Err(HistoryError::Other("a creature needs a display (its look)".into()));
    }
    Ok(vec![Item {
        table: "creature_template".into(),
        before: None,
        after: Some(new_row(conn, world, nc)?),
    }])
}

fn new_row(conn: &mut Conn, world: &str, nc: &NewCreature) -> Result<Row, HistoryError> {
    let mut row = crate::records::sql::default_row(conn, world, "creature_template")?;
    let mut int = |c: &str, v: i64| record::set_int(&mut row, c, v);
    int("entry", nc.entry as i64);
    int("patch", 0);
    int("level_min", nc.level_min);
    int("level_max", nc.level_max.max(nc.level_min));
    int("faction", nc.faction);
    int("display_id1", nc.display);
    // One look, always picked.
    int("display_probability1", 1);
    int("display_total_probability", 1);
    int("equipment_id", nc.equipment);
    int("rank", nc.rank);
    int("type", nc.kind);
    int("unit_class", nc.class);
    int("npc_flags", nc.npc_flags);
    record::set_float(&mut row, "health_multiplier", nc.health_multiplier);
    record::set_float(&mut row, "damage_multiplier", nc.damage_multiplier);
    record::set_text(&mut row, "name", nc.name.trim());
    record::set_text(&mut row, "subname", nc.subname.trim());
    Ok(row)
}

/// The classes `creature_classlevelstats` has: mangosd won't start with a creature of any
/// other (0 included: it exits at "Missing creature CLS data").
pub(crate) const CLASSES: &[(i64, &str)] = &[
    (1, "Warrior"),
    (2, "Paladin"),
    (4, "Rogue"),
    (8, "Mage"),
];

/// `npc_flags` (`UNIT_NPC_FLAG_*`, 1.12).
pub(crate) const NPC_FLAGS: &[(i64, &str)] = &[
    (0x1, "Gossip"),
    (0x2, "Quest giver"),
    (0x4, "Vendor"),
    (0x8, "Flight master"),
    (0x10, "Trainer"),
    (0x20, "Spirit healer"),
    (0x40, "Spirit guide"),
    (0x80, "Innkeeper"),
    (0x100, "Banker"),
    (0x200, "Petitioner"),
    (0x400, "Tabard designer"),
    (0x800, "Battlemaster"),
    (0x1000, "Auctioneer"),
    (0x2000, "Stable master"),
    (0x4000, "Repairs"),
];

#[cfg(test)]
mod db_tests;
