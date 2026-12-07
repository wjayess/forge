//! Gameobject templates for the gameobject editor (the page's
//! `ui/src/editors/gameobject/`, answered by `web/gameobject.rs`): the list, one template
//! with the rows that belong to it, saving the edits, and new gameobjects.
//!
//! A gameobject's record is every `gameobject_template` patch row of its entry and its
//! translations (`locales_gameobject`). Its loot table and gossip menu are lists of their own,
//! ([`crate::records::lists`]), edited in place: the object only holds their ids (in `data1`,
//! `data3` or `data19`, by type). The quests it starts and ends are read alongside, read only.

pub mod delete;
pub mod types;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, History, HistoryError, Item, Row};
use crate::records::record::{self, Record};

pub const TEMPLATE: &str = "gameobject_template";
pub const LOCALES: &str = "locales_gameobject";

/// The tables a gameobject's record reads by its entry, and the column holding it.
pub const GO_PARTS: &[(&str, &str)] = &[(TEMPLATE, "entry"), (LOCALES, "entry")];

/// A gameobject as the list shows it (its effective row).
#[derive(Clone, Debug)]
pub struct GoSummary {
    pub entry: u32,
    pub name: String,
    pub kind: i64,
    pub display: u32,
}

/// One gameobject, loaded.
#[derive(Clone, Debug)]
pub struct GoRecord {
    pub entry: u32,
    pub record: Record,
    /// Quests it starts and ends (ids).
    pub starts: Vec<u32>,
    pub ends: Vec<u32>,
    /// `gameobject_scripts` id → its steps (read only), for the event ids its data names.
    pub scripts: std::collections::HashMap<u32, Vec<String>>,
    /// The server's patch (`WowPatch`): which `gameobject_template` row it uses.
    pub patch: u32,
    /// What makes it usable when it's "Quest only" (flags 0x4).
    pub quest_use: QuestUse,
    /// Quests with it as an objective: (quest, title, "Kill" …), for the header.
    pub objective_of: Vec<(u32, String, &'static str)>,
}

/// What the server looks at to make a "Quest only" object (flags 0x4, `GO_FLAG_INTERACT_COND`)
/// usable for one player (`GameObject::ActivateToQuest`), beside the quests it starts and ends
/// and a chest's "Needs quest".
#[derive(Clone, Debug, Default)]
pub struct QuestUse {
    /// Loot table id (every loot id its rows name) → its quest-only items (a negative chance),
    /// shared drop lists followed one level: (item, name).
    pub loot: std::collections::HashMap<u32, Vec<(u32, String)>>,
    /// Quests with it as a "use object" objective (`ReqCreatureOrGOId1..4` = −entry).
    pub objective_of: Vec<u32>,
}

impl GoRecord {
    /// The index of the `gameobject_template` row the server uses.
    pub fn effective(&self) -> Option<usize> {
        crate::records::quests::effective_index(self.record.rows(TEMPLATE), self.patch)
    }
}

/// Every gameobject whose type has a field of `kind` holding `id` (a lock, a page of text), as
/// (entry, name), any patch row.
pub fn naming(conn: &mut Conn, world: &str, kind: types::K, id: u32) -> Result<Vec<(u32, String)>, HistoryError> {
    let wheres: Vec<String> = (0..=40i64)
        .flat_map(|t| types::fields(t).iter().filter(|f| f.kind == kind).map(move |f| format!("(`type` = {t} AND `data{}` = {id})", f.data)))
        .collect();
    if wheres.is_empty() {
        return Ok(Vec::new());
    }
    Ok(conn.query(format!("SELECT DISTINCT `entry`, `name` FROM {}.{} WHERE {} ORDER BY `entry`", q(world), q(TEMPLATE), wheres.join(" OR ")))?)
}

/// Every gameobject's effective row, by entry.
pub fn list(conn: &mut Conn, world: &str, patch: u32) -> Result<Vec<GoSummary>, HistoryError> {
    let rows: Vec<(u32, u32, Option<String>, i64, i64)> = conn.exec(
        format!(
            "SELECT `entry`, `patch`, `name`, `type`, `displayId` FROM {}.{} WHERE `patch` <= ? \
             ORDER BY `entry`, `patch`",
            q(world),
            q(TEMPLATE)
        ),
        (patch,),
    )?;
    let mut out: Vec<GoSummary> = Vec::new();
    for (entry, _, name, kind, display) in rows {
        let name = name.unwrap_or_default();
        let s = GoSummary {
            entry,
            name,
            kind,
            display: display.max(0) as u32,
        };
        // Rows come by entry then patch: a later one replaces the earlier.
        match out.last_mut() {
            Some(last) if last.entry == entry => *last = s,
            _ => out.push(s),
        }
    }
    Ok(out)
}

/// One gameobject with its rows, its quests and its scripts' steps.
pub fn load(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<GoRecord, HistoryError> {
    let specs: Vec<(&str, &str, Value)> =
        GO_PARTS.iter().map(|(t, c)| (*t, *c, Value::from(entry))).collect();
    let rec = record::load(conn, world, &specs)?;
    if rec.rows(TEMPLATE).is_empty() {
        return Err(HistoryError::Other(format!("there is no gameobject {entry}")));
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
    let starts = quests(conn, "gameobject_questrelation")?;
    let ends = quests(conn, "gameobject_involvedrelation")?;
    // The events its rows name (any type's event fields), with their steps.
    let mut ids: Vec<u32> = Vec::new();
    for r in rec.rows(TEMPLATE) {
        let t = record::int(r, "type");
        for f in crate::records::gameobjects::types::fields(t) {
            if f.kind == crate::records::gameobjects::types::K::Event {
                let v = record::int(r, &format!("data{}", f.data));
                if v > 0 && !ids.contains(&(v as u32)) {
                    ids.push(v as u32);
                }
            }
        }
    }
    let scripts = crate::records::lists::script_steps(conn, world, "event_scripts", &ids)?;
    let quest_use = quest_use(conn, world, patch, entry, &rec)?;
    let objective_of = crate::records::quests::objective_of(conn, world, patch, crate::records::quests::ObjectiveOf::Object(entry))?;
    Ok(GoRecord {
        objective_of,
        entry,
        record: rec,
        starts,
        ends,
        scripts,
        patch,
        quest_use,
    })
}

/// What can make it usable when it's "Quest only" (see [`QuestUse`]).
fn quest_use(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    entry: u32,
    rec: &Record,
) -> Result<QuestUse, HistoryError> {
    let mut out = QuestUse::default();
    let has = |conn: &mut Conn, table: &str, column: &str| {
        crate::records::sql::has_column(conn, world, table, column)
    };
    if !has(conn, "gameobject_loot_template", "ChanceOrQuestChance")?
        || !has(conn, "reference_loot_template", "ChanceOrQuestChance")?
        || !has(conn, "item_template", "name")?
        || !has(conn, "quest_template", "ReqCreatureOrGOId4")?
    {
        return Ok(out);
    }
    let mut loot_ids: Vec<u32> = Vec::new();
    for r in rec.rows(TEMPLATE) {
        if let Some(c) = crate::records::gameobjects::types::loot_column(record::int(r, "type")) {
            let id = record::int(r, c);
            if id > 0 && !loot_ids.contains(&(id as u32)) {
                loot_ids.push(id as u32);
            }
        }
    }
    let in_patch = "`patch_min` <= ? AND `patch_max` >= ?";
    for id in loot_ids {
        let mut items: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `item` FROM {}.`gameobject_loot_template` WHERE `entry` = ? AND \
                 `ChanceOrQuestChance` < 0 AND `mincountOrRef` >= 0 AND {in_patch} ORDER BY `item`",
                q(world)
            ),
            (id, patch, patch),
        )?;
        let refs: Vec<i64> = conn.exec(
            format!(
                "SELECT DISTINCT -`mincountOrRef` FROM {}.`gameobject_loot_template` WHERE \
                 `entry` = ? AND `mincountOrRef` < 0 AND {in_patch}",
                q(world)
            ),
            (id, patch, patch),
        )?;
        for r in refs {
            let more: Vec<u32> = conn.exec(
                format!(
                    "SELECT DISTINCT `item` FROM {}.`reference_loot_template` WHERE `entry` = ? \
                     AND `ChanceOrQuestChance` < 0 AND `mincountOrRef` >= 0 AND {in_patch}",
                    q(world)
                ),
                (r, patch, patch),
            )?;
            for i in more {
                if !items.contains(&i) {
                    items.push(i);
                }
            }
        }
        let mut named = Vec::new();
        for i in items {
            let name: Option<Option<String>> = conn.exec_first(
                format!(
                    "SELECT `name` FROM {}.`item_template` WHERE `entry` = ? AND `patch` <= ? \
                     ORDER BY `patch` DESC LIMIT 1",
                    q(world)
                ),
                (i, patch),
            )?;
            named.push((i, name.flatten().unwrap_or_else(|| format!("item {i}"))));
        }
        out.loot.insert(id, named);
    }
    out.objective_of = conn.exec(
        format!(
            "SELECT DISTINCT `entry` FROM {}.`quest_template` WHERE ? IN (`ReqCreatureOrGOId1`, \
             `ReqCreatureOrGOId2`, `ReqCreatureOrGOId3`, `ReqCreatureOrGOId4`) ORDER BY `entry`",
            q(world)
        ),
        (-(entry as i64),),
    )?;
    Ok(out)
}

/// The next free gameobject entry.
pub fn next_entry(conn: &mut Conn, world: &str) -> Result<u32, HistoryError> {
    crate::records::sql::next_id(conn, world, TEMPLATE, "entry")
}

/// The items that save `after` over `before` (empty when nothing changed).
pub fn save_items(
    h: &mut History,
    conn: &mut Conn,
    before: &GoRecord,
    after: &Record,
) -> Result<Vec<Item>, HistoryError> {
    record::diff_record(h, conn, &before.record, after)
}

/// The items that save a gameobject and the lists edited with it (its loot,
/// [`crate::records::lists::save_attached`]).
#[allow(clippy::too_many_arguments)]
pub fn save_all(
    h: &mut History,
    conn: &mut Conn,
    world: &str,
    patch: u32,
    before: &GoRecord,
    after: &Record,
    lists: &[crate::records::lists::AttachedSave],
) -> Result<Vec<Item>, HistoryError> {
    let mut after = after.clone();
    let mut items =
        crate::records::lists::save_attached(h, conn, world, patch, TEMPLATE, &mut after, lists)?;
    items.extend(save_items(h, conn, before, &after)?);
    Ok(items)
}

/// A new gameobject, as the New object wizard describes it.
#[derive(Clone, Debug, Default)]
pub struct NewGo {
    pub entry: u32,
    pub name: String,
    pub kind: i64,
    pub display: i64,
    pub size: f64,
    /// `FactionTemplate` id (0 = none).
    pub faction: i64,
}

/// The history items that add `ng` to `world`: one `gameobject_template` row (patch 0, the
/// table's defaults, then the wizard's values). Refused when the id is taken in `world` or
/// the real world DB.
pub fn new_gameobject(
    conn: &mut Conn,
    world: &str,
    ng: &NewGo,
) -> Result<Vec<Item>, HistoryError> {
    if crate::records::sql::has_row(conn, world, TEMPLATE, "entry", ng.entry)? {
        return Err(HistoryError::Other(format!("gameobject {} already exists", ng.entry)));
    }
    if ng.entry == 0 || ng.name.trim().is_empty() {
        return Err(HistoryError::Other("a gameobject needs an id and a name".into()));
    }
    if ng.display <= 0 {
        return Err(HistoryError::Other("a gameobject needs a display (its model)".into()));
    }
    Ok(vec![Item {
        table: TEMPLATE.into(),
        before: None,
        after: Some(new_row(conn, world, ng)?),
    }])
}

fn new_row(conn: &mut Conn, world: &str, ng: &NewGo) -> Result<Row, HistoryError> {
    let mut row = crate::records::sql::default_row(conn, world, TEMPLATE)?;
    record::set_int(&mut row, "entry", ng.entry as i64);
    record::set_int(&mut row, "patch", 0);
    record::set_int(&mut row, "type", ng.kind);
    record::set_int(&mut row, "displayId", ng.display);
    record::set_int(&mut row, "faction", ng.faction);
    record::set_float(&mut row, "size", if ng.size > 0.0 { ng.size } else { 1.0 });
    record::set_text(&mut row, "name", ng.name.trim());
    Ok(row)
}

#[cfg(test)]
mod db_tests {
    use super::*;
    use crate::testing::test_db;

