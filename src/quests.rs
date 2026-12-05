//! Quests as records ([`crate::record`]): the list, one quest with everything linked to it, and
//! saving an edited quest through the sandbox history. The editor window is
//! [`crate::quest_editor`].
//!
//! A quest is its `quest_template` rows (one per patch it changed in; the server uses the
//! newest at or below `WowPatch`), who starts and ends it (`creature_`/`gameobject_questrelation`,
//! `…_involvedrelation`), an explore trigger (`areatrigger_involvedrelation`), events
//! (`game_event_quest`) and translations (`locales_quest`). Items that start it
//! (`item_template.start_quest`) are item rows, changed on save from a list of item entries.
//! Start/complete scripts and where required items drop are read for display only.

use std::collections::{HashMap, HashSet};

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::history::{q, read_rows, History, HistoryError, Item, Row};
use crate::record::{self, Record};

/// The tables of a quest record, and the column holding the quest id.
pub const QUEST_PARTS: &[(&str, &str)] = &[
    ("quest_template", "entry"),
    ("creature_questrelation", "quest"),
    ("creature_involvedrelation", "quest"),
    ("gameobject_questrelation", "quest"),
    ("gameobject_involvedrelation", "quest"),
    ("areatrigger_involvedrelation", "quest"),
    ("game_event_quest", "quest"),
    ("locales_quest", "entry"),
];

/// A quest as the list shows it (its effective row).
#[derive(Clone, Debug)]
pub struct QuestSummary {
    pub entry: u32,
    pub title: String,
    pub level: i64,
    pub min_level: i64,
    pub zone: i64,
    pub xp: i64,
    pub money: i64,
    /// `NextQuestInChain` (0 = none): which quests another one leads to.
    pub next_in_chain: u32,
    pub title_lc: String,
}

/// Where a required item comes from: a creature's or chest's loot.
#[derive(Clone, Debug)]
pub struct DropSource {
    pub item: u32,
    /// true: a gameobject template; false: a creature template.
    pub object: bool,
    pub source: u32,
    /// Loot chance in percent (negative in the table = quest-only drop; shown positive).
    pub chance: f32,
    pub quest_only: bool,
}

/// One quest, loaded.
#[derive(Clone, Debug)]
pub struct QuestRecord {
    pub entry: u32,
    pub record: Record,
    /// Items whose effective row starts this quest.
    pub item_starters: Vec<u32>,
    /// `quest_start_scripts` / `quest_end_scripts` rows for its StartScript / CompleteScript.
    pub scripts: Vec<(String, Vec<Row>)>,
    pub drops: Vec<DropSource>,
    /// The server's patch (`WowPatch`): which `quest_template` row it uses.
    pub patch: u32,
}

impl QuestRecord {
    /// The index of the `quest_template` row the server uses: the newest patch at or below
    /// [`Self::patch`] (else the oldest).
    pub fn effective(&self) -> Option<usize> {
        effective_index(self.record.rows("quest_template"), self.patch)
    }
}

pub fn effective_index(rows: &[Row], patch: u32) -> Option<usize> {
    let p = |r: &Row| record::int(r, "patch");
    rows.iter()
        .enumerate()
        .filter(|(_, r)| p(r) <= patch as i64)
        .max_by_key(|(_, r)| p(r))
        .or_else(|| rows.iter().enumerate().min_by_key(|(_, r)| p(r)))
        .map(|(i, _)| i)
}

/// entry, patch, Title, QuestLevel, MinLevel, ZoneOrSort, RewXP, RewOrReqMoney, NextQuestInChain.
type SummaryRow = (u32, u32, Option<String>, i64, i64, i64, i64, i64, i64);

