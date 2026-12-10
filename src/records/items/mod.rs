//! Item templates for the item editor (the page's `ui/src/editors/item/`, answered by
//! `web/item.rs`): the list, one item with the rows that belong to it, where it comes from
//! (read only), saving the edits, and new items.
//!
//! An item's record is every `item_template` patch row of its entry and its translations
//! (`locales_item`). What opening it gives (`item_loot_template`, by its entry) and what
//! disenchanting gives (`disenchant_loot_template`, by `disenchant_id`) are lists of their own
//! ([`crate::records::lists`]), edited in place and saved in the item's change ([`save_all`]).

pub mod delete;
pub mod types;
pub mod weapon_damage;
pub mod weapon_damage_data;

use std::collections::HashMap;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, History, HistoryError, Item, Row};
use crate::records::record::{self, Record};

pub const TEMPLATE: &str = "item_template";
pub const LOCALES: &str = "locales_item";

/// The tables an item's record reads by its entry, and the column holding it.
pub const ITEM_PARTS: &[(&str, &str)] = &[(TEMPLATE, "entry"), (LOCALES, "entry")];

/// How many of each kind of source are read (one more says "and more").
const SOURCES_SHOWN: usize = 100;

/// An item as the list shows it (its effective row).
#[derive(Clone, Debug)]
pub struct ItemSummary {
    pub entry: u32,
    pub name: String,
    pub quality: i64,
    pub class: i64,
    pub subclass: i64,
    /// `inventory_type`: where it's worn.
    pub slot: i64,
    pub display: u32,
    /// Its spells' cooldown groups (`spellcategory_1..5`, the nonzero ones): items in one share
    /// a cooldown.
    pub categories: Vec<u32>,
    /// The item set it is a piece of (`set_id`, 0 = none).
    pub set: u32,
}

