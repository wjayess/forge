//! Factions for the faction editor: who a creature or object sides with, and the reputation a
//! player has with it.
//!
//! A faction is kept twice, and forge saves both in one change:
//! - the server's rows, which VMaNGOS reads: `faction` (its reputation slot, who starts with what
//!   standing, its parent, name and description), `locales_faction` (the name and description
//!   in the other languages) and `faction_template` (how its creatures and objects react: the
//!   groups it is in, is friendly and hostile to, and up to 4 enemy and 4 friend factions). Each
//!   has a row per client build; the server uses the newest at or below 1.12.1's
//!   ([`record::served`]), and that is the one the editor edits.
//! - the client's tables, which the game reads (names, the reputation list, the colour of a
//!   creature's name): `Faction.dbc` and `FactionTemplate.dbc`, made from those rows on Save
//!   ([`client_rows`]) and written through [`crate::client::tables`].
//!
//! A creature or object names a template (`creature_template.faction`), never a faction: the
//! editor shows each template with how many name it. A template not saved yet can be taken out
//! again; a saved one stays (spells, scripts and the client's races name templates too).

use std::collections::HashMap;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, History, HistoryError, Item, Row};
use crate::client::dbc_table::{id_of, DbcTable};
use crate::client::schemas::{FACTION, FACTION_TEMPLATE};
use crate::client::tables::{self, Client};
use crate::records::record::{self, int, set_int, set_text, text, Record};
use crate::records::sql;

/// The record's parts.
pub const FACTIONS: &str = "faction";
pub const LOCALES: &str = "locales_faction";
pub const TEMPLATES: &str = "faction_template";

/// The reputation list has this many slots (VMaNGOS' `MAX_FACTION_COUNT`); -1 = none.
pub const REPUTATION_SLOTS: i64 = 64;
/// The other client languages `locales_faction` holds (`name_loc1` … `name_loc6`); the client's
/// tables have 8 (`Name0` English … `Name7`), the 8th kept as the client has it.
const LOCALE_COUNT: usize = 6;

fn other(e: impl std::fmt::Display) -> HistoryError {
    HistoryError::Other(e.to_string())
}

/// One faction in the editor's list.
#[derive(Clone, Debug)]
pub struct FactionSummary {
    pub id: u32,
    pub name: String,
    /// Its parent faction (`team`, 0 = none).
    pub parent: u32,
    /// Its reputation list slot (-1 = none).
    pub reputation: i64,
    /// Its templates' ids, so a template's ✏ opens its faction.
    pub templates: Vec<u32>,
}

/// One of a faction's templates as the editor shows it.
#[derive(Clone, Debug)]
pub struct TemplateInfo {
    pub id: u32,
    /// The row of [`TEMPLATES`] the server uses.
    pub row: usize,
    /// How many creatures and gameobjects name it.
    pub creatures: u32,
    pub objects: u32,
}

/// A faction as read: its rows (every build), and which the server uses.
#[derive(Clone, Debug)]
pub struct FactionRecord {
    pub id: u32,
    pub record: Record,
    /// The row of [`FACTIONS`] the server uses.
    pub row: usize,
    pub templates: Vec<TemplateInfo>,
}

/// Every faction, by the rows the server uses.
pub fn list(conn: &mut Conn, world: &str) -> Result<Vec<FactionSummary>, HistoryError> {
    let w = q(world);
    let factions: Vec<(u32, i64, String, u32, i64)> =
        conn.query(format!("SELECT `id`, `build`, `name`, `team`, `reputation_list_id` FROM {w}.`faction` ORDER BY `id`, `build`"))?;
    let templates: Vec<(u32, i64, u32)> = conn.query(format!("SELECT `id`, `build`, `faction_id` FROM {w}.`faction_template` ORDER BY `id`, `build`"))?;
    // Ordered by build, the last row at or below 1.12.1's of each id is the one used.
    let mut used: HashMap<u32, FactionSummary> = HashMap::new();
    for (id, build, name, parent, reputation) in factions {
        if build <= record::BUILD {
            used.insert(id, FactionSummary { id, name, parent, reputation, templates: Vec::new() });
        }
    }
    let mut of_template: HashMap<u32, u32> = HashMap::new();
    for (id, build, faction) in templates {
        if build <= record::BUILD {
            of_template.insert(id, faction);
        }
    }
    let mut pairs: Vec<(u32, u32)> = of_template.into_iter().collect();
    pairs.sort_unstable();
    for (template, faction) in pairs {
        if let Some(f) = used.get_mut(&faction) {
            f.templates.push(template);
        }
    }
    let mut out: Vec<FactionSummary> = used.into_values().collect();
    out.sort_by_key(|f| f.id);
    Ok(out)
}