/// Every quest's effective row, by entry.
pub fn list(conn: &mut Conn, world: &str, patch: u32) -> Result<Vec<QuestSummary>, HistoryError> {
    let rows: Vec<SummaryRow> = conn.exec(
        format!(
            "SELECT `entry`, `patch`, `Title`, `QuestLevel`, `MinLevel`, `ZoneOrSort`, \
                    `RewXP`, `RewOrReqMoney`, `NextQuestInChain` \
             FROM {}.`quest_template` WHERE `patch` <= ? ORDER BY `entry`, `patch`",
            q(world)
        ),
        (patch,),
    )?;
    let mut by: Vec<QuestSummary> = Vec::new();
    for (entry, _, title, level, min_level, zone, xp, money, next) in rows {
        let title = title.unwrap_or_default();
        let s = QuestSummary {
            entry,
            title_lc: title.to_lowercase(),
            title,
            level,
            min_level,
            zone,
            xp,
            money,
            next_in_chain: next.max(0) as u32,
        };
        // Rows come by entry then patch: a later one replaces the earlier.
        match by.last_mut() {
            Some(last) if last.entry == entry => *last = s,
            _ => by.push(s),
        }
    }
    Ok(by)
}

/// Every item's effective name, by entry.
pub fn item_names(
    conn: &mut Conn,
    world: &str,
    patch: u32,
) -> Result<Vec<(u32, String)>, HistoryError> {
    let rows: Vec<(u32, Option<String>)> = conn.exec(
        format!(
            "SELECT `entry`, `name` FROM {}.`item_template` WHERE `patch` <= ? \
             ORDER BY `entry`, `patch`",
            q(world)
        ),
        (patch,),
    )?;
    let mut out: Vec<(u32, String)> = Vec::new();
    for (entry, name) in rows {
        let name = name.unwrap_or_default();
        match out.last_mut() {
            Some(last) if last.0 == entry => last.1 = name,
            _ => out.push((entry, name)),
        }
    }
    Ok(out)
}

/// One quest with its linked rows.
pub fn load(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    entry: u32,
) -> Result<QuestRecord, HistoryError> {
    let specs: Vec<(&str, &str, Value)> = QUEST_PARTS
        .iter()
        .map(|(t, c)| (*t, *c, Value::from(entry)))
        .collect();
    let rec = record::load(conn, world, &specs)?;
    if rec.rows("quest_template").is_empty() {
        return Err(HistoryError::Other(format!("there is no quest {entry}")));
    }
    let mut out = QuestRecord {
        entry,
        record: rec,
        item_starters: item_starters(conn, world, patch, entry)?
            .into_iter()
            .map(|(e, _)| e)
            .collect(),
        scripts: Vec::new(),
        drops: Vec::new(),
        patch,
    };
    let main = out
        .effective()
        .map(|i| out.record.rows("quest_template")[i].clone())
        .unwrap_or_default();
    for (table, column) in [
        ("quest_start_scripts", "StartScript"),
        ("quest_end_scripts", "CompleteScript"),
    ] {
        let id = record::int(&main, column);
        if id > 0 && crate::edits::has_column(conn, world, table, "id")? {
            let rows = read_rows(
                conn,
                &format!(
                    "SELECT * FROM {}.{} WHERE `id` = ? ORDER BY `delay`",
                    q(world),
                    q(table)
                ),
                vec![Value::from(id)],
            )?;
            out.scripts.push((table.to_string(), rows));
        }
    }
    let wanted: Vec<u32> = (1..=4)
        .flat_map(|i| {
            [
                record::int(&main, &format!("ReqItemId{i}")),
                record::int(&main, &format!("ReqSourceId{i}")),
            ]
        })
        .filter(|&e| e > 0)
        .map(|e| e as u32)
        .collect();
    out.drops = drops(conn, world, &wanted).unwrap_or_default();
    Ok(out)
}

/// Items whose effective row starts `quest`: (entry, patch of that row).
fn item_starters(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    quest: u32,
) -> Result<Vec<(u32, u32)>, HistoryError> {
    let entries: Vec<u32> = conn.exec(
        format!(
            "SELECT DISTINCT `entry` FROM {}.`item_template` WHERE `start_quest` = ?",
            q(world)
        ),
        (quest,),
    )?;
    let mut out = Vec::new();
    for e in entries {
        if let Some((p, sq)) = effective_item(conn, world, patch, e)? {
            if sq == quest {
                out.push((e, p));
            }
        }
    }
    Ok(out)
}