/// Where an item comes from and what wants it, read when it's opened (read only).
#[derive(Clone, Debug, Default)]
pub struct Sources {
    /// Creatures whose loot has it: (entry, name, "drop" / "pickpocket" / "skinning").
    pub creatures: Vec<(u32, String, &'static str)>,
    /// Gameobjects (chests, herbs, veins, pools) whose loot has it.
    pub objects: Vec<(u32, String)>,
    /// Items that open into it.
    pub containers: Vec<(u32, String)>,
    /// Shared drop lists with it (each rolled by loot tables).
    pub shared_lists: Vec<u32>,
    /// Creatures selling it (their own list or a shared one).
    pub vendors: Vec<(u32, String)>,
    /// Quests and how: "reward", "choice of reward", "needed", "given at the start".
    pub quests: Vec<(u32, String, &'static str)>,
    /// Kinds that had more than [`SOURCES_SHOWN`].
    pub more: Vec<&'static str>,
}

#[cfg(test)]
impl Sources {
    pub fn is_empty(&self) -> bool {
        self.creatures.is_empty()
            && self.objects.is_empty()
            && self.containers.is_empty()
            && self.shared_lists.is_empty()
            && self.vendors.is_empty()
            && self.quests.is_empty()
    }
}

/// One item, loaded.
#[derive(Clone, Debug)]
pub struct ItemRecord {
    pub entry: u32,
    pub record: Record,
    pub sources: Sources,
    /// Quests with it as an objective: (quest, title, "Kill" …), for the header.
    pub objective_of: Vec<(u32, String, &'static str)>,
    /// The server's patch (`WowPatch`): which `item_template` row it uses.
    pub patch: u32,
}

impl ItemRecord {
    /// The index of the `item_template` row the server uses.
    pub fn effective(&self) -> Option<usize> {
        crate::records::quests::effective_index(self.record.rows(TEMPLATE), self.patch)
    }
}

/// An `item_template` row as [`list`] reads it: entry, name, quality, class, subclass,
/// display, inventory type, and its five spell categories.
type SummaryRow = (u32, Option<String>, i64, i64, i64, i64, i64, (i64, i64, i64, i64, i64), i64);

/// Every item's effective row, by entry.
pub fn list(conn: &mut Conn, world: &str, patch: u32) -> Result<Vec<ItemSummary>, HistoryError> {
    let rows: Vec<SummaryRow> = conn
        .exec::<mysql::Row, _, _>(
        format!(
            "SELECT `entry`, `name`, `quality`, `class`, `subclass`, `display_id`, \
             `inventory_type`, `spellcategory_1`, `spellcategory_2`, `spellcategory_3`, \
             `spellcategory_4`, `spellcategory_5`, `set_id` FROM {}.{} \
             WHERE `patch` <= ? ORDER BY `entry`, `patch`",
            q(world),
            q(TEMPLATE)
        ),
        (patch,),
    )?
        .into_iter()
        .map(|r| {
            let g = |i: usize| r.get::<Option<i64>, _>(i).flatten().unwrap_or(0);
            (
                r.get::<u32, _>(0).unwrap_or(0),
                r.get::<Option<String>, _>(1).flatten(),
                g(2),
                g(3),
                g(4),
                g(5),
                g(6),
                (g(7), g(8), g(9), g(10), g(11)),
                g(12),
            )
        })
        .collect();
    let mut out: Vec<ItemSummary> = Vec::new();
    for (entry, name, quality, class, subclass, display, slot, cats, set) in rows {
        let (a, b, c, d, e) = cats;
        let categories = [a, b, c, d, e].into_iter().filter(|&c| c > 0).map(|c| c as u32).collect();
        let name = name.unwrap_or_default();
        let s = ItemSummary {
            entry,
            name,
            quality,
            class,
            subclass,
            slot,
            display: display.max(0) as u32,
            categories,
            set: set.max(0) as u32,
        };
        // Rows come by entry then patch: a later one replaces the earlier.
        match out.last_mut() {
            Some(last) if last.entry == entry => *last = s,
            _ => out.push(s),
        }
    }
    Ok(out)
}

/// `item_display_info`: display id → its icon's name ("INV_Sword_04"); empty when the table
/// isn't there.
pub fn display_icons(conn: &mut Conn, world: &str) -> Result<Vec<(u32, String)>, HistoryError> {
    if !crate::records::sql::has_column(conn, world, "item_display_info", "icon")? {
        return Ok(Vec::new());
    }
    let rows: Vec<(u32, Option<String>)> = conn.query(format!(
        "SELECT `ID`, `icon` FROM {}.`item_display_info` ORDER BY `ID`",
        q(world)
    ))?;
    Ok(rows.into_iter().map(|(i, n)| (i, n.unwrap_or_default())).collect())
}

/// One item with its rows and where it comes from.
pub fn load(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<ItemRecord, HistoryError> {
    let specs: Vec<(&str, &str, Value)> =
        ITEM_PARTS.iter().map(|(t, c)| (*t, *c, Value::from(entry))).collect();
    let rec = record::load(conn, world, &specs)?;
    if rec.rows(TEMPLATE).is_empty() {
        return Err(HistoryError::Other(format!("there is no item {entry}")));
    }
    let sources = sources(conn, world, patch, entry)?;
    let objective_of = crate::records::quests::objective_of(conn, world, patch, crate::records::quests::ObjectiveOf::Item(entry))?;
    Ok(ItemRecord {
        objective_of,
        entry,
        record: rec,
        sources,
        patch,
    })
}

/// The effective names of `entries` in `table` (`name_column` of the newest row ≤ patch).
fn names_of(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    table: &str,
    name_column: &str,
    entries: &[u32],
) -> Result<HashMap<u32, String>, HistoryError> {
    let mut out = HashMap::new();
    if entries.is_empty() {
        return Ok(out);
    }
    let list = vec!["?"; entries.len()].join(", ");
    let mut params: Vec<Value> = entries.iter().map(|e| Value::from(*e)).collect();
    params.push(Value::from(patch));
    let rows: Vec<(u32, Option<String>)> = conn.exec(
        format!(
            "SELECT `entry`, {} FROM {}.{} WHERE `entry` IN ({list}) AND `patch` <= ? \
             ORDER BY `entry`, `patch`",
            q(name_column),
            q(world),
            q(table)
        ),
        params,
    )?;
    for (e, n) in rows {
        out.insert(e, n.unwrap_or_default());
    }
    Ok(out)
}

/// Where `entry` comes from: loot (creatures, objects, items, shared drop lists), vendors and
/// quests. Tables that aren't there are skipped.
fn sources(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<Sources, HistoryError> {
    let mut s = Sources::default();
    let w = q(world);
    let has = |conn: &mut Conn, t: &str, c: &str| crate::records::sql::has_column(conn, world, t, c);
    let limit = SOURCES_SHOWN + 1;
    let capped = |s: &mut Sources, mut v: Vec<u32>, what: &'static str| -> Vec<u32> {
        if v.len() > SOURCES_SHOWN {
            v.truncate(SOURCES_SHOWN);
            if !s.more.contains(&what) {
                s.more.push(what);
            }
        }
        v
    };
    // Creatures: kill, pickpocket and skinning loot by the template's column.
    if has(conn, "creature_template", "skinning_loot_id")? {
        for (table, column, how) in [
            ("creature_loot_template", "loot_id", "drop"),
            ("pickpocketing_loot_template", "pickpocket_loot_id", "pickpocket"),
            ("skinning_loot_template", "skinning_loot_id", "skinning"),
        ] {
            if !has(conn, table, "item")? {
                continue;
            }
            let found: Vec<u32> = conn.exec(
                format!(
                    "SELECT DISTINCT t.`entry` FROM {w}.`creature_template` t JOIN {w}.{} l \
                     ON l.`entry` = t.{} WHERE l.`item` = ? AND l.`mincountOrRef` >= 0 \
                     AND t.`patch` <= ? ORDER BY t.`entry` LIMIT {limit}",
                    q(table),
                    q(column)
                ),
                (entry, patch),
            )?;
            let found = capped(&mut s, found, "creatures");
            let names = names_of(conn, world, patch, "creature_template", "name", &found)?;
            s.creatures.extend(
                found.into_iter().map(|e| (e, names.get(&e).cloned().unwrap_or_default(), how)),
            );
        }
    }
    // Objects: chests, fishing bobbers and pools (data1).
    if has(conn, "gameobject_loot_template", "item")? && has(conn, "gameobject_template", "data1")? {
        let found: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT t.`entry` FROM {w}.`gameobject_template` t JOIN \
                 {w}.`gameobject_loot_template` l ON l.`entry` = t.`data1` WHERE l.`item` = ? \
                 AND l.`mincountOrRef` >= 0 AND t.`type` IN (3, 17, 25) AND t.`patch` <= ? \
                 ORDER BY t.`entry` LIMIT {limit}"
            ),
            (entry, patch),
        )?;
        let found = capped(&mut s, found, "objects");
        let names = names_of(conn, world, patch, "gameobject_template", "name", &found)?;
        s.objects = found.into_iter().map(|e| (e, names.get(&e).cloned().unwrap_or_default())).collect();
    }
    // Items opening into it.
    if has(conn, "item_loot_template", "item")? {
        let found: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `entry` FROM {w}.`item_loot_template` WHERE `item` = ? \
                 AND `mincountOrRef` >= 0 ORDER BY `entry` LIMIT {limit}"
            ),
            (entry,),
        )?;
        let found = capped(&mut s, found, "items");
        let names = names_of(conn, world, patch, TEMPLATE, "name", &found)?;
        s.containers = found.into_iter().map(|e| (e, names.get(&e).cloned().unwrap_or_default())).collect();
    }
    if has(conn, "reference_loot_template", "item")? {
        let found: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `entry` FROM {w}.`reference_loot_template` WHERE `item` = ? \
                 AND `mincountOrRef` >= 0 ORDER BY `entry` LIMIT {limit}"
            ),
            (entry,),
        )?;
        s.shared_lists = capped(&mut s, found, "shared drop lists");
    }
    // Vendors: their own list, or a shared one they name.
    let mut sellers: Vec<u32> = Vec::new();
    if has(conn, "npc_vendor", "item")? {
        sellers = conn.exec(
            format!("SELECT DISTINCT `entry` FROM {w}.`npc_vendor` WHERE `item` = ? LIMIT {limit}"),
            (entry,),
        )?;
    }
    if has(conn, "npc_vendor_template", "item")? && has(conn, "creature_template", "vendor_id")? {
        let more: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT t.`entry` FROM {w}.`creature_template` t JOIN \
                 {w}.`npc_vendor_template` v ON v.`entry` = t.`vendor_id` WHERE v.`item` = ? \
                 AND t.`patch` <= ? LIMIT {limit}"
            ),
            (entry, patch),
        )?;
        for e in more {
            if !sellers.contains(&e) {
                sellers.push(e);
            }
        }
    }
    sellers.sort_unstable();
    let sellers = capped(&mut s, sellers, "vendors");
    let names = names_of(conn, world, patch, "creature_template", "name", &sellers)?;
    s.vendors = sellers.into_iter().map(|e| (e, names.get(&e).cloned().unwrap_or_default())).collect();
    // Quests.
    if has(conn, "quest_template", "RewChoiceItemId6")? {
        let col = |p: &str, n: usize| (1..=n).map(|i| format!("`{p}{i}`")).collect::<Vec<_>>().join(", ");
        for (cols, how) in [
            (col("RewItemId", 4), "reward"),
            (col("RewChoiceItemId", 6), "choice of reward"),
            (col("ReqItemId", 4), "needed"),
            ("`SrcItemId`".to_string(), "given at the start"),
        ] {
            let found: Vec<u32> = conn.exec(
                format!(
                    "SELECT DISTINCT `entry` FROM {w}.`quest_template` WHERE ? IN ({cols}) \
                     ORDER BY `entry` LIMIT {limit}"
                ),
                (entry,),
            )?;
            let found = capped(&mut s, found, "quests");
            let names = names_of(conn, world, patch, "quest_template", "Title", &found)?;
            s.quests.extend(
                found.into_iter().map(|e| (e, names.get(&e).cloned().unwrap_or_default(), how)),
            );
        }
    }
    Ok(s)
}