/// One faction with its translations and templates.
pub fn load(conn: &mut Conn, world: &str, id: u32) -> Result<FactionRecord, HistoryError> {
    let record = record::load(
        conn,
        world,
        &[(FACTIONS, "id", Value::from(id)), (LOCALES, "entry", Value::from(id)), (TEMPLATES, "faction_id", Value::from(id))],
    )?;
    let row = record::served(record.rows(FACTIONS)).ok_or_else(|| other(format!("there is no faction {id}")))?;
    let templates = templates(conn, world, &record)?;
    Ok(FactionRecord { id, record, row, templates })
}

/// The templates among a faction's rows, each by the row the server uses, with its users.
fn templates(conn: &mut Conn, world: &str, rec: &Record) -> Result<Vec<TemplateInfo>, HistoryError> {
    let rows = rec.rows(TEMPLATES);
    let mut ids: Vec<u32> = rows.iter().map(|r| int(r, "id") as u32).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut out = Vec::new();
    for id in ids {
        let mine: Vec<(usize, &Row)> = rows.iter().enumerate().filter(|(_, r)| int(r, "id") as u32 == id).collect();
        let Some(at) = record::served(&mine.iter().map(|(_, r)| (*r).clone()).collect::<Vec<_>>()) else { continue };
        let count = |conn: &mut Conn, table: &str| -> Result<u32, HistoryError> {
            let n: Option<u64> = conn.exec_first(format!("SELECT COUNT(DISTINCT `entry`) FROM {}.{} WHERE `faction` = ?", q(world), q(table)), (id,))?;
            Ok(n.unwrap_or(0) as u32)
        };
        out.push(TemplateInfo { id, row: mine[at].0, creatures: count(conn, "creature_template")?, objects: count(conn, "gameobject_template")? });
    }
    Ok(out)
}

/// The next free faction and template ids, past both the server's and the client's.
fn next_ids(conn: &mut Conn, world: &str, client: &Client) -> Result<(u32, u32), HistoryError> {
    let faction = sql::next_id(conn, world, FACTIONS, "id")?.max(client.read(&FACTION).map_err(other)?.next_id());
    let template = sql::next_id(conn, world, TEMPLATES, "id")?.max(client.read(&FACTION_TEMPLATE).map_err(other)?.next_id());
    Ok((faction, template))
}

/// The next free faction id.
pub fn next_id(conn: &mut Conn, world: &str, client: &Client) -> Result<u32, HistoryError> {
    Ok(next_ids(conn, world, client)?.0)
}

/// The client's rows for a faction as the server has it: its `Faction.dbc` row and a
/// `FactionTemplate.dbc` row per template, each the one the server uses. What the server has no
/// column for (the 8th language, the string flags) is kept from the client's row, or a new row
/// takes the string flags of the table's first.
fn client_rows(rec: &Record, factions: &DbcTable, templates: &DbcTable) -> (Option<Row>, Vec<Row>) {
    let faction = record::served(rec.rows(FACTIONS)).map(|at| {
        let f = &rec.rows(FACTIONS)[at];
        let id = int(f, "id") as u32;
        let mut row = factions.find(id).cloned().unwrap_or_else(|| {
            let mut r = factions.blank(id);
            if let Some(first) = factions.rows.first() {
                for c in ["NameFlags", "DescFlags"] {
                    set_int(&mut r, c, int(first, c));
                }
            }
            r
        });
        set_int(&mut row, "ReputationIndex", int(f, "reputation_list_id"));
        for k in 0..4 {
            set_int(&mut row, &format!("RaceMask{k}"), int(f, &format!("base_rep_race_mask{}", k + 1)));
            set_int(&mut row, &format!("ClassMask{k}"), int(f, &format!("base_rep_class_mask{}", k + 1)));
            set_int(&mut row, &format!("Base{k}"), int(f, &format!("base_rep_value{}", k + 1)));
            set_int(&mut row, &format!("RepFlags{k}"), int(f, &format!("reputation_flags{}", k + 1)));
        }
        set_int(&mut row, "Team", int(f, "team"));
        set_text(&mut row, "Name0", &text(f, "name"));
        set_text(&mut row, "Desc0", &text(f, "description"));
        let loc = rec.rows(LOCALES).first();
        for k in 1..=LOCALE_COUNT {
            set_text(&mut row, &format!("Name{k}"), &loc.map(|l| text(l, &format!("name_loc{k}"))).unwrap_or_default());
            set_text(&mut row, &format!("Desc{k}"), &loc.map(|l| text(l, &format!("description_loc{k}"))).unwrap_or_default());
        }
        row
    });
    let rows = rec.rows(TEMPLATES);
    let mut ids: Vec<u32> = rows.iter().map(|r| int(r, "id") as u32).collect();
    ids.sort_unstable();
    ids.dedup();
    let templates = ids
        .into_iter()
        .filter_map(|id| {
            let mine: Vec<Row> = rows.iter().filter(|r| int(r, "id") as u32 == id).cloned().collect();
            let t = &mine[record::served(&mine)?];
            let mut row = templates.find(id).cloned().unwrap_or_else(|| templates.blank(id));
            for (to, from) in [("Faction", "faction_id"), ("Flags", "faction_flags"), ("FactionGroup", "our_mask"), ("FriendGroup", "friendly_mask"), ("EnemyGroup", "hostile_mask")] {
                set_int(&mut row, to, int(t, from));
            }
            for k in 0..4 {
                set_int(&mut row, &format!("Enemy{k}"), int(t, &format!("enemy_faction{}", k + 1)));
                set_int(&mut row, &format!("Friend{k}"), int(t, &format!("friend_faction{}", k + 1)));
            }
            Some(row)
        })
        .collect();
    (faction, templates)
}

