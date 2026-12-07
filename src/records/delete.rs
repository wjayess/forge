//! Deleting a record, whatever its kind: the plan every kind fills in ([`DeletePlan`]: what
//! goes with it, what else changes, what blocks it), and what the kinds' plans share.
//!
//! The rules (each kind's `delete` module says what they mean for it):
//! - nothing may point at a deleted record, so every row keyed to it goes;
//! - a creature's or gameobject's spawns go with it, each with its own rows ([`spawns_go`]);
//! - the lists it names go too, but never one anything else uses: those are kept and named
//!   ([`PlanList`]);
//! - what points at it from other records waits for the red Confirm ([`Fixes`]): a row that
//!   exists only to point at it goes, a column naming it is cleared (a slot of several: the
//!   later ones move up), and a quest left with no objective is deleted too
//!   ([`delete_emptied_quests`]);
//! - what forge can't change here only blocks (`blockers`).
//!
//! [`delete_items`] turns a plan into the rows of one change, so one undo puts everything
//! back.

use std::collections::HashSet;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, read_rows, HistoryError, Item, Row};
use crate::records::lists::{self, ListKind};

/// A list the creature names.
#[derive(Clone, Debug)]
pub struct PlanList {
    pub kind: &'static ListKind,
    pub id: u32,
    /// "Loot table 448".
    pub title: String,
    /// Who else uses it ("Hogger (448)", "gossip menu 12", "a script step (event_scripts 9)");
    /// empty: only this creature, so it goes with "and its lists".
    pub shared_with: Vec<String>,
}

/// What deleting a record (a creature, a gameobject) would do, read fresh each time.
#[derive(Clone, Debug, Default)]
pub struct DeletePlan {
    pub entry: u32,
    pub name: String,
    pub spawns: u64,
    /// References forge can't take away from here (conditions, spells, script steps, tables
    /// without a key): while any stands, it can't be deleted.
    pub blockers: Vec<String>,
    /// References the red Confirm takes away ([`Fixes`]): a row that only points at it
    /// goes, a column naming it is cleared (a slot of several: the later ones move up).
    pub fixable: Vec<String>,
    pub fixes: Fixes,
    /// What goes with it: "translations (1 row)", "its 3 spawns".
    pub always: Vec<String>,
    /// Rows that go with it besides its own tables (its spawns and theirs).
    pub also: Vec<Item>,
    /// Worth knowing: "Quest X (12) will have no one starting it".
    pub notes: Vec<String>,
    pub lists: Vec<PlanList>,
    /// Quests deleted with it: it was their only objective (2026-12-06). Each is the
    /// quest's own plan; its fixes are merged into this plan's, its blockers block this one.
    pub quests: Vec<DeletePlan>,
}

impl DeletePlan {
    /// Lists kept because something else uses them (the alert after a delete).
    pub fn kept(&self) -> Vec<String> {
        self.lists
            .iter()
            .filter(|l| !l.shared_with.is_empty())
            .map(|l| format!("{}: also used by {}", l.title, l.shared_with.join(", ")))
            .collect()
    }
}

/// The rows the red Confirm changes or deletes, each row once: two fixes on one row (a
/// quest asking for an item and rewarding it) add up to one change.
#[derive(Clone, Debug, Default)]
pub struct Fixes {
    /// (table, the row as it is, what it becomes: `None` = deleted).
    rows: Vec<(String, Row, Option<Row>)>,
    /// Rows added (a weapon set whose key changed is the old row deleted and this one added).
    added: Vec<(String, Row)>,
}

