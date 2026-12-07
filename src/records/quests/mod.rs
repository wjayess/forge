//! Quests as records ([`crate::records::record`]): the list, one quest with everything linked to it, and
//! saving an edited quest through the history. The editor window is
//! the quest editor (`web/quest.rs`).
//!
//! A quest is its `quest_template` rows (one per patch it changed in; the server uses the
//! newest at or below `WowPatch`), who starts and ends it (`creature_`/`gameobject_questrelation`,
//! `…_involvedrelation`), an explore trigger (`areatrigger_involvedrelation`), events
//! (`game_event_quest`) and translations (`locales_quest`). Items that start it
//! (`item_template.start_quest`) are item rows, changed on save from a list of item entries.
//! Start/complete scripts and where required items drop are read for display only.

pub mod delete;
pub mod reward_data;
pub mod rewards;

use std::collections::{HashMap, HashSet};

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, read_rows, History, HistoryError, Item, Row};
use crate::records::record::{self, Record};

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
    /// `NextQuestInChain` (0 = none): which quests another one leads to.
    pub next_in_chain: u32,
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

/// entry, patch, Title, QuestLevel, MinLevel, ZoneOrSort, NextQuestInChain.
type SummaryRow = (u32, u32, Option<String>, i64, i64, i64, i64);

/// Every quest's effective row, by entry.
pub fn list(conn: &mut Conn, world: &str, patch: u32) -> Result<Vec<QuestSummary>, HistoryError> {
    let rows: Vec<SummaryRow> = conn.exec(
        format!(
            "SELECT `entry`, `patch`, `Title`, `QuestLevel`, `MinLevel`, `ZoneOrSort`, \
                    `NextQuestInChain` \
             FROM {}.`quest_template` WHERE `patch` <= ? ORDER BY `entry`, `patch`",
            q(world)
        ),
        (patch,),
    )?;
    let mut by: Vec<QuestSummary> = Vec::new();
    for (entry, _, title, level, min_level, zone, next) in rows {
        let title = title.unwrap_or_default();
        let s = QuestSummary {
            entry,
            title,
            level,
            min_level,
            zone,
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
        if id > 0 && crate::records::sql::has_column(conn, world, table, "id")? {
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

/// What a record is a quest objective as: a creature (kill), a gameobject (use) or an item
/// (collect, or the item a quest hands out for an objective).
#[derive(Clone, Copy, Debug)]
pub enum ObjectiveOf {
    Creature(u32),
    Object(u32),
    Item(u32),
}

/// The quests (the row the server uses, ≤ `patch`) with it as an objective: (quest, title,
/// what: "Kill", "Spell cast", "Use", "Collect", "Carry"), by quest id. For the editors'
/// headers.
pub fn objective_of(conn: &mut Conn, world: &str, patch: u32, of: ObjectiveOf) -> Result<Vec<(u32, String, &'static str)>, HistoryError> {
    let slots = |base: &str| (1..=4).map(|k| format!("`{base}{k}`")).collect::<Vec<_>>().join(", ");
    let (cond, args): (String, Vec<Value>) = match of {
        ObjectiveOf::Creature(e) => (format!("? IN ({})", slots("ReqCreatureOrGOId")), vec![Value::from(e)]),
        ObjectiveOf::Object(e) => (format!("? IN ({})", slots("ReqCreatureOrGOId")), vec![Value::from(-i64::from(e))]),
        ObjectiveOf::Item(e) => (
            format!("(? IN ({}) OR ? IN ({}))", slots("ReqItemId"), slots("ReqSourceId")),
            vec![Value::from(e), Value::from(e)],
        ),
    };
    let mut params = vec![Value::from(patch)];
    params.extend(args);
    let rows = read_rows(
        conn,
        &format!(
            "SELECT * FROM {w}.`quest_template` t WHERE t.`patch` = (SELECT MAX(r.`patch`) FROM \
             {w}.`quest_template` r WHERE r.`entry` = t.`entry` AND r.`patch` <= ?) AND {cond} ORDER BY t.`entry`",
            w = q(world)
        ),
        params,
    )?;
    let int = |row: &Row, c: &str| -> i64 {
        match row.iter().find(|(n, _)| n == c).map(|(_, v)| v) {
            Some(Value::Int(i)) => *i,
            Some(Value::UInt(u)) => *u as i64,
            Some(Value::Bytes(b)) => String::from_utf8_lossy(b).parse().unwrap_or(0),
            _ => 0,
        }
    };
    let mut out = Vec::new();
    for row in rows {
        let entry = int(&row, "entry") as u32;
        let title = match row.iter().find(|(n, _)| n == "Title").map(|(_, v)| v) {
            Some(Value::Bytes(b)) => String::from_utf8_lossy(b).into_owned(),
            _ => String::new(),
        };
        let mut whats: Vec<&'static str> = Vec::new();
        for k in 1..=4 {
            let what = match of {
                ObjectiveOf::Creature(e) | ObjectiveOf::Object(e) => {
                    let id = if matches!(of, ObjectiveOf::Object(_)) { -i64::from(e) } else { i64::from(e) };
                    if int(&row, &format!("ReqCreatureOrGOId{k}")) != id {
                        continue;
                    }
                    if int(&row, &format!("ReqSpellCast{k}")) != 0 {
                        "Spell cast"
                    } else if matches!(of, ObjectiveOf::Object(_)) {
                        "Use"
                    } else {
                        "Kill"
                    }
                }
                ObjectiveOf::Item(e) => {
                    if int(&row, &format!("ReqItemId{k}")) == i64::from(e) {
                        "Collect"
                    } else if int(&row, &format!("ReqSourceId{k}")) == i64::from(e) {
                        "Carry"
                    } else {
                        continue;
                    }
                }
            };
            if !whats.contains(&what) {
                whats.push(what);
            }
        }
        for w in whats {
            out.push((entry, title.clone(), w));
        }
    }
    Ok(out)
}

/// The next free quest id.
pub fn next_quest_entry(conn: &mut Conn, world: &str) -> Result<u32, HistoryError> {
    crate::records::sql::next_id(conn, world, "quest_template", "entry")
}

/// The history items that add `nq` to `world`: its `quest_template` row (patch 0, so every
/// patch has it; the table's defaults, then the wizard's values), who gives and takes it, and
/// the quest-giver flag on a creature template that lacks it. Refused when the id is taken.
pub fn new_quest(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    nq: &NewQuest,
) -> Result<Vec<Item>, HistoryError> {
    if crate::records::sql::has_row(conn, world, "quest_template", "entry", nq.entry)? {
        return Err(HistoryError::Other(format!("quest {} already exists", nq.entry)));
    }
    if nq.entry == 0 || nq.title.trim().is_empty() {
        return Err(HistoryError::Other("a quest needs an id and a title".into()));
    }
    let mut row = crate::records::sql::default_row(conn, world, "quest_template")?;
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
    let mut items = vec![Item {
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
        let mut r = crate::records::sql::default_row(conn, world, table)?;
        record::set_int(&mut r, "id", id as i64);
        record::set_int(&mut r, "quest", nq.entry as i64);
        record::set_int(&mut r, "patch_min", 0);
        record::set_int(&mut r, "patch_max", 10);
        items.push(Item {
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
    Ok(Some(Item {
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
            items.push(Item {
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
mod db_tests;
