//! Conditions (the `conditions` table): one check each (a type with up to four values and two
//! flags), named by id from loot and vendor rows, gossip, AI events, script steps, quests,
//! area triggers, gameobject settings and other conditions. The table refuses two identical
//! rows, so a condition is meant to be shared: one row per distinct check.
//!
//! `types.rs` is what each type checks; this file reads one ([`load`]), finds everything that
//! names it ([`NamedBy`], read for every condition at once), saves it (for all, as a copy just for the row it was opened from, or
//! by pointing that row at an identical one: [`SaveHow`]), makes one ([`new_condition`]) and deletes one nothing names
//! ([`plan_delete`]).

pub mod types;

use std::collections::HashMap;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, read_rows, History, HistoryError, Item, Row};
use crate::records::delete::DeletePlan;
use crate::records::lists::{self, ListKind, User as ListUser};
use crate::records::record::{self, Record};
use crate::records::scripts::{self, Key, User};

pub const TABLE: &str = "conditions";
/// The values that make a condition what it is (two rows alike in these can't both be).
const CHECK: [&str; 6] = ["type", "value1", "value2", "value3", "value4", "flags"];

/// A condition as read: its row, and everything that names it.
pub struct ConditionRecord {
    pub id: u32,
    pub record: Record,
    pub users: Vec<User>,
}

/// Every condition, for the list and the page's words: id, type, values 1–4, flags.
pub type Summary = [i64; 7];

/// What the ✚ New condition wizard asks for: the type, its values and flags.
pub struct NewCondition {
    pub check: [i64; 6],
}

/// The row a condition was opened from (its ✏ beside a field): "Just for" saves a copy and
/// points this row's column at it.
pub struct From {
    pub table: String,
    /// The row as the page has it (a table without a key is found by every column).
    pub row: Row,
    pub column: String,
}

/// How a save goes: the condition changed for everything naming it, a copy for one row, or
/// (when another condition checks exactly what it was changed to) that row pointed at the
/// other one, this one left as it is.
pub enum SaveHow {
    All,
    JustFor(From),
    Use(From, u32),
}

/// Every condition, by id.
pub fn index(conn: &mut Conn, world: &str) -> Result<Vec<Summary>, HistoryError> {
    let rows: Vec<(u32, i64, i64, i64, i64, i64, i64)> = conn.query(format!(
        "SELECT `condition_entry`, `type`, `value1`, `value2`, `value3`, `value4`, `flags` FROM {}.{} ORDER BY `condition_entry`",
        q(world),
        q(TABLE)
    ))?;
    Ok(rows.into_iter().map(|(id, t, a, b, c, d, f)| [i64::from(id), t, a, b, c, d, f]).collect())
}

/// The next free id.
pub fn next_id(conn: &mut Conn, world: &str) -> Result<u32, HistoryError> {
    crate::records::sql::next_id(conn, world, TABLE, "condition_entry")
}

/// Read condition `id` (`named`: what names every condition, [`NamedBy::read`]).
pub fn load(conn: &mut Conn, world: &str, named: &NamedBy, id: u32) -> Result<ConditionRecord, HistoryError> {
    let record = record::load(conn, world, &[(TABLE, "condition_entry", Value::from(id))])?;
    if record.rows(TABLE).is_empty() {
        return Err(HistoryError::Other(format!("there is no condition {id}")));
    }
    Ok(ConditionRecord { id, users: named.of(id), record })
}

// ── Who names it ──────────────────────────────────────────────────────────────────────────