impl Fixes {
    fn at(&mut self, table: &str, row: &Row) -> usize {
        match self.rows.iter().position(|(t, r, _)| t == table && r == row) {
            Some(i) => i,
            None => {
                self.rows.push((table.to_string(), row.clone(), Some(row.clone())));
                self.rows.len() - 1
            }
        }
    }
    /// `row` goes.
    pub fn delete(&mut self, table: &str, row: &Row) {
        let i = self.at(table, row);
        self.rows[i].2 = None;
    }
    /// `row` is changed by `f` (after the fixes already on it; nothing if it goes).
    pub fn change(&mut self, table: &str, row: &Row, f: impl FnOnce(&mut Row)) {
        let i = self.at(table, row);
        if let Some(r) = self.rows[i].2.as_mut() {
            f(r);
        }
    }
    /// `row` is added.
    pub fn add(&mut self, table: &str, row: Row) {
        self.added.push((table.to_string(), row));
    }
    /// Take in another plan's fixes (a quest deleted with the record): a row both change
    /// gets both changes; one either deletes goes.
    pub fn merge(&mut self, other: Fixes) {
        for (table, before, after) in other.rows {
            match after {
                None => self.delete(&table, &before),
                Some(after) => self.change(&table, &before, |r| {
                    for (c, v) in &after {
                        if before.iter().find(|(b, _)| b == c).map(|(_, bv)| bv) != Some(v) {
                            if let Some(slot) = r.iter_mut().find(|(rc, _)| rc == c) {
                                slot.1 = v.clone();
                            }
                        }
                    }
                }),
            }
        }
        self.added.extend(other.added);
    }
    /// The history items, leaving out rows `skip` already deletes.
    pub fn items(&self, skip: &HashSet<(String, String)>) -> Vec<Item> {
        let mut out: Vec<Item> = self
            .rows
            .iter()
            .filter(|(t, b, a)| a.as_ref() != Some(b) && !skip.contains(&(t.clone(), crate::changes::history::row_to_json(b))))
            .map(|(t, b, a)| Item { table: t.clone(), before: Some(b.clone()), after: a.clone() })
            .collect();
        out.extend(self.added.iter().map(|(t, r)| Item { table: t.clone(), before: None, after: Some(r.clone()) }));
        out
    }
}

/// Every row of `table` matching `cond` (none when the table or `column` isn't there).
pub(crate) fn rows_of(
    conn: &mut Conn,
    world: &str,
    table: &str,
    column: &str,
    cond: &str,
    params: Vec<Value>,
) -> Result<Vec<Row>, HistoryError> {
    if !crate::records::sql::has_column(conn, world, table, column)? {
        return Ok(Vec::new());
    }
    read_rows(conn, &format!("SELECT * FROM {}.{} WHERE {cond}", q(world), q(table)), params)
}

/// A column's value in a row.
pub(crate) fn cell<'a>(row: &'a Row, column: &str) -> Option<&'a Value> {
    row.iter().find(|(c, _)| c == column).map(|(_, v)| v)
}

/// A whole number from a cell (0 when it isn't one).
pub(crate) fn int(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Int(i)) => *i,
        Some(Value::UInt(u)) => *u as i64,
        Some(Value::Bytes(b)) => std::str::from_utf8(b).ok().and_then(|s| s.parse().ok()).unwrap_or(0),
        _ => 0,
    }
}

/// The empty value of a cell's type: 0, 0.0, "" (NULL stays NULL).
fn empty_like(v: &Value) -> Value {
    match v {
        Value::Int(_) => Value::Int(0),
        Value::UInt(_) => Value::UInt(0),
        Value::Float(_) => Value::Float(0.0),
        Value::Double(_) => Value::Double(0.0),
        Value::Bytes(_) => Value::Bytes(Vec::new()),
        other => other.clone(),
    }
}

/// Sets `column` to its empty value.
pub(crate) fn clear(row: &mut Row, column: &str) {
    if let Some((_, v)) = row.iter_mut().find(|(c, _)| c == column) {
        *v = empty_like(v);
    }
}

/// Takes slot `k` (1-based, of `n`) out of numbered columns (`name(family, slot)` each), the
/// later slots moving up and the last emptied: a quest objective, a spell list's spell.
pub(crate) fn drop_slot(row: &mut Row, families: &[&str], name: impl Fn(&str, usize) -> String, n: usize, k: usize) {
    for fam in families {
        for j in k..n {
            let next = cell(row, &name(fam, j + 1)).cloned();
            if let (Some(v), Some((_, at))) = (next, row.iter_mut().find(|(c, _)| *c == name(fam, j))) {
                *at = v;
            }
        }
        clear(row, &name(fam, n));
    }
}