/// The next free item entry.
pub fn next_entry(conn: &mut Conn, world: &str) -> Result<u32, HistoryError> {
    crate::records::sql::next_id(conn, world, TEMPLATE, "entry")
}

/// The items that save `after` over `before` (empty when nothing changed).
pub fn save_items(
    h: &mut History,
    conn: &mut Conn,
    before: &ItemRecord,
    after: &Record,
) -> Result<Vec<Item>, HistoryError> {
    record::diff_record(h, conn, &before.record, after)
}

/// The items that save an item and its lists edited in place (its contents, its disenchant
/// table): the lists first, pointing its row at what they became, then its own rows.
#[allow(clippy::too_many_arguments)]
pub fn save_all(
    h: &mut History,
    conn: &mut Conn,
    world: &str,
    patch: u32,
    before: &ItemRecord,
    after: &Record,
    lists: &[crate::records::lists::AttachedSave],
) -> Result<Vec<Item>, HistoryError> {
    let mut after = after.clone();
    let mut items =
        crate::records::lists::save_attached(h, conn, world, patch, TEMPLATE, &mut after, lists)?;
    items.extend(save_items(h, conn, before, &after)?);
    Ok(items)
}

/// A new item, as the New item wizard describes it.
#[derive(Clone, Debug, Default)]
pub struct NewItem {
    pub entry: u32,
    pub name: String,
    pub class: i64,
    pub subclass: i64,
    pub slot: i64,
    pub quality: i64,
    pub item_level: i64,
    pub required_level: i64,
    pub display: i64,
    /// Values copied from the item it started from (column, value): weapon speed, sheath,
    /// material… (empty: the table's defaults).
    pub like: Vec<(String, Value)>,
}