/// Whose a row naming a condition is, so the line can say it and ✏ open it.
#[derive(Clone, Copy)]
enum Owner {
    /// A list (by its id column): named by its users (creatures, objects, items).
    List(&'static ListKind),
    /// A creature, by entry.
    Creature,
    /// A quest, by entry.
    Quest,
    /// A gameobject, by entry.
    Object,
    /// Only named: no editor opens it.
    Note,
}

/// A column naming a condition: its table and column, the column saying whose the row is,
/// what the row is ("Kill loot"), whose it is, and a column worth naming in the line (an
/// item).
struct Source {
    table: &'static str,
    column: &'static str,
    by: &'static str,
    what: &'static str,
    owner: Owner,
    detail: Option<&'static str>,
}

const fn src(table: &'static str, column: &'static str, by: &'static str, what: &'static str, owner: Owner, detail: Option<&'static str>) -> Source {
    Source { table, column, by, what, owner, detail }
}

/// Every column outside scripts, conditions and gameobject settings that names a condition.
fn sources() -> [Source; 18] {
    use Owner::*;
    [
        src("creature_loot_template", "condition_id", "entry", "Kill loot", List(&lists::LOOT), Some("item")),
        src("pickpocketing_loot_template", "condition_id", "entry", "Pickpocket loot", List(&lists::PICKPOCKET), Some("item")),
        src("skinning_loot_template", "condition_id", "entry", "Skinning loot", List(&lists::SKINNING), Some("item")),
        src("gameobject_loot_template", "condition_id", "entry", "Object loot", List(&lists::GO_LOOT), Some("item")),
        src("item_loot_template", "condition_id", "entry", "Contents", List(&lists::ITEM_LOOT), Some("item")),
        src("disenchant_loot_template", "condition_id", "entry", "Disenchants into", List(&lists::DISENCHANT), Some("item")),
        src("reference_loot_template", "condition_id", "entry", "Shared drop list", Note, Some("item")),
        src("fishing_loot_template", "condition_id", "entry", "Fishing loot of area", Note, Some("item")),
        src("mail_loot_template", "condition_id", "entry", "Mail loot", Note, Some("item")),
        src("npc_vendor", "condition_id", "entry", "Sells", Creature, Some("item")),
        src("npc_vendor_template", "condition_id", "entry", "Shared vendor list", List(&lists::VENDOR_TEMPLATE), Some("item")),
        src("gossip_menu", "condition_id", "entry", "Gossip greeting", List(&lists::GOSSIP), None),
        src("gossip_menu_option", "condition_id", "menu_id", "Gossip option", List(&lists::GOSSIP), None),
        src("creature_ai_events", "condition_id", "creature_id", "AI event", Creature, None),
        src("quest_template", "RequiredCondition", "entry", "Needed to take it", Quest, None),
        src("areatrigger_teleport", "required_condition", "id", "Area trigger teleport", Note, None),
        src("areatrigger_template", "condition_id", "id", "Area trigger", Note, None),
        src("spell_script_target", "conditionId", "entry", "Spell script target of spell", Note, None),
    ]
}

/// Everything that names a condition, for every condition at once: read in one go (a few
/// dozen queries, whatever the number of conditions or of things naming them) and kept until
/// something changes, so opening a condition costs nothing.
#[derive(Default)]
pub struct NamedBy {
    by: HashMap<u32, Vec<User>>,
}

impl NamedBy {
    /// What names `id`: loot, vendors, gossip, AI events, quests, area triggers, script steps
    /// (their Only if, and command values naming one), the conditions combining it, and
    /// gameobject settings; each thing once.
    pub fn of(&self, id: u32) -> Vec<User> {
        self.by.get(&id).cloned().unwrap_or_default()
    }