/// A quest's objective slots (`ReqCreatureOrGOId` 1–4 and what goes with each).
pub(crate) const OBJECTIVE_SLOT: &[&str] = &["ReqCreatureOrGOId", "ReqCreatureOrGOCount", "ReqSpellCast", "ObjectiveText"];
/// A spell list's slots (1–8).
pub(crate) const SPELL_SLOT: &[&str] = &[
    "spellId", "probability", "castTarget", "targetParam1", "targetParam2", "castFlags",
    "delayInitialMin", "delayInitialMax", "delayRepeatMin", "delayRepeatMax", "scriptId",
];

/// Quests with an objective on `id` (a creature's entry, or −entry for an object): each such
/// slot taken out, the later ones moving up. Returns the lines naming them.
/// Whether a quest row still asks for anything: a kill / use or collect objective, a
/// reputation goal, money to pay, or an explore area (`areatrigger_involvedrelation`).
fn has_objective(conn: &mut Conn, world: &str, row: &Row) -> Result<bool, HistoryError> {
    let any = |base: &str| (1..=4).any(|k| int(cell(row, &format!("{base}{k}"))) != 0);
    if any("ReqCreatureOrGOId") || any("ReqItemId") || int(cell(row, "RepObjectiveFaction")) != 0 || int(cell(row, "RewOrReqMoney")) < 0 {
        return Ok(true);
    }
    Ok(count(conn, world, "areatrigger_involvedrelation", "quest", int(cell(row, "entry")) as u32)? > 0)
}

/// Quests the fixes leave with no objective at all (judged on the row the server uses, the
/// newest at or below `patch`): they are deleted with the record, each by its own plan. The
/// objective's line says so; the quest's blockers block the delete.
pub(crate) fn delete_emptied_quests(conn: &mut Conn, world: &str, patch: u32, p: &mut DeletePlan) -> Result<(), HistoryError> {
    let mut emptied: Vec<u32> = Vec::new();
    let changed: Vec<(Row, Row)> =
        p.fixes.rows.iter().filter(|(t, _, _)| t == "quest_template").filter_map(|(_, b, a)| a.clone().map(|a| (b.clone(), a))).collect();
    for (before, after) in changed {
        let quest = int(cell(&before, "entry")) as u32;
        if emptied.contains(&quest) {
            continue;
        }
        let used: Option<Option<i64>> = conn.exec_first(
            format!("SELECT MAX(`patch`) FROM {}.`quest_template` WHERE `entry` = ? AND `patch` <= ?", q(world)),
            (quest, patch),
        )?;
        if used.flatten() != Some(int(cell(&before, "patch"))) {
            continue;
        }
        if has_objective(conn, world, &before)? && !has_objective(conn, world, &after)? {
            emptied.push(quest);
        }
    }
    for quest in emptied {
        let mut sub = crate::records::quests::delete::plan(conn, world, None, patch, quest)?;
        let what = format!("({quest}): this objective will be removed.");
        for line in p.fixable.iter_mut().filter(|l| l.ends_with(&what)) {
            *line = format!("{}({quest}): it's the quest's only objective, so the quest is deleted too.", &line[..line.len() - what.len()]);
        }
        for b in &sub.blockers {
            p.blockers.push(format!("Quest {} ({quest}) would go with it (its only objective), but: {b}", sub.name));
        }
        p.fixes.merge(std::mem::take(&mut sub.fixes));
        p.quests.push(sub);
    }
    Ok(())
}