/// The history items that turn `before` into `after`: the server's rows, and the client's
/// rows made from them. A template row with id 0 is a new one and gets the next free id. A
/// template taken out goes from the client's table too.
pub fn save_items(conn: &mut Conn, h: &mut History, client: &Client, before: &Record, after: &Record) -> Result<Vec<Item>, HistoryError> {
    let world = h.world().to_string();
    let mut after = after.clone();
    let (_, mut next_template) = next_ids(conn, &world, client)?;
    for row in after.rows_mut(TEMPLATES).iter_mut().filter(|r| int(r, "id") == 0) {
        set_int(row, "id", i64::from(next_template));
        next_template += 1;
    }
    check_reputation(conn, &world, &after)?;
    let mut items = record::diff_record(h, conn, before, &after)?;

    let mut chain = client.chain().map_err(other)?;
    let factions = tables::read(&mut chain, &FACTION).map_err(other)?;
    let templates = tables::read(&mut chain, &FACTION_TEMPLATE).map_err(other)?;
    let (faction, rows) = client_rows(&after, &factions, &templates);
    items.extend(tables::put_items(&FACTION, &factions, faction.as_slice()));
    items.extend(tables::put_items(&FACTION_TEMPLATE, &templates, &rows));
    // Templates taken out: their client rows go with them.
    let kept: Vec<u32> = rows.iter().map(id_of).collect();
    let name = crate::client::schemas::table_name(&FACTION_TEMPLATE);
    for gone in before.rows(TEMPLATES).iter().map(|r| int(r, "id") as u32).filter(|id| !kept.contains(id)) {
        if let Some(old) = templates.find(gone) {
            if !items.iter().any(|i| i.table == name && i.before.as_ref().is_some_and(|b| id_of(b) == gone)) {
                items.push(Item { table: name.clone(), before: Some(old.clone()), after: None });
            }
        }
    }
    Ok(items)
}

/// A faction's reputation slot must be in the list and its own.
fn check_reputation(conn: &mut Conn, world: &str, rec: &Record) -> Result<(), HistoryError> {
    let Some(at) = record::served(rec.rows(FACTIONS)) else { return Ok(()) };
    let f = &rec.rows(FACTIONS)[at];
    let slot = int(f, "reputation_list_id");
    if slot < 0 {
        return Ok(());
    }
    if slot >= REPUTATION_SLOTS {
        return Err(other(format!("the reputation list has {REPUTATION_SLOTS} places (0–{})", REPUTATION_SLOTS - 1)));
    }
    let id = int(f, "id") as u32;
    let taken = list(conn, world)?.into_iter().find(|o| o.id != id && o.reputation == slot);
    match taken {
        Some(o) => Err(other(format!("place {slot} in the reputation list is {}'s ({})", o.name, o.id))),
        None => Ok(()),
    }
}

/// What the ✚ New faction wizard asks for.
#[derive(Clone, Debug)]
pub struct NewFaction {
    pub name: String,
    /// Its parent faction (0 = none).
    pub parent: u32,
    /// It gets a place in the reputation list.
    pub reputation: bool,
    /// A template whose reactions its own template copies (0: a plain one, neutral to all).
    pub like: u32,
}