    /// Read what names every condition.
    pub fn read(conn: &mut Conn, world: &str, patch: u32) -> Result<NamedBy, HistoryError> {
        let mut out = NamedBy::default();
        let mut names = Owners::new(patch);
        for s in sources() {
            if !crate::records::sql::has_column(conn, world, s.table, s.column)? {
                continue;
            }
            let detail = s.detail.map_or("0".to_string(), |d| format!("`{d}`"));
            let rows: Vec<(u32, u32, u32)> = conn.query(format!(
                "SELECT DISTINCT `{}`, `{}`, {detail} FROM {}.{} WHERE `{}` > 0 ORDER BY 2, 3",
                s.column,
                s.by,
                q(world),
                q(s.table),
                s.column
            ))?;
            for (cond, by, item) in rows {
                let what = if s.detail.is_some() { format!("{} (item {item})", s.what) } else { s.what.to_string() };
                for u in names.of(conn, world, s.owner, by, &what)? {
                    out.add(cond, u);
                }
            }
        }
        for t in scripts::present_tables(conn, world)? {
            let Some(table) = scripts::table(t) else { continue };
            let mut steps: Vec<(u32, u32, Option<String>)> = conn.query(format!(
                "SELECT `condition_id`, `id`, MIN(`comments`) FROM {}.{} WHERE `condition_id` > 0 GROUP BY `condition_id`, `id` ORDER BY `id`",
                q(world),
                q(t)
            ))?;
            for (command, column) in scripts::commands::condition_values() {
                steps.extend(conn.exec::<(u32, u32, Option<String>), _, _>(
                    format!(
                        "SELECT `{column}`, `id`, MIN(`comments`) FROM {}.{} WHERE `command` = ? AND `{column}` > 0 GROUP BY `{column}`, `id`",
                        q(world),
                        q(t)
                    ),
                    (command,),
                )?);
            }
            for (cond, sid, note) in steps {
                let note = note.filter(|n| !n.is_empty()).map(|n| format!(": {n}")).unwrap_or_default();
                out.add(cond, User { kind: "script".into(), id: Key { table, id: sid }.pack(), text: format!("A step checks it: {} {sid}{note}", table.title) });
            }
        }
        for (kind, column) in types::condition_values() {
            let combining: Vec<(u32, u32)> = conn.exec(
                format!("SELECT `{column}`, `condition_entry` FROM {}.{} WHERE `type` = ? AND `{column}` > 0 ORDER BY 2", q(world), q(TABLE)),
                (kind,),
            )?;
            for (cond, c) in combining {
                out.add(cond, User { kind: "condition".into(), id: c, text: format!("Part of condition {c}") });
            }
        }
        if crate::records::sql::has_column(conn, world, "gameobject_template", "type")? {
            for (kind, data) in object_settings() {
                let objects: Vec<(u32, u32)> = conn.exec(
                    format!("SELECT DISTINCT `data{data}`, `entry` FROM {}.`gameobject_template` WHERE `type` = ? AND `data{data}` > 0 ORDER BY 2", q(world)),
                    (kind,),
                )?;
                for (cond, e) in objects {
                    for u in names.of(conn, world, Owner::Object, e, "Object setting")? {
                        out.add(cond, u);
                    }
                }
            }
        }
        Ok(out)
    }

    /// `u` names `cond`, unless that line is there already.
    fn add(&mut self, cond: u32, u: User) {
        let list = self.by.entry(cond).or_default();
        if !list.iter().any(|x| x.kind == u.kind && x.id == u.id && x.text == u.text) {
            list.push(u);
        }
    }
}

/// Whose rows are, as user lines, each kind of owner read once (every list of a kind's users,
/// every creature's, quest's or object's name) however many rows name a condition.
struct Owners {
    patch: u32,
    lists: HashMap<&'static str, HashMap<u32, Vec<ListUser>>>,
    names: HashMap<&'static str, HashMap<u32, String>>,
}

impl Owners {
    fn new(patch: u32) -> Owners {
        Owners { patch, lists: HashMap::new(), names: HashMap::new() }
    }

    /// The name of `entry` in `table` (its `column`), every one read the first time.
    fn name(&mut self, conn: &mut Conn, world: &str, table: &'static str, column: &str, entry: u32) -> Result<String, HistoryError> {
        if !self.names.contains_key(table) {
            let all = crate::records::sql::template_names(conn, world, self.patch, table, column)?;
            self.names.insert(table, all);
        }
        Ok(self.names[table].get(&entry).cloned().unwrap_or_default())
    }

