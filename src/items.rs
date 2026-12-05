//! Item templates for the item editor ([`crate::item_editor`]): the list, one item with the rows
//! that belong to it, where it comes from (read only), saving the edits, and new items.
//!
//! An item's record is every `item_template` patch row of its entry and its translations
//! (`locales_item`). What opening it gives (`item_loot_template`, by its entry) and what
//! disenchanting gives (`disenchant_loot_template`, by `disenchant_id`) are lists of their own,
//! edited in the list editor ([`crate::lists`]).

use std::collections::HashMap;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::history::{q, History, HistoryError, Item, Row};
use crate::record::{self, Record};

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
    pub name_lc: String,
    pub quality: i64,
    pub class: i64,
    pub subclass: i64,
    /// `inventory_type`: where it's worn.
    pub slot: i64,
    pub display: u32,
    /// Its spells' cooldown groups (`spellcategory_1..5`, the nonzero ones): items in one share
    /// a cooldown.
    pub categories: Vec<u32>,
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
    /// Its readable pages' text (`page_text`, following `next_page`), read only.
    pub pages: Vec<String>,
    /// The server's patch (`WowPatch`): which `item_template` row it uses.
    pub patch: u32,
}

impl ItemRecord {
    /// The index of the `item_template` row the server uses.
    pub fn effective(&self) -> Option<usize> {
        crate::quests::effective_index(self.record.rows(TEMPLATE), self.patch)
    }
}