pub(crate) fn fix_objectives(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    id: i64,
    fixes: &mut Fixes,
    objective: &str,
) -> Result<Vec<String>, HistoryError> {
    let cols = (1..=4).map(|k| format!("`ReqCreatureOrGOId{k}`")).collect::<Vec<_>>().join(", ");
    let rows = rows_of(conn, world, "quest_template", "ReqCreatureOrGOId4", &format!("? IN ({cols}) ORDER BY `entry`, `patch`"), vec![Value::from(id)])?;
    let mut lines = Vec::new();
    for row in rows {
        let quest = int(cell(&row, "entry")) as u32;
        fixes.change("quest_template", &row, |r| {
            // From the last, so earlier slots keep their numbers while later ones move.
            for k in (1..=4).rev() {
                if int(cell(r, &format!("ReqCreatureOrGOId{k}"))) == id {
                    drop_slot(r, OBJECTIVE_SLOT, |f, j| format!("{f}{j}"), 4, k);
                }
            }
        });
        // A slot with a spell to cast on it is a "Spell cast" objective.
        let spell = (1..=4).any(|k| int(cell(&row, &format!("ReqCreatureOrGOId{k}"))) == id && int(cell(&row, &format!("ReqSpellCast{k}"))) != 0);
        let title = quest_title(conn, world, patch, quest)?;
        let line = format!("{} objective for Quest {title} ({quest}): this objective will be removed.", if spell { "Spell cast" } else { objective });
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    Ok(lines)
}

/// Spell lists casting at `id` (`castTarget` one of `targets`, `targetParam1` = it): each such
/// spell taken out, the later ones moving up. `keep` = lists not counted (its own). Returns the
/// lines.
pub(crate) fn fix_spell_lists(
    conn: &mut Conn,
    world: &str,
    id: u32,
    targets: &[i64],
    keep: &[u32],
    fixes: &mut Fixes,
) -> Result<Vec<String>, HistoryError> {
    let list = targets.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(", ");
    let cond = (1..=8)
        .map(|k| format!("(`castTarget_{k}` IN ({list}) AND `targetParam1_{k}` = ?)"))
        .collect::<Vec<_>>()
        .join(" OR ");
    let rows = rows_of(conn, world, "creature_spells", "targetParam1_8", &format!("({cond}) ORDER BY `entry`"), vec![Value::from(id); 8])?;
    let mut lines = Vec::new();
    for row in rows {
        let entry = int(cell(&row, "entry")) as u32;
        if keep.contains(&entry) {
            continue;
        }
        fixes.change("creature_spells", &row, |r| {
            for k in (1..=8).rev() {
                let t = int(cell(r, &format!("castTarget_{k}")));
                if targets.contains(&t) && int(cell(r, &format!("targetParam1_{k}"))) == i64::from(id) {
                    drop_slot(r, SPELL_SLOT, |f, j| format!("{f}_{j}"), 8, k);
                }
            }
        });
        let name = match cell(&row, "name") {
            Some(Value::Bytes(b)) if !b.is_empty() => format!(" ({})", String::from_utf8_lossy(b)),
            _ => String::new(),
        };
        lines.push(format!("Spell list {entry}{name} casts at it: this spell will be removed from the list."));
    }
    Ok(lines)
}

/// Rows of `table` matching `cond` go; the line says so (with the count) when there are any.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fix_rows(
    conn: &mut Conn,
    world: &str,
    table: &str,
    column: &str,
    cond: &str,
    params: Vec<Value>,
    what: &str,
    fixes: &mut Fixes,
) -> Result<Option<String>, HistoryError> {
    let rows = rows_of(conn, world, table, column, cond, params)?;
    for r in &rows {
        fixes.delete(table, r);
    }
    let n = rows.len();
    Ok((n > 0).then(|| format!("{what} ({n} {table} row{}): {} will be deleted.", if n == 1 { "" } else { "s" }, if n == 1 { "this row" } else { "these rows" })))
}

pub(crate) fn count(conn: &mut Conn, world: &str, table: &str, column: &str, id: u32) -> Result<u64, HistoryError> {
    if !crate::records::sql::has_column(conn, world, table, column)? {
        return Ok(0);
    }
    let n: Option<u64> = conn.exec_first(
        format!("SELECT COUNT(*) FROM {}.{} WHERE {} = ?", q(world), q(table), q(column)),
        (id,),
    )?;
    Ok(n.unwrap_or(0))
}