    /// Whose a row is, as user lines: a list's users (or the list, named, when nothing uses
    /// it), a creature, a quest, an object, or a plain line.
    fn of(&mut self, conn: &mut Conn, world: &str, owner: Owner, by: u32, what: &str) -> Result<Vec<User>, HistoryError> {
        let named = |kind: &str, id: u32, name: &str| User { kind: kind.into(), id, text: format!("{what}: {name} ({id})") };
        Ok(match owner {
            Owner::List(kind) => {
                if !self.lists.contains_key(kind.key) {
                    let all = lists::users_by_list(conn, world, self.patch, kind)?;
                    self.lists.insert(kind.key, all);
                }
                let who: Vec<User> = self.lists[kind.key]
                    .get(&by)
                    .into_iter()
                    .flatten()
                    .filter_map(|u| match u {
                        ListUser::Creature(e, n) => Some(named("creature", *e, n)),
                        ListUser::Object(e, n) => Some(named("object", *e, n)),
                        ListUser::Item(e, n) => Some(named("item", *e, n)),
                        ListUser::List(..) => None,
                    })
                    .collect();
                if who.is_empty() {
                    vec![note(format!("{what}: {} {by}", kind.title))]
                } else {
                    who
                }
            }
            Owner::Creature => vec![named("creature", by, &self.name(conn, world, "creature_template", "name", by)?)],
            Owner::Quest => vec![named("quest", by, &self.name(conn, world, "quest_template", "Title", by)?)],
            Owner::Object => vec![named("object", by, &self.name(conn, world, "gameobject_template", "name", by)?)],
            Owner::Note => vec![note(format!("{what} {by}"))],
        })
    }
}

/// A user the page only names (nothing to open).
fn note(text: String) -> User {
    User { kind: "note".into(), id: 0, text }
}

/// The gameobject settings that name a condition: (type, data column number).
fn object_settings() -> Vec<(i64, usize)> {
    use crate::records::gameobjects::types::{fields, K};
    (0..=40).flat_map(|t| fields(t).iter().filter(|f| matches!(f.kind, K::Condition)).map(move |f| (t, f.data))).collect()
}

// ── Saving ────────────────────────────────────────────────────────────────────────────────

/// Its check: type, values and flags.
fn check_of(r: &Row) -> [i64; 6] {
    CHECK.map(|c| record::int(r, c))
}

/// Another condition checking exactly `check` (the table refuses two such rows).
fn same_as(conn: &mut Conn, world: &str, check: [i64; 6], not: u32) -> Result<Option<u32>, HistoryError> {
    let wh = CHECK.iter().map(|c| format!("`{c}` = ?")).collect::<Vec<_>>().join(" AND ");
    let mut params: Vec<Value> = check.iter().map(|v| Value::from(*v)).collect();
    params.push(Value::from(not));
    Ok(conn.exec_first(format!("SELECT `condition_entry` FROM {}.{} WHERE {wh} AND `condition_entry` <> ?", q(world), q(TABLE)), params)?)
}

/// Refused when another condition checks exactly this already.
fn unique(conn: &mut Conn, world: &str, check: [i64; 6], not: u32) -> Result<(), HistoryError> {
    match same_as(conn, world, check, not)? {
        Some(other) => Err(HistoryError::Other(format!("condition {other} already checks exactly this: use it instead"))),
        None => Ok(()),
    }
}

/// The items that save `after` over `before`, as `how` says. Returns them and the condition
/// to open afterwards (the copy, for Just for; the other, for Use).
pub fn save_items(h: &mut History, conn: &mut Conn, id: u32, before: &Record, after: &Record, how: &SaveHow) -> Result<(Vec<Item>, u32), HistoryError> {
    let world = h.world().to_string();
    let row = after.rows(TABLE).first().cloned().ok_or_else(|| HistoryError::Other("the condition has no row".into()))?;
    if record::int(&row, "condition_entry") != i64::from(id) {
        return Err(HistoryError::Other(format!("the row of condition {id} names another condition")));
    }
    match how {
        SaveHow::All => {
            unique(conn, &world, check_of(&row), id)?;
            Ok((record::diff_record(h, conn, before, after)?, id))
        }
        SaveHow::JustFor(from) => {
            unique(conn, &world, check_of(&row), 0)?;
            let copy = next_id(conn, &world)?;
            let mut new = row;
            record::set_int(&mut new, "condition_entry", i64::from(copy));
            let mut items = vec![Item { table: TABLE.into(), before: None, after: Some(new) }];
            items.extend(repoint(h, conn, &world, from, id, copy)?);
            Ok((items, copy))
        }
        SaveHow::Use(from, other) => {
            if same_as(conn, &world, check_of(&row), id)? != Some(*other) {
                return Err(HistoryError::Other(format!("condition {other} doesn't check exactly this")));
            }
            Ok((repoint(h, conn, &world, from, id, *other)?, *other))
        }
    }
}

/// `from`'s row, read again, with its column moved from condition `old` to `new`.
fn repoint(h: &mut History, conn: &mut Conn, world: &str, from: &From, old: u32, new: u32) -> Result<Vec<Item>, HistoryError> {
    let pk = h.key_columns(conn, &from.table)?;
    // A keyed row is found by its key; a row of a table without one by every column.
    let by: Vec<&(String, Value)> = if pk.is_empty() { from.row.iter().collect() } else { from.row.iter().filter(|(c, _)| pk.contains(c)).collect() };
    let wh = by.iter().map(|(c, _)| format!("`{c}` <=> ?")).collect::<Vec<_>>().join(" AND ");
    let rows = read_rows(conn, &format!("SELECT * FROM {}.{} WHERE {wh} LIMIT 1", q(world), q(&from.table)), by.iter().map(|(_, v)| v.clone()).collect())?;
    let Some(row) = rows.into_iter().next() else {
        return Err(HistoryError::Other(format!("the {} row it was opened from isn't there any more", from.table)));
    };
    if record::int(&row, &from.column) != i64::from(old) {
        return Err(HistoryError::Other(format!("that {} row no longer names condition {old}", from.table)));
    }
    let mut after = row.clone();
    record::set_int(&mut after, &from.column, i64::from(new));
    Ok(record::diff(&from.table, &pk, &[row], &[after]))
}

/// A new condition: the next free id and its check (refused when another checks exactly it).
pub fn new_condition(conn: &mut Conn, world: &str, h: &mut History, new: &NewCondition) -> Result<(u32, Vec<Item>), HistoryError> {
    unique(conn, world, new.check, 0)?;
    let id = next_id(conn, world)?;
    let mut row = crate::records::sql::default_row(conn, world, TABLE)?;
    record::set_int(&mut row, "condition_entry", i64::from(id));
    for (c, v) in CHECK.iter().zip(new.check) {
        record::set_int(&mut row, c, v);
    }
    let mut after = Record::default();
    after.rows_mut(TABLE).push(row);
    Ok((id, record::diff_record(h, conn, &Record::default(), &after)?))
}

// ── Deleting ──────────────────────────────────────────────────────────────────────────────

/// What deleting condition `id` would do: its row goes; while anything names it, it can't.
pub fn plan_delete(conn: &mut Conn, world: &str, named: &NamedBy, id: u32) -> Result<DeletePlan, HistoryError> {
    let read = load(conn, world, named, id)?;
    Ok(DeletePlan {
        entry: id,
        name: format!("condition {id}"),
        blockers: read.users.iter().map(|u| format!("{}.", u.text)).collect(),
        always: vec!["its row (1 row)".to_string()],
        ..Default::default()
    })
}

/// The items that delete condition `id`.
pub fn delete_items(h: &mut History, conn: &mut Conn, world: &str, named: &NamedBy, id: u32) -> Result<Vec<Item>, HistoryError> {
    let read = load(conn, world, named, id)?;
    let mut gone = read.record.clone();
    gone.rows_mut(TABLE).clear();
    record::diff_record(h, conn, &read.record, &gone)
}

#[cfg(test)]
mod real_tests {
    /// Read only: who names a few conditions of a real world database (an AI events' one,
    /// gossip options' one, one an "Any of" combines). `cargo test --release
    /// what_names_real_conditions -- --ignored --nocapture` with
    /// `FORGE_REAL_DB=<user>:<password>@<host>:<port>/<world>`.
    #[test]
    #[ignore]
    fn what_names_real_conditions() {
        let Some((mut conn, world)) = crate::testing::real_db() else { return };
        let all = super::index(&mut conn, &world).unwrap();
        assert!(all.len() > 1000, "{} conditions", all.len());
        let t = std::time::Instant::now();
        let named = super::NamedBy::read(&mut conn, &world, 10).unwrap();
        println!("what names every condition, read in {:?}", t.elapsed());
        for id in [3, 460, 4025] {
            let read = super::load(&mut conn, &world, &named, id).unwrap();
            println!("condition {id}: {} users", read.users.len());
            for u in read.users.iter().take(8) {
                println!("  {} {} {}", u.kind, u.id, u.text);
            }
        }
        let users = named.of(4025);
        assert!(users.iter().any(|u| u.kind == "condition" && u.id == 4215), "{:?}", users.iter().map(|u| &u.text).collect::<Vec<_>>());
    }
}