/// A new faction (build 1.12.1's) with one template, as one change's items. Returns its id.
pub fn new_faction(conn: &mut Conn, h: &mut History, client: &Client, new: &NewFaction) -> Result<(u32, Vec<Item>), HistoryError> {
    let world = h.world().to_string();
    let (id, template_id) = next_ids(conn, &world, client)?;
    let mut after = Record::default();
    let mut f = sql::default_row(conn, &world, FACTIONS)?;
    set_int(&mut f, "id", i64::from(id));
    set_int(&mut f, "build", record::BUILD);
    set_text(&mut f, "name", new.name.trim());
    set_int(&mut f, "team", i64::from(new.parent));
    let slot = if new.reputation { free_slot(conn, &world)? } else { -1 };
    set_int(&mut f, "reputation_list_id", slot);
    after.rows_mut(FACTIONS).push(f);

    let like: Option<Row> = if new.like == 0 {
        None
    } else {
        let rows = record::load(conn, &world, &[(TEMPLATES, "id", Value::from(new.like))])?;
        let rows = rows.rows(TEMPLATES).to_vec();
        record::served(&rows).map(|at| rows[at].clone())
    };
    let mut t = match like {
        Some(row) => row,
        None => sql::default_row(conn, &world, TEMPLATES)?,
    };
    set_int(&mut t, "id", i64::from(template_id));
    set_int(&mut t, "build", record::BUILD);
    set_int(&mut t, "faction_id", i64::from(id));
    after.rows_mut(TEMPLATES).push(t);

    let mut before = Record::default();
    before.rows_mut(FACTIONS);
    let items = save_items(conn, h, client, &before, &after)?;
    Ok((id, items))
}

/// The first free place in the reputation list.
fn free_slot(conn: &mut Conn, world: &str) -> Result<i64, HistoryError> {
    let used: Vec<i64> = list(conn, world)?.into_iter().map(|f| f.reputation).collect();
    (0..REPUTATION_SLOTS).find(|s| !used.contains(s)).ok_or_else(|| other(format!("the reputation list is full ({REPUTATION_SLOTS} places)")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell_row(cells: &[(&str, Value)]) -> Row {
        cells.iter().map(|(c, v)| (c.to_string(), v.clone())).collect()
    }

    fn empty(schema: &crate::client::dbc_table::Schema) -> DbcTable {
        DbcTable { columns: schema.fields.iter().map(|(n, k)| (n.to_string(), *k)).collect(), rows: Vec::new(), strings: Vec::new() }
    }

    /// The client's rows are made from the rows the server uses, column by column.
    #[test]
    fn the_client_rows_follow_the_server_rows() {
        let mut rec = Record::default();
        let faction = |build: i64, name: &str| {
            cell_row(&[
                ("id", Value::UInt(72)),
                ("build", Value::UInt(build as u64)),
                ("reputation_list_id", Value::Int(19)),
                ("base_rep_race_mask1", Value::UInt(76)),
                ("base_rep_value1", Value::Int(3100)),
                ("team", Value::UInt(469)),
                ("name", Value::Bytes(name.into())),
                ("description", Value::Bytes(b"A city.".to_vec())),
            ])
        };
        rec.rows_mut(FACTIONS).extend([faction(4222, "Old"), faction(5302, "Stormwind"), faction(6000, "Later")]);
        rec.rows_mut(LOCALES).push(cell_row(&[("entry", Value::UInt(72)), ("name_loc2", Value::Bytes(b"Hurlevent".to_vec()))]));
        rec.rows_mut(TEMPLATES).push(cell_row(&[
            ("id", Value::UInt(11)),
            ("build", Value::UInt(4222)),
            ("faction_id", Value::UInt(72)),
            ("our_mask", Value::UInt(3)),
            ("hostile_mask", Value::UInt(12)),
            ("friend_faction1", Value::UInt(72)),
        ]));
        let (f, t) = client_rows(&rec, &empty(&FACTION), &empty(&FACTION_TEMPLATE));
        let f = f.unwrap();
        assert_eq!(text(&f, "Name0"), "Stormwind", "the row the server uses, not a later build's");
        assert_eq!(text(&f, "Name2"), "Hurlevent");
        assert_eq!((int(&f, "ReputationIndex"), int(&f, "RaceMask0"), int(&f, "Base0"), int(&f, "Team")), (19, 76, 3100, 469));
        assert_eq!(t.len(), 1);
        assert_eq!((id_of(&t[0]), int(&t[0], "Faction"), int(&t[0], "FactionGroup"), int(&t[0], "EnemyGroup"), int(&t[0], "Friend0")), (11, 72, 3, 12, 72));
    }
}