/// The title a quest goes by (its newest row ≤ `patch`, else any).
pub(crate) fn quest_title(conn: &mut Conn, world: &str, patch: u32, id: u32) -> Result<String, HistoryError> {
    crate::records::sql::template_name(conn, world, patch, "quest_template", "Title", id)
}

/// The script tables (`*_scripts`) in `world`.
pub(crate) fn script_tables(conn: &mut Conn, world: &str) -> Result<Vec<String>, HistoryError> {
    Ok(conn.exec(
        "SELECT `table_name` FROM information_schema.tables \
         WHERE `table_schema` = ? AND `table_name` LIKE '%\\_scripts' ORDER BY `table_name`",
        (world,),
    )?)
}

/// Script steps naming a list: a gossip menu (84) or a spell list (55, datalong1–4).
pub(crate) fn scripts_naming_list(
    conn: &mut Conn,
    world: &str,
    kind: &ListKind,
    id: u32,
) -> Result<Vec<String>, HistoryError> {
    let cond = match kind.key {
        k if k == lists::GOSSIP.key => "`command` = 84 AND `datalong` = ?",
        k if k == lists::SPELLS.key => {
            "`command` = 55 AND ? IN (`datalong`, `datalong2`, `datalong3`, `datalong4`)"
        }
        _ => return Ok(Vec::new()),
    };
    let mut out = Vec::new();
    for t in script_tables(conn, world)? {
        if !crate::records::sql::has_column(conn, world, &t, "datalong4")? {
            continue;
        }
        let ids: Vec<u32> = conn.exec(
            format!("SELECT DISTINCT `id` FROM {}.{} WHERE {cond} ORDER BY `id`", q(world), q(&t)),
            (id,),
        )?;
        out.extend(ids.into_iter().map(|i| format!("a script step ({t} {i})")));
    }
    Ok(out)
}

/// "Quest X (12) will have no one starting it": the quests `entry` starts or ends (its own
/// relation table, then the other kind's: creature and gameobject) that nothing else would.
pub(crate) fn quest_notes(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    entry: u32,
    tables: [(&str, &str, &str); 2],
) -> Result<Vec<String>, HistoryError> {
    let mut out = Vec::new();
    for (table, other, verb) in tables {
        if !crate::records::sql::has_column(conn, world, table, "quest")? {
            continue;
        }
        let quests: Vec<u32> = conn.exec(
            format!("SELECT DISTINCT `quest` FROM {}.{} WHERE `id` = ? ORDER BY `quest`", q(world), q(table)),
            (entry,),
        )?;
        for quest in quests {
            let mine: Option<u64> = conn.exec_first(
                format!("SELECT COUNT(*) FROM {}.{} WHERE `quest` = ? AND `id` <> ?", q(world), q(table)),
                (quest, entry),
            )?;
            let theirs: u64 = if crate::records::sql::has_column(conn, world, other, "quest")? {
                let n: Option<u64> = conn.exec_first(
                    format!("SELECT COUNT(*) FROM {}.{} WHERE `quest` = ?", q(world), q(other)),
                    (quest,),
                )?;
                n.unwrap_or(0)
            } else {
                0
            };
            if mine.unwrap_or(0) + theirs == 0 {
                let title = quest_title(conn, world, patch, quest)?;
                out.push(format!("Quest {title} ({quest}) will have no one {verb} it."));
            }
        }
    }
    Ok(out)
}

/// Its spawns go with it (2026-12-06), each with what hangs off it (addon, waypoints,
/// formations, pools, events): counted in `always`, the rows in `also`.
pub(crate) fn spawns_go(
    conn: &mut Conn,
    world: &str,
    kind: crate::records::spawns::SpawnKind,
    table: &str,
    entry: u32,
    p: &mut DeletePlan,
) -> Result<(), HistoryError> {
    p.spawns = count(conn, world, table, "id", entry)?;
    if p.spawns == 0 {
        return Ok(());
    }
    let guids: Vec<u32> = conn.exec(format!("SELECT `guid` FROM {}.{} WHERE `id` = ?", q(world), q(table)), (entry,))?;
    p.also = crate::records::spawns::delete_spawns(conn, world, kind, &guids)?;
    let n = p.spawns;
    p.always.insert(
        0,
        format!(
            "its {n} spawn{} in the world, with their own rows ({} rows in all)",
            if n == 1 { "" } else { "s" },
            p.also.len()
        ),
    );
    Ok(())
}