    /// Sunken Chest (32) is "Quest only": the test's copy names its quest drop, Oslow's
    /// Toolbox. Read only; skipped when the test login can't read a `mangos` with it.
    #[test]
    fn a_quest_only_chest_names_its_quest_drop() {
        let Some(mut c) = test_db() else { return };
        let Ok(g) = load(&mut c, "mangos", 10, 32) else { return };
        let loot = g.quest_use.loot.get(&1683).expect("loot table 1683 read");
        assert!(loot.iter().any(|(i, n)| *i == 1309 && n == "Oslow's Toolbox"), "{loot:?}");
    }

    /// Edit a gameobject, then add a new one; each saves as one entry.
    #[test]
    fn a_gameobject_saves_and_a_new_one_adds() {
        let Some(mut c) = test_db() else { return };
        let n = std::process::id();
        let world = format!("forge_test_gow2_{n}");
        let root = crate::testing::temp_dir("gameobject");
        c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
        let data: String = (0..24)
            .map(|i| format!(", `data{i}` INT NOT NULL DEFAULT 0"))
            .collect();
        for db in [&world] {
            c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            let w = q(db);
            for sql in [
                format!(
                    "CREATE TABLE {w}.`gameobject_template` (`entry` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `type` TINYINT \
                     UNSIGNED NOT NULL DEFAULT 0, `displayId` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `name` VARCHAR(100) NOT NULL DEFAULT '', `faction` SMALLINT \
                     UNSIGNED NOT NULL DEFAULT 0, `flags` INT UNSIGNED NOT NULL DEFAULT 0, \
                     `size` FLOAT NOT NULL DEFAULT 1{data}, PRIMARY KEY (`entry`, `patch`)) \
                     ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`gameobject_questrelation` (`id` MEDIUMINT UNSIGNED NOT \
                     NULL, `quest` MEDIUMINT UNSIGNED NOT NULL, PRIMARY KEY (`id`, `quest`)) \
                     ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`event_scripts` (`id` INT UNSIGNED NOT NULL DEFAULT 0, \
                     `delay` INT UNSIGNED NOT NULL DEFAULT 0, `command` INT UNSIGNED NOT NULL \
                     DEFAULT 0, `comments` VARCHAR(255) NOT NULL DEFAULT '') ENGINE=MyISAM"
                ),
            ] {
                c.query_drop(sql).unwrap();
            }
        }
        let w = q(&world);
        for sql in [
            // A goober whose event (data2) runs a script.
            format!(
                "INSERT INTO {w}.`gameobject_template` (`entry`, `type`, `displayId`, `name`, \
                 `data2`) VALUES (300, 10, 21, 'Lever', 77)"
            ),
            format!("INSERT INTO {w}.`gameobject_questrelation` VALUES (300, 55)"),
            format!("INSERT INTO {w}.`event_scripts` VALUES (77, 0, 11, 'open the door')"),
        ] {
            c.query_drop(sql).unwrap();
        }
        let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

        let before = load(&mut c, &world, 10, 300).unwrap();
        assert_eq!(before.starts, vec![55]);
        assert_eq!(before.scripts.get(&77).map(Vec::len), Some(1));
        assert_eq!(list(&mut c, &world, 10).unwrap()[0].kind, 10);
        let mut after = before.record.clone();
        record::set_text(&mut after.rows_mut(TEMPLATE)[0], "name", "Rusty Lever");
        let items = save_items(&mut h, &mut c, &before, &after).unwrap();
        assert_eq!(items.len(), 1, "{items:?}");
        h.record(&mut c, "Edit gameobject Lever (300)", &items).unwrap();
        let saved = load(&mut c, &world, 10, 300).unwrap();
        assert_eq!(record::text(&saved.record.rows(TEMPLATE)[0], "name"), "Rusty Lever");

        // A new chest.
        let entry = next_entry(&mut c, &world).unwrap();
        assert_eq!(entry, 301);
        let ng = NewGo {
            entry,
            name: "Small Chest".into(),
            kind: 3,
            display: 259,
            size: 0.0,
            faction: 0,
        };
        let items = new_gameobject(&mut c, &world, &ng).unwrap();
        h.record(&mut c, "Add gameobject Small Chest (301)", &items).unwrap();
        let chest = load(&mut c, &world, 10, 301).unwrap();
        let row = &chest.record.rows(TEMPLATE)[0];
        assert_eq!(record::int(row, "type"), 3);
        assert!((record::float(row, "size") - 1.0).abs() < 1e-6);
        assert!(new_gameobject(&mut c, &world, &ng).is_err());

        c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    }
}