/// Every item's effective row, by entry.
pub fn list(conn: &mut Conn, world: &str, patch: u32) -> Result<Vec<ItemSummary>, HistoryError> {
    let rows: Vec<(u32, Option<String>, i64, i64, i64, i64, i64, (i64, i64, i64, i64, i64))> = conn
        .exec::<mysql::Row, _, _>(
        format!(
            "SELECT `entry`, `name`, `quality`, `class`, `subclass`, `display_id`, \
             `inventory_type`, `spellcategory_1`, `spellcategory_2`, `spellcategory_3`, \
             `spellcategory_4`, `spellcategory_5` FROM {}.{} \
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
            )
        })
        .collect();
    let mut out: Vec<ItemSummary> = Vec::new();
    for (entry, name, quality, class, subclass, display, slot, cats) in rows {
        let (a, b, c, d, e) = cats;
        let categories = [a, b, c, d, e].into_iter().filter(|&c| c > 0).map(|c| c as u32).collect();
        let name = name.unwrap_or_default();
        let s = ItemSummary {
            entry,
            name_lc: name.to_lowercase(),
            name,
            quality,
            class,
            subclass,
            slot,
            display: display.max(0) as u32,
            categories,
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
    if !crate::edits::has_column(conn, world, "item_display_info", "icon")? {
        return Ok(Vec::new());
    }
    let rows: Vec<(u32, Option<String>)> = conn.query(format!(
        "SELECT `ID`, `icon` FROM {}.`item_display_info` ORDER BY `ID`",
        q(world)
    ))?;
    Ok(rows.into_iter().map(|(i, n)| (i, n.unwrap_or_default())).collect())
}

/// One item with its rows, where it comes from, and its pages.
pub fn load(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<ItemRecord, HistoryError> {
    let specs: Vec<(&str, &str, Value)> =
        ITEM_PARTS.iter().map(|(t, c)| (*t, *c, Value::from(entry))).collect();
    let rec = record::load(conn, world, &specs)?;
    if rec.rows(TEMPLATE).is_empty() {
        return Err(HistoryError::Other(format!("there is no item {entry}")));
    }
    let sources = sources(conn, world, patch, entry)?;
    // The pages of its effective row.
    let first = crate::quests::effective_index(rec.rows(TEMPLATE), patch)
        .map_or(0, |i| record::int(&rec.rows(TEMPLATE)[i], "page_text"));
    let pages = pages(conn, world, first.max(0) as u32)?;
    Ok(ItemRecord {
        entry,
        record: rec,
        sources,
        pages,
        patch,
    })
}

/// A readable text's pages, from `first` along `next_page` (20 at most; a loop stops).
fn pages(conn: &mut Conn, world: &str, first: u32) -> Result<Vec<String>, HistoryError> {
    let mut out = Vec::new();
    if first == 0 || !crate::edits::has_column(conn, world, "page_text", "next_page")? {
        return Ok(out);
    }
    let mut seen = Vec::new();
    let mut at = first;
    while at != 0 && !seen.contains(&at) && out.len() < 20 {
        seen.push(at);
        let row: Option<(Option<String>, u32)> = conn.exec_first(
            format!("SELECT `text`, `next_page` FROM {}.`page_text` WHERE `entry` = ?", q(world)),
            (at,),
        )?;
        let Some((text, next)) = row else { break };
        out.push(text.unwrap_or_default());
        at = next;
    }
    Ok(out)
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
    let has = |conn: &mut Conn, t: &str, c: &str| crate::edits::has_column(conn, world, t, c);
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

/// The next free item entry (sandbox and real world DB).
pub fn next_entry(conn: &mut Conn, world: &str, real: &str) -> Result<u32, HistoryError> {
    crate::creatures::next_id(conn, world, real, TEMPLATE, "entry")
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
    real: &str,
    patch: u32,
    before: &ItemRecord,
    after: &Record,
    lists: &[crate::lists::AttachedSave],
) -> Result<Vec<Item>, HistoryError> {
    let mut after = after.clone();
    let mut items =
        crate::lists::save_attached(h, conn, world, real, patch, TEMPLATE, &mut after, lists)?;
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
/// defaults, then the wizard's values). Refused when the id is taken in the sandbox or the
/// real world DB.
pub fn new_item(
    conn: &mut Conn,
    world: &str,
    real: &str,
    ni: &NewItem,
) -> Result<Vec<Item>, HistoryError> {
    for db in [world, real] {
        let n: Option<u64> = conn.exec_first(
            format!("SELECT COUNT(*) FROM {}.{} WHERE `entry` = ?", q(db), q(TEMPLATE)),
            (ni.entry,),
        )?;
        if n.unwrap_or(0) > 0 {
            return Err(HistoryError::Other(format!("item {} already exists in {db}", ni.entry)));
        }
    }
    if ni.entry == 0 || ni.name.trim().is_empty() {
        return Err(HistoryError::Other("an item needs an id and a name".into()));
    }
    if ni.display <= 0 {
        return Err(HistoryError::Other("an item needs a display (its icon and model)".into()));
    }
    let mut row: Row = crate::edits::default_row(conn, world, TEMPLATE)?;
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
    Ok(vec![Item::Row {
        table: TEMPLATE.into(),
        before: None,
        after: Some(row),
    }])
}

#[cfg(test)]
mod db_tests {
    use super::*;
    use mysql::OptsBuilder;

    fn conn() -> Option<Conn> {
        let spec = std::env::var("FORGE_TEST_DB").ok()?;
        let (login, addr) = spec.split_once('@')?;
        let (user, pass) = login.split_once(':')?;
        let (host, port) = addr.split_once(':')?;
        Conn::new(
            OptsBuilder::new()
                .ip_or_hostname(Some(host))
                .tcp_port(port.parse().ok()?)
                .user(Some(user))
                .pass(Some(pass)),
        )
        .ok()
    }

    /// Linen Cloth (2589) drops from many creatures and is a quest's needed item; the sandbox's
    /// copy says so. Read only; skipped when there's no `forge_world` with it.
    #[test]
    fn an_item_knows_where_it_comes_from() {
        let Some(mut c) = conn() else { return };
        let Ok(i) = load(&mut c, "forge_world", 10, 2589) else { return };
        assert_eq!(record::text(&i.record.rows(TEMPLATE)[0], "name"), "Linen Cloth");
        assert!(i.sources.creatures.len() >= 50, "{}", i.sources.creatures.len());
        assert!(i.sources.more.contains(&"creatures"));
        assert!(i.sources.quests.iter().any(|q| q.2 == "needed"), "{:?}", i.sources.quests);
    }

    /// Edit an item, then add a new one; each saves as one entry.
    #[test]
    fn an_item_saves_and_a_new_one_adds() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_itw_{n}");
        let real = format!("forge_test_itr_{n}");
        let meta = format!("forge_test_itm_{n}");
        let root = crate::store::tests::temp_dir("item");
        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        for db in [&world, &real] {
            c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            let w = q(db);
            for sql in [
                format!(
                    "CREATE TABLE {w}.`item_template` (`entry` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `class` TINYINT \
                     UNSIGNED NOT NULL DEFAULT 0, `subclass` TINYINT UNSIGNED NOT NULL DEFAULT 0, \
                     `name` VARCHAR(255) NOT NULL DEFAULT '', `display_id` MEDIUMINT UNSIGNED NOT \
                     NULL DEFAULT 0, `quality` TINYINT UNSIGNED NOT NULL DEFAULT 0, \
                     `inventory_type` TINYINT UNSIGNED NOT NULL DEFAULT 0, `item_level` TINYINT \
                     UNSIGNED NOT NULL DEFAULT 0, `required_level` TINYINT UNSIGNED NOT NULL \
                     DEFAULT 0, `delay` SMALLINT UNSIGNED NOT NULL DEFAULT 1000, `sheath` TINYINT \
                     UNSIGNED NOT NULL DEFAULT 0, `page_text` MEDIUMINT UNSIGNED NOT NULL DEFAULT \
                     0, `spellcategory_1` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                     `spellcategory_2` SMALLINT UNSIGNED NOT NULL DEFAULT 0, `spellcategory_3` \
                     SMALLINT UNSIGNED NOT NULL DEFAULT 0, `spellcategory_4` SMALLINT UNSIGNED NOT \
                     NULL DEFAULT 0, `spellcategory_5` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`page_text` (`entry` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `text` LONGTEXT NOT NULL, `next_page` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`)) ENGINE=MyISAM"
                ),
            ] {
                c.query_drop(sql).unwrap();
            }
        }
        let w = q(&world);
        for sql in [
            // A letter with two pages, and a dagger to model a new one on.
            format!(
                "INSERT INTO {w}.`item_template` (`entry`, `class`, `name`, `display_id`, \
                 `page_text`) VALUES (500, 12, 'Letter', 7, 30)"
            ),
            format!(
                "INSERT INTO {w}.`item_template` (`entry`, `class`, `subclass`, `name`, \
                 `display_id`, `delay`, `sheath`) VALUES (501, 2, 15, 'Dagger', 8, 1800, 3)"
            ),
            format!("INSERT INTO {w}.`page_text` VALUES (30, 'Dear friend,', 31), (31, 'Bye.', 0)"),
        ] {
            c.query_drop(sql).unwrap();
        }
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();

        let before = load(&mut c, &world, 10, 500).unwrap();
        assert_eq!(before.pages, vec!["Dear friend,".to_string(), "Bye.".to_string()]);
        assert!(before.sources.is_empty());
        assert_eq!(list(&mut c, &world, 10).unwrap().len(), 2);
        let mut after = before.record.clone();
        record::set_text(&mut after.rows_mut(TEMPLATE)[0], "name", "Old Letter");
        let items = save_items(&mut h, &mut c, &before, &after).unwrap();
        assert_eq!(items.len(), 1, "{items:?}");
        h.record(&mut c, "Edit item Letter (500)", None, &items).unwrap();
        let saved = load(&mut c, &world, 10, 500).unwrap();
        assert_eq!(record::text(&saved.record.rows(TEMPLATE)[0], "name"), "Old Letter");

        // A new dagger modelled on 501: its speed and sheath come along.
        let entry = next_entry(&mut c, &world, &real).unwrap();
        assert_eq!(entry, 502);
        let dagger = load(&mut c, &world, 10, 501).unwrap();
        let like = LIKE_COLUMNS
            .iter()
            .filter_map(|col| {
                record::get(&dagger.record.rows(TEMPLATE)[0], col).map(|v| (col.to_string(), v.clone()))
            })
            .collect();
        let ni = NewItem {
            entry,
            name: "Sharp Dagger".into(),
            class: 2,
            subclass: 15,
            slot: 13,
            quality: 2,
            item_level: 10,
            required_level: 5,
            display: 8,
            like,
        };
        let items = new_item(&mut c, &world, &real, &ni).unwrap();
        h.record(&mut c, "Add item Sharp Dagger (502)", None, &items).unwrap();
        let made = load(&mut c, &world, 10, 502).unwrap();
        let row = &made.record.rows(TEMPLATE)[0];
        assert_eq!(record::int(row, "inventory_type"), 13);
        assert_eq!(record::int(row, "delay"), 1800);
        assert_eq!(record::int(row, "sheath"), 3);
        assert!(new_item(&mut c, &world, &real, &ni).is_err());

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    #[test]
    fn its_contents_save_in_place_and_disenchant_copies_get_their_own_id() {
        use crate::lists::{self, AttachedSave, BY_ENTRY};
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_icw_{n}");
        let real = format!("forge_test_icr_{n}");
        let meta = format!("forge_test_icm_{n}");
        let root = crate::store::tests::temp_dir("item_contents");
        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        for db in [&world, &real] {
            c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            for t in [
                "item_template",
                "locales_item",
                "item_loot_template",
                "disenchant_loot_template",
                "reference_loot_template",
            ] {
                c.query_drop(format!("CREATE TABLE {}.`{t}` LIKE `mangos`.`{t}`", q(db))).unwrap();
            }
        }
        c.query_drop("SET SESSION sql_mode = ''").unwrap();
        let w = q(&world);
        for sql in [
            format!(
                "INSERT INTO {w}.`item_template` (`entry`, `patch`, `name`, `display_id`, `flags`, \
                 `disenchant_id`) VALUES (600, 0, 'Box', 1, 4, 0), (601, 0, 'Ring', 1, 0, 5), \
                 (602, 0, 'Other Ring', 1, 0, 5)"
            ),
            format!(
                "INSERT INTO {w}.`item_loot_template` (`entry`, `item`, `ChanceOrQuestChance`, \
                 `mincountOrRef`, `maxcount`) VALUES (600, 1, 50, 1, 1), (600, 2, 50, 1, 1)"
            ),
            format!(
                "INSERT INTO {w}.`disenchant_loot_template` (`entry`, `item`, \
                 `ChanceOrQuestChance`, `mincountOrRef`, `maxcount`) VALUES (5, 10, 100, 1, 2)"
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();
        let count = |c: &mut Conn, t: &str, e: u32| -> u64 {
            c.query_first(format!("SELECT COUNT(*) FROM {w}.`{t}` WHERE `entry` = {e}")).unwrap().unwrap()
        };

        // Its contents: one row taken out, saved in place; the item keeps its entry.
        let save_contents = |c: &mut Conn, h: &mut History, keep: usize| {
            let before = load(c, &world, 10, 600).unwrap();
            let list = lists::load(c, &world, &real, 10, &lists::ITEM_LOOT, 600).unwrap();
            let mut after = list.record.clone();
            after.rows_mut(lists::ITEM_LOOT.table).truncate(keep);
            let save = AttachedSave {
                before: list,
                after,
                own: false,
                row: 0,
                column: BY_ENTRY,
                owner: crate::list_editor::Owner::Item,
                entry: 600,
                parent: None,
            };
            let items =
                save_all(h, c, &world, &real, 10, &before, &before.record, &[save]).unwrap();
            h.record(c, "Edit item Box (600)", None, &items).unwrap();
        };
        save_contents(&mut c, &mut h, 1);
        assert_eq!(count(&mut c, "item_loot_template", 600), 1);
        // Emptied: its rows go, and it's still item 600.
        save_contents(&mut c, &mut h, 0);
        assert_eq!(count(&mut c, "item_loot_template", 600), 0);
        assert_eq!(count(&mut c, "item_template", 600), 1);

        // "Just for Ring": a copy under the next disenchant id (not the ring's entry).
        let ring = load(&mut c, &world, 10, 601).unwrap();
        let shared = lists::load(&mut c, &world, &real, 10, &lists::DISENCHANT, 5).unwrap();
        assert_eq!(shared.users.len(), 2);
        let save = AttachedSave {
            after: shared.record.clone(),
            before: shared,
            own: true,
            row: 0,
            column: "disenchant_id",
            owner: crate::list_editor::Owner::Item,
            entry: 601,
            parent: None,
        };
        let items = save_all(&mut h, &mut c, &world, &real, 10, &ring, &ring.record, &[save]).unwrap();
        h.record(&mut c, "Edit item Ring (601)", None, &items).unwrap();
        let id = |c: &mut Conn, e: u32| -> i64 {
            c.query_first(format!("SELECT `disenchant_id` FROM {w}.`item_template` WHERE `entry` = {e}"))
                .unwrap()
                .unwrap()
        };
        assert_eq!(id(&mut c, 601), 6);
        assert_eq!(id(&mut c, 602), 5);
        assert_eq!(count(&mut c, "disenchant_loot_template", 6), 1);

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }
}