/// The items that delete `plan`'s record: every `owned` table's rows keyed to its entry, the
/// rows of each list only it uses, its spawns (`also`) and, with `fix`, what "Delete those
/// too" takes away. Refused while a blocker stands.
pub(crate) fn delete_items(
    conn: &mut Conn,
    world: &str,
    plan: &DeletePlan,
    owned: &[(&str, &str, &str)],
    fix: bool,
) -> Result<Vec<Item>, HistoryError> {
    if let Some(b) = plan.blockers.first() {
        return Err(HistoryError::Other(format!("can't delete it: {b}")));
    }
    if let (false, Some(b)) = (fix, plan.fixable.first()) {
        return Err(HistoryError::Other(format!("can't delete it while this stands: {b}")));
    }
    let mut parts: Vec<(&str, &str, u32)> = owned.iter().map(|&(t, c, _)| (t, c, plan.entry)).collect();
    for l in plan.lists.iter().filter(|l| l.shared_with.is_empty()) {
        for (t, c) in lists::owned_parts(l.kind) {
            parts.push((t, c, l.id));
        }
    }
    let mut items = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for it in &plan.also {
        if let Some(b) = &it.before {
            if seen.insert((it.table.clone(), crate::changes::history::row_to_json(b))) {
                items.push(it.clone());
            }
        }
    }
    for (table, column, id) in parts {
        if !crate::records::sql::has_column(conn, world, table, column)? {
            continue;
        }
        let rows = read_rows(
            conn,
            &format!("SELECT * FROM {}.{} WHERE {} = ?", q(world), q(table), q(column)),
            vec![Value::from(id)],
        )?;
        for row in rows {
            if seen.insert((table.to_string(), crate::changes::history::row_to_json(&row))) {
                items.push(Item {
                    table: table.to_string(),
                    before: Some(row),
                    after: None,
                });
            }
        }
    }
    // Quests going with it (their only objective): their own rows (their fixes are in ours).
    if fix {
        for sub in &plan.quests {
            for it in crate::records::quests::delete::items(conn, world, sub, true)? {
                let key = it.before.as_ref().map(|b| (it.table.clone(), crate::changes::history::row_to_json(b)));
                if key.as_ref().is_some_and(|k| seen.contains(k)) {
                    continue;
                }
                if let (Some(k), None) = (key, &it.after) {
                    seen.insert(k);
                }
                items.push(it);
            }
        }
    }
    if fix {
        items.extend(plan.fixes.items(&seen));
    }
    Ok(items)
}

#[cfg(test)]
mod fix_tests {
    use super::*;

    fn row(pairs: &[(&str, i64)]) -> Row {
        pairs.iter().map(|(c, v)| (c.to_string(), Value::Int(*v))).collect()
    }

    /// A row two plans change gets both changes; one either deletes goes.
    #[test]
    fn merged_fixes_add_up() {
        let a = row(&[("entry", 1), ("NextQuestId", 5), ("ReqCreatureOrGOId1", 6)]);
        let b = row(&[("entry", 2)]);
        let mut mine = Fixes::default();
        mine.change("quest_template", &a, |r| clear(r, "ReqCreatureOrGOId1"));
        let mut theirs = Fixes::default();
        theirs.change("quest_template", &a, |r| clear(r, "NextQuestId"));
        theirs.delete("quest_template", &b);
        mine.merge(theirs);
        let items = mine.items(&HashSet::new());
        assert_eq!(items.len(), 2);
        let changed = items.iter().find(|i| i.after.is_some()).unwrap().after.clone().unwrap();
        assert_eq!(int(cell(&changed, "NextQuestId")), 0);
        assert_eq!(int(cell(&changed, "ReqCreatureOrGOId1")), 0);
        assert!(items.iter().any(|i| i.after.is_none() && i.before.as_ref() == Some(&b)));
    }
}