/// An item's effective row: (its patch, its start_quest).
fn effective_item(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    entry: u32,
) -> Result<Option<(u32, u32)>, HistoryError> {
    Ok(conn.exec_first(
        format!(
            "SELECT `patch`, `start_quest` FROM {}.`item_template` WHERE `entry` = ? \
             AND `patch` <= ? ORDER BY `patch` DESC LIMIT 1",
            q(world)
        ),
        (entry, patch),
    )?)
}

/// Where these items drop: creature loot (by the templates' `loot_id`) and chest or fishing-hole
/// loot (gameobject `data1`).
pub fn drops(conn: &mut Conn, world: &str, items: &[u32]) -> Result<Vec<DropSource>, HistoryError> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let list = vec!["?"; items.len()].join(", ");
    let params: Vec<Value> = items.iter().map(|&i| Value::from(i)).collect();
    let w = q(world);
    let mut out = Vec::new();
    let creatures: Vec<(u32, u32, f32)> = conn.exec(
        format!(
            "SELECT DISTINCT ct.`entry`, l.`item`, l.`ChanceOrQuestChance` \
             FROM {w}.`creature_loot_template` l JOIN {w}.`creature_template` ct \
               ON ct.`loot_id` = l.`entry` \
             WHERE l.`item` IN ({list}) ORDER BY l.`item`, ct.`entry` LIMIT 200"
        ),
        params.clone(),
    )?;
    for (source, item, chance) in creatures {
        out.push(DropSource {
            item,
            object: false,
            source,
            chance: chance.abs(),
            quest_only: chance < 0.0,
        });
    }
    let objects: Vec<(u32, u32, f32)> = conn.exec(
        format!(
            "SELECT DISTINCT g.`entry`, l.`item`, l.`ChanceOrQuestChance` \
             FROM {w}.`gameobject_loot_template` l JOIN {w}.`gameobject_template` g \
               ON g.`data1` = l.`entry` AND g.`type` IN (3, 25) \
             WHERE l.`item` IN ({list}) ORDER BY l.`item`, g.`entry` LIMIT 200"
        ),
        params,
    )?;
    for (source, item, chance) in objects {
        out.push(DropSource {
            item,
            object: true,
            source,
            chance: chance.abs(),
            quest_only: chance < 0.0,
        });
    }
    Ok(out)
}

/// `UNIT_NPC_FLAG_QUESTGIVER`: without it an NPC offers no quests (VMaNGOS no longer warns).
pub const QUESTGIVER_FLAG: i64 = 0x2;

/// A simple quest, as the New quest wizard describes it.
#[derive(Clone, Debug, Default)]
pub struct NewQuest {
    pub entry: u32,
    pub title: String,
    pub level: i64,
    pub min_level: i64,
    /// `RequiredRaces` (0 = any).
    pub races: i64,
    /// `ZoneOrSort` (negative = a quest category).
    pub zone: i64,
    /// Who gives it and who takes it back: (is a gameobject, entry).
    pub giver: (bool, u32),
    pub ender: (bool, u32),
    /// Set the quest-giver flag on a creature giver/ender that lacks it.
    pub make_giver: bool,
    /// Creatures to kill and items to bring: (entry, count), up to 4 each.
    pub kills: Vec<(u32, i64)>,
    pub items: Vec<(u32, i64)>,
    pub details: String,
    pub objectives: String,
    pub progress: String,
    pub completion: String,
    pub xp: i64,
    /// `RewMoneyMaxLevel`: paid instead of the XP at max level.
    pub max_money: i64,
    pub money: i64,
    /// "Choose one of" (up to 6) and always-given (up to 4) items: (entry, count).
    pub choice: Vec<(u32, i64)>,
    pub fixed: Vec<(u32, i64)>,
    /// One reputation reward: (faction, value); faction 0 = none.
    pub rep: (u32, i64),
}

/// The next free quest id: one past the highest in the sandbox or the real world DB.
pub fn next_quest_entry(conn: &mut Conn, world: &str, real: &str) -> Result<u32, HistoryError> {
    let mut top = 0u32;
    for db in [world, real] {
        let m: Option<Option<u32>> =
            conn.query_first(format!("SELECT MAX(`entry`) FROM {}.`quest_template`", q(db)))?;
        top = top.max(m.flatten().unwrap_or(0));
    }
    Ok(top + 1)
}