/// Columns a new item takes from the item it's modelled on (its look and how it's held, not
/// its stats).
pub const LIKE_COLUMNS: &[&str] = &["sheath", "material", "delay", "ammo_type", "range_mod", "bag_family"];

/// The history items that add `ni` to `world`: one `item_template` row (patch 0, the table's
/// defaults, then the wizard's values). Refused when the id is taken in `world` or the
/// real world DB.
pub fn new_item(
    conn: &mut Conn,
    world: &str,
    ni: &NewItem,
) -> Result<Vec<Item>, HistoryError> {
    if crate::records::sql::has_row(conn, world, TEMPLATE, "entry", ni.entry)? {
        return Err(HistoryError::Other(format!("item {} already exists", ni.entry)));
    }
    if ni.entry == 0 || ni.name.trim().is_empty() {
        return Err(HistoryError::Other("an item needs an id and a name".into()));
    }
    if ni.display <= 0 {
        return Err(HistoryError::Other("an item needs a display (its icon and model)".into()));
    }
    let mut row: Row = crate::records::sql::default_row(conn, world, TEMPLATE)?;
    for (c, v) in &ni.like {
        if LIKE_COLUMNS.contains(&c.as_str()) {
            if let Some(x) = record::get_mut(&mut row, c) {
                *x = v.clone();
            }
        }
    }
    record::set_int(&mut row, "entry", ni.entry as i64);
    record::set_int(&mut row, "patch", 0);
    record::set_int(&mut row, "class", ni.class);
    record::set_int(&mut row, "subclass", ni.subclass);
    record::set_int(&mut row, "inventory_type", ni.slot);
    record::set_int(&mut row, "quality", ni.quality);
    record::set_int(&mut row, "item_level", ni.item_level);
    record::set_int(&mut row, "required_level", ni.required_level);
    record::set_int(&mut row, "display_id", ni.display);
    record::set_text(&mut row, "name", ni.name.trim());
    Ok(vec![Item {
        table: TEMPLATE.into(),
        before: None,
        after: Some(row),
    }])
}

#[cfg(test)]
mod db_tests;