/// The history items that add `nq` to `world`: its `quest_template` row (patch 0, so every
/// patch has it; the table's defaults, then the wizard's values), who gives and takes it, and
/// the quest-giver flag on a creature template that lacks it. Refused when the id is taken in
/// the sandbox or the real world DB.
pub fn new_quest(
    conn: &mut Conn,
    world: &str,
    real: &str,
    patch: u32,
    nq: &NewQuest,
) -> Result<Vec<Item>, HistoryError> {
    for db in [world, real] {
        let n: Option<u64> = conn.exec_first(
            format!("SELECT COUNT(*) FROM {}.`quest_template` WHERE `entry` = ?", q(db)),
            (nq.entry,),
        )?;
        if n.unwrap_or(0) > 0 {
            return Err(HistoryError::Other(format!(
                "quest {} already exists in {db}",
                nq.entry
            )));
        }
    }
    if nq.entry == 0 || nq.title.trim().is_empty() {
        return Err(HistoryError::Other("a quest needs an id and a title".into()));
    }
    let mut row = crate::edits::default_row(conn, world, "quest_template")?;
    let mut int = |c: &str, v: i64| record::set_int(&mut row, c, v);
    int("entry", nq.entry as i64);
    int("patch", 0);
    int("Method", 2);
    int("QuestFlags", 0x8); // Sharable, as most of the game's quests are.
    int("QuestLevel", nq.level);
    int("MinLevel", nq.min_level);
    int("RequiredRaces", nq.races);
    int("ZoneOrSort", nq.zone);
    int("RewXP", nq.xp);
    int("RewMoneyMaxLevel", nq.max_money);
    int("RewOrReqMoney", nq.money);
    for (i, (e, n)) in nq.kills.iter().take(4).enumerate() {
        int(&format!("ReqCreatureOrGOId{}", i + 1), *e as i64);
        int(&format!("ReqCreatureOrGOCount{}", i + 1), *n);
    }
    for (i, (e, n)) in nq.items.iter().take(4).enumerate() {
        int(&format!("ReqItemId{}", i + 1), *e as i64);
        int(&format!("ReqItemCount{}", i + 1), *n);
    }
    for (i, (e, n)) in nq.choice.iter().take(6).enumerate() {
        int(&format!("RewChoiceItemId{}", i + 1), *e as i64);
        int(&format!("RewChoiceItemCount{}", i + 1), *n);
    }
    for (i, (e, n)) in nq.fixed.iter().take(4).enumerate() {
        int(&format!("RewItemId{}", i + 1), *e as i64);
        int(&format!("RewItemCount{}", i + 1), *n);
    }
    if nq.rep.0 > 0 {
        int("RewRepFaction1", nq.rep.0 as i64);
        int("RewRepValue1", nq.rep.1);
    }
    for (c, t) in [
        ("Title", &nq.title),
        ("Details", &nq.details),
        ("Objectives", &nq.objectives),
        ("RequestItemsText", &nq.progress),
        ("OfferRewardText", &nq.completion),
    ] {
        record::set_text(&mut row, c, t);
    }
    let mut items = vec![Item::Row {
        table: "quest_template".into(),
        before: None,
        after: Some(row),
    }];
    for ((object, id), start) in [(nq.giver, true), (nq.ender, false)] {
        let table = match (object, start) {
            (false, true) => "creature_questrelation",
            (true, true) => "gameobject_questrelation",
            (false, false) => "creature_involvedrelation",
            (true, false) => "gameobject_involvedrelation",
        };
        let mut r = crate::edits::default_row(conn, world, table)?;
        record::set_int(&mut r, "id", id as i64);
        record::set_int(&mut r, "quest", nq.entry as i64);
        record::set_int(&mut r, "patch_min", 0);
        record::set_int(&mut r, "patch_max", 10);
        items.push(Item::Row {
            table: table.into(),
            before: None,
            after: Some(r),
        });
    }
    if nq.make_giver {
        let mut done = Vec::new();
        for (object, id) in [nq.giver, nq.ender] {
            if object || done.contains(&id) {
                continue;
            }
            done.push(id);
            if let Some(item) = questgiver_flag(conn, world, patch, id)? {
                items.push(item);
            }
        }
    }
    Ok(items)
}

/// The update that sets the quest-giver flag on creature `entry`'s effective template row, or
/// `None` when it has it.
fn questgiver_flag(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    entry: u32,
) -> Result<Option<Item>, HistoryError> {
    let row = read_rows(
        conn,
        &format!(
            "SELECT * FROM {}.`creature_template` WHERE `entry` = ? AND `patch` <= ? \
             ORDER BY `patch` DESC LIMIT 1",
            q(world)
        ),
        vec![Value::from(entry), Value::from(patch)],
    )?
    .into_iter()
    .next()
    .ok_or_else(|| HistoryError::Other(format!("there is no creature {entry}")))?;
    let flags = record::int(&row, "npc_flags");
    if flags & QUESTGIVER_FLAG != 0 {
        return Ok(None);
    }
    let mut after = row.clone();
    record::set_int(&mut after, "npc_flags", flags | QUESTGIVER_FLAG);
    Ok(Some(Item::Row {
        table: "creature_template".into(),
        before: Some(row),
        after: Some(after),
    }))
}

/// The items that save `after` over `before`: the record's rows, and item rows for the starter
/// list. Empty when nothing changed.
pub fn save_items(
    h: &mut History,
    conn: &mut Conn,
    before: &QuestRecord,
    after: &Record,
    starters: &[u32],
) -> Result<Vec<Item>, HistoryError> {
    let mut items = record::diff_record(h, conn, &before.record, after)?;
    let world = h.world().to_string();
    let old: HashSet<u32> = before.item_starters.iter().copied().collect();
    let new: HashSet<u32> = starters.iter().copied().collect();
    let mut changes: HashMap<u32, u32> = HashMap::new();
    for &e in old.difference(&new) {
        changes.insert(e, 0);
    }
    for &e in new.difference(&old) {
        changes.insert(e, before.entry);
    }
    let mut entries: Vec<u32> = changes.keys().copied().collect();
    entries.sort_unstable();
    for e in entries {
        let Some((p, _)) = effective_item(conn, &world, before.patch, e)? else {
            return Err(HistoryError::Other(format!("there is no item {e}")));
        };
        let row = read_rows(
            conn,
            &format!(
                "SELECT * FROM {}.`item_template` WHERE `entry` = ? AND `patch` = ?",
                q(&world)
            ),
            vec![Value::from(e), Value::from(p)],
        )?
        .into_iter()
        .next()
        .ok_or_else(|| HistoryError::Other(format!("item {e} vanished")))?;
        let mut moved = row.clone();
        record::set_int(&mut moved, "start_quest", changes[&e] as i64);
        if moved != row {
            items.push(Item::Row {
                table: "item_template".into(),
                before: Some(row),
                after: Some(moved),
            });
        }
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_effective_row_is_the_newest_at_or_below_the_patch() {
        let row = |p: i64| vec![("patch".to_string(), Value::Int(p))];
        let rows = vec![row(0), row(7), row(9)];
        assert_eq!(effective_index(&rows, 10), Some(2));
        assert_eq!(effective_index(&rows, 8), Some(1));
        assert_eq!(effective_index(&rows, 0), Some(0));
        assert_eq!(effective_index(&[row(5)], 2), Some(0));
        assert_eq!(effective_index(&[], 2), None);
    }
}

#[cfg(test)]
mod db_tests {
    use super::*;
    use mysql::prelude::Queryable;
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

    /// Load a quest, change its title, NPCs, translations and starting item, save it as one
    /// entry, then undo it.
    #[test]
    fn a_quest_saves_and_undoes() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_questw_{n}");
        let meta = format!("forge_test_questm_{n}");
        let root = crate::store::tests::temp_dir("quest");
        for db in [&world, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        c.query_drop(format!("CREATE DATABASE {}", q(&world))).unwrap();
        let w = q(&world);
        for sql in [
            format!(
                "CREATE TABLE {w}.`quest_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `Title` TEXT, \
                 `QuestLevel` SMALLINT NOT NULL DEFAULT 1, `RewXP` INT UNSIGNED NOT NULL \
                 DEFAULT 0, PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_questrelation` (`id` MEDIUMINT UNSIGNED NOT NULL, \
                 `quest` MEDIUMINT UNSIGNED NOT NULL, `patch_min` TINYINT UNSIGNED NOT NULL \
                 DEFAULT 0, `patch_max` TINYINT UNSIGNED NOT NULL DEFAULT 10, \
                 PRIMARY KEY (`id`, `quest`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`locales_quest` (`entry` MEDIUMINT UNSIGNED NOT NULL \
                 PRIMARY KEY, `Title_loc2` TEXT) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`item_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `start_quest` MEDIUMINT \
                 UNSIGNED NOT NULL DEFAULT 0, PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "INSERT INTO {w}.`quest_template` VALUES (7, 0, 'Old title', 4, 100), \
                 (7, 5, 'Kobold Camp Cleanup', 5, 170)"
            ),
            format!("INSERT INTO {w}.`creature_questrelation` VALUES (197, 7, 0, 10)"),
            format!("INSERT INTO {w}.`item_template` VALUES (1307, 0, 0)"),
        ] {
            c.query_drop(sql).unwrap();
        }
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();

        let before = load(&mut c, &world, 10, 7).unwrap();
        let eff = before.effective().unwrap();
        assert_eq!(record::int(&before.record.rows("quest_template")[eff], "patch"), 5);
        assert_eq!(before.record.rows("creature_questrelation").len(), 1);
        assert!(before.item_starters.is_empty());

        let mut after = before.record.clone();
        record::set_text(&mut after.rows_mut("quest_template")[eff], "Title", "Kobolds");
        let rel = after
            .new_row("creature_questrelation", &[("id", 823), ("quest", 7)])
            .unwrap();
        after.rows_mut("creature_questrelation").clear();
        after.rows_mut("creature_questrelation").push(rel);
        let mut loc = after.new_row("locales_quest", &[("entry", 7)]).unwrap();
        record::set_text(&mut loc, "Title_loc2", "Kobolds (fr)");
        after.rows_mut("locales_quest").push(loc);
        let items = save_items(&mut h, &mut c, &before, &after, &[1307]).unwrap();
        // Title update, relation delete + insert, translation insert, item update.
        assert_eq!(items.len(), 5, "{items:?}");
        h.record(&mut c, "Edit quest Kobolds (7)", None, &items).unwrap();

        let saved = load(&mut c, &world, 10, 7).unwrap();
        assert_eq!(record::text(&saved.record.rows("quest_template")[eff], "Title"), "Kobolds");
        assert_eq!(record::text(&saved.record.rows("quest_template")[0], "Title"), "Old title");
        let ids: Vec<i64> = saved
            .record
            .rows("creature_questrelation")
            .iter()
            .map(|r| record::int(r, "id"))
            .collect();
        assert_eq!(ids, vec![823]);
        assert_eq!(saved.record.rows("locales_quest").len(), 1);
        assert_eq!(saved.item_starters, vec![1307]);
        // Saving what's there changes nothing.
        let again = save_items(&mut h, &mut c, &saved, &saved.record, &[1307]).unwrap();
        assert!(again.is_empty(), "{again:?}");

        h.undo(&mut c, 1).unwrap();
        let undone = load(&mut c, &world, 10, 7).unwrap();
        assert_eq!(undone.record.parts, before.record.parts);
        assert!(undone.item_starters.is_empty());

        for db in [&world, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The wizard's quest: the next free id across both databases, its rows, the quest-giver
    /// flag on the template row the server uses, and undo.
    #[test]
    fn a_new_quest_is_added_and_undone() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_nqw_{n}");
        let real = format!("forge_test_nqr_{n}");
        let meta = format!("forge_test_nqm_{n}");
        let root = crate::store::tests::temp_dir("newquest");
        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        for db in [&world, &real] {
            let w = q(db);
            c.query_drop(format!("CREATE DATABASE {w}")).unwrap();
            c.query_drop(format!(
                "CREATE TABLE {w}.`quest_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `Title` TEXT, `Details` TEXT, \
                 `Method` TINYINT UNSIGNED NOT NULL DEFAULT 2, `QuestLevel` SMALLINT NOT NULL \
                 DEFAULT 1, `ReqCreatureOrGOId1` MEDIUMINT NOT NULL DEFAULT 0, \
                 `ReqCreatureOrGOCount1` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                 PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ))
            .unwrap();
        }
        let w = q(&world);
        for t in ["creature_questrelation", "creature_involvedrelation"] {
            c.query_drop(format!(
                "CREATE TABLE {w}.`{t}` (`id` MEDIUMINT UNSIGNED NOT NULL, \
                 `quest` MEDIUMINT UNSIGNED NOT NULL, `patch_min` TINYINT UNSIGNED NOT NULL \
                 DEFAULT 0, `patch_max` TINYINT UNSIGNED NOT NULL DEFAULT 10, \
                 PRIMARY KEY (`id`, `quest`)) ENGINE=MyISAM"
            ))
            .unwrap();
        }
        c.query_drop(format!(
            "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
             `patch` TINYINT UNSIGNED NOT NULL, `npc_flags` INT UNSIGNED NOT NULL DEFAULT 0, \
             PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
        ))
        .unwrap();
        c.query_drop(format!(
            "CREATE TABLE {w}.`item_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
             `patch` TINYINT UNSIGNED NOT NULL, `start_quest` MEDIUMINT UNSIGNED NOT NULL \
             DEFAULT 0, PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
        ))
        .unwrap();
        c.query_drop(format!("INSERT INTO {w}.`creature_template` VALUES (197, 0, 0), (197, 5, 1)"))
            .unwrap();
        c.query_drop(format!("INSERT INTO {w}.`quest_template` (`entry`, `Title`) VALUES (7, 'A')"))
            .unwrap();
        c.query_drop(format!(
            "INSERT INTO {}.`quest_template` (`entry`, `Title`) VALUES (20, 'Real only')",
            q(&real)
        ))
        .unwrap();
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();

        let entry = next_quest_entry(&mut c, &world, &real).unwrap();
        assert_eq!(entry, 21);
        let mut nq = NewQuest {
            entry,
            title: "Kobold Camp Cleanup".into(),
            level: 4,
            min_level: 1,
            giver: (false, 197),
            ender: (false, 197),
            make_giver: true,
            kills: vec![(6, 10)],
            details: "Clear them out, $N.".into(),
            ..Default::default()
        };
        // Taken ids are refused, in either database.
        for taken in [7, 20] {
            let mut t = nq.clone();
            t.entry = taken;
            assert!(new_quest(&mut c, &world, &real, 10, &t).is_err());
        }
        let items = new_quest(&mut c, &world, &real, 10, &nq).unwrap();
        // The quest, who gives it, who takes it, the flag.
        assert_eq!(items.len(), 4, "{items:?}");
        h.record(&mut c, "Add quest Kobold Camp Cleanup (21)", None, &items).unwrap();

        let added = load(&mut c, &world, 10, 21).unwrap();
        let row = &added.record.rows("quest_template")[0];
        assert_eq!(record::text(row, "Title"), "Kobold Camp Cleanup");
        assert_eq!(record::int(row, "ReqCreatureOrGOId1"), 6);
        assert_eq!(record::int(row, "ReqCreatureOrGOCount1"), 10);
        assert_eq!(record::int(row, "Method"), 2);
        assert_eq!(added.record.rows("creature_questrelation").len(), 1);
        assert_eq!(added.record.rows("creature_involvedrelation").len(), 1);
        let flags = |c: &mut Conn| -> Vec<(u32, u32)> {
            c.query(format!(
                "SELECT `patch`, `npc_flags` FROM {w}.`creature_template` ORDER BY `patch`"
            ))
            .unwrap()
        };
        // Only the row the server uses (patch 5) gets the flag.
        assert_eq!(flags(&mut c), vec![(0, 0), (5, 3)]);
        // Already a quest giver: no flag change the second time.
        nq.entry = 22;
        assert_eq!(new_quest(&mut c, &world, &real, 10, &nq).unwrap().len(), 3);

        h.undo(&mut c, 1).unwrap();
        assert!(load(&mut c, &world, 10, 21).is_err());
        assert_eq!(flags(&mut c), vec![(0, 0), (5, 1)]);

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
