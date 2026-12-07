//! Deleting a gameobject (its template), from the gameobject editor. The creature delete's
//! rules ([`crate::records::creatures::delete`]), for objects:
//! - nothing may point at it afterwards: the rows keyed to its entry go (template rows,
//!   translations, quest starter/ender links, its entry pool), its spawns go with their own
//!   rows, and so do its loot table and gossip menu, but never one anything else uses (kept
//!   and named);
//! - the red Confirm clears another object's linked trap, takes a quest's
//!   "use object" objective and a spell list's spell at it out (later ones move up), and
//!   deletes a transport's and a spell script target's row;
//! - a script step summoning or targeting it, a condition and a spell summoning it
//!   (`spell_template`, the server's copy of the spells) only block (Cancel);
//! - the event scripts and page text its settings name stay (spells share event ids, and those
//!   tables have no key the history can undo by).
//!
//! One history entry, so one undo puts everything back.

use std::collections::HashSet;
use std::path::Path;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::records::delete::{
    cell, clear, count, delete_items, fix_objectives, fix_rows, fix_spell_lists, int, quest_notes, rows_of,
    script_tables, spawns_go, DeletePlan, PlanList,
};
use crate::records::gameobjects::types::{self as go_types, K};
use crate::changes::history::{q, HistoryError, Item};
use crate::records::lists::Owner;
use crate::records::lists;

/// Tables whose rows exist only for this object (keyed by its entry): they always go.
const OWNED: &[(&str, &str, &str)] = &[
    ("gameobject_template", "entry", "its template rows"),
    ("locales_gameobject", "entry", "translations"),
    ("gameobject_questrelation", "id", "quests it starts"),
    ("gameobject_involvedrelation", "id", "quests it ends"),
    ("pool_gameobject_template", "id", "its pool entries"),
];

/// Spell effects that make a gameobject (`EffectMiscValue` = its entry): TRANS_DOOR (50),
/// SUMMON_OBJECT_WILD (76), SUMMON_OBJECT_SLOT1–4 (104–107).
const SUMMON_EFFECTS: &str = "50, 76, 104, 105, 106, 107";

/// Script targets "nearest / random gameobject with entry" (`TARGET_T_*` 13 and 29).
const TARGETS_ENTRY: &str = "13, 29";

/// The name an object goes by (its newest row ≤ `patch`, else any).
fn go_name(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<String, HistoryError> {
    crate::records::sql::template_name(conn, world, patch, "gameobject_template", "name", entry)
}

/// The `WHERE` for other objects whose "Linked trap" (or another object field) is `?`: one
/// `(type = t AND dataN = ?)` per object field of every type, from [`go_types`].
fn linked_condition() -> (String, usize) {
    let mut parts = Vec::new();
    for (t, _, _) in go_types::TYPES {
        for f in go_types::fields(*t).iter().filter(|f| f.kind == K::Object) {
            parts.push(format!("(`type` = {t} AND `data{}` = ?)", f.data));
        }
    }
    let n = parts.len();
    (parts.join(" OR "), n)
}

/// What deleting gameobject `entry` would do. `world` is the world database, `names` the
/// changes folder (the names of shared lists).
pub fn plan(
    conn: &mut Conn,
    world: &str,
    names: &Path,
    patch: u32,
    entry: u32,
) -> Result<DeletePlan, HistoryError> {
    if count(conn, world, "gameobject_template", "entry", entry)? == 0 {
        return Err(HistoryError::Other(format!("gameobject {entry} doesn't exist")));
    }
    let mut p = DeletePlan {
        entry,
        name: go_name(conn, world, patch, entry)?,
        ..Default::default()
    };
    spawns_go(conn, world, crate::records::spawns::SpawnKind::GameObject, "gameobject", entry, &mut p)?;
    if let Some(line) = fix_rows(conn, world, "transports", "entry", "`entry` = ?", vec![Value::from(entry)], "It runs as a transport", &mut p.fixes)? {
        p.fixable.push(line);
    }

    // Rows that always go.
    for &(table, column, what) in OWNED {
        let n = count(conn, world, table, column, entry)?;
        if n > 0 {
            p.always.push(format!("{what} ({n} row{})", if n == 1 { "" } else { "s" }));
        }
    }
    p.notes.extend(quest_notes(
        conn,
        world,
        patch,
        entry,
        [
            ("gameobject_questrelation", "creature_questrelation", "starting"),
            ("gameobject_involvedrelation", "creature_involvedrelation", "ending"),
        ],
    )?);

    // References inside other records: the red Confirm takes most away; the rest block.
    let lines = fix_objectives(conn, world, patch, -i64::from(entry), &mut p.fixes, "Use")?;
    p.fixable.extend(lines);
    // Other objects linking it (their linked trap): that field is cleared.
    let (cond, n) = linked_condition();
    if n > 0 {
        let mut args = vec![Value::from(entry)];
        args.extend(std::iter::repeat_n(Value::from(entry), n));
        let rows = rows_of(conn, world, "gameobject_template", "data23", &format!("`entry` <> ? AND ({cond}) ORDER BY `entry`, `patch`"), args)?;
        let mut named = HashSet::new();
        for row in rows {
            let t = int(cell(&row, "type"));
            p.fixes.change("gameobject_template", &row, |r| {
                for f in go_types::fields(t).iter().filter(|f| f.kind == K::Object) {
                    let c = format!("data{}", f.data);
                    if int(cell(r, &c)) == i64::from(entry) {
                        clear(r, &c);
                    }
                }
            });
            let e = int(cell(&row, "entry"));
            if named.insert(e) {
                let name = cell(&row, "name").and_then(|v| match v {
                    Value::Bytes(b) => Some(String::from_utf8_lossy(b).into_owned()),
                    _ => None,
                });
                p.fixable.push(format!("Object {} ({e}), Linked trap: this field will be cleared.", name.unwrap_or_default()));
            }
        }
    }
    for t in script_tables(conn, world)? {
        if !crate::records::sql::has_column(conn, world, &t, "target_param1")? {
            continue;
        }
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `id` FROM {}.{} WHERE (`command` = 76 AND `datalong` = ?) \
                 OR (`target_type` IN ({TARGETS_ENTRY}) AND `target_param1` = ?) ORDER BY `id`",
                q(world),
                q(&t)
            ),
            (entry, entry),
        )?;
        for id in ids {
            p.blockers.push(format!("A script step summons or targets it ({t} {id})."));
        }
    }
    let lines = fix_spell_lists(conn, world, entry, &[13, 29], &[], &mut p.fixes)?;
    p.fixable.extend(lines);
    if crate::records::sql::has_column(conn, world, "conditions", "value1")? {
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT `condition_entry` FROM {}.`conditions` WHERE `type` = 21 AND `value1` = ? \
                 ORDER BY `condition_entry`",
                q(world)
            ),
            (entry,),
        )?;
        for id in ids {
            p.blockers.push(format!("Condition {id} checks for it nearby."));
        }
    }
    // Type 0 = a gameobject.
    if let Some(line) = fix_rows(
        conn,
        world,
        "spell_script_target",
        "targetEntry",
        "`type` = 0 AND `targetEntry` = ?",
        vec![Value::from(entry)],
        "Spells target it",
        &mut p.fixes,
    )? {
        p.fixable.push(line);
    }
    if crate::records::sql::has_column(conn, world, "spell_template", "effectMiscValue3")? {
        let cond = (1..=3)
            .map(|k| format!("(`effect{k}` IN ({SUMMON_EFFECTS}) AND `effectMiscValue{k}` = ?)"))
            .collect::<Vec<_>>()
            .join(" OR ");
        let spells: Vec<(u32, Option<String>)> = conn.exec(
            format!(
                "SELECT `entry`, MAX(`name`) FROM {}.`spell_template` WHERE {cond} \
                 GROUP BY `entry` ORDER BY `entry`",
                q(world)
            ),
            vec![Value::from(entry); 3],
        )?;
        for (s, name) in spells {
            p.blockers.push(format!(
                "Spell {} ({s}) summons it (spell_template: the DBC editor will change spells).",
                name.unwrap_or_default()
            ));
        }
    }

    // Its lists (any of its patch rows): loot and gossip, by type.
    let rows: Vec<(i64, i64, i64, i64)> = conn.exec(
        format!(
            "SELECT DISTINCT `type`, `data1`, `data3`, `data19` FROM {}.`gameobject_template` \
             WHERE `entry` = ?",
            q(world)
        ),
        (entry,),
    )?;
    let names = lists::list_names(names).unwrap_or_default();
    let mut seen: HashSet<(&str, u32)> = HashSet::new();
    for (t, d1, d3, d19) in rows {
        let value = |c: &str| match c {
            "data1" => d1,
            "data3" => d3,
            _ => d19,
        };
        for (kind, col) in [
            (&lists::GO_LOOT, go_types::loot_column(t)),
            (&lists::GOSSIP, go_types::gossip_column(t)),
        ] {
            let Some(col) = col else { continue };
            let id = value(col).max(0) as u32;
            if id == 0 || !seen.insert((kind.key, id)) {
                continue;
            }
            let l = lists::load(conn, world, patch, kind, id)?;
            let mut shared_with: Vec<String> =
                l.users.iter().filter(|u| !u.is(Owner::Object, entry)).map(|u| u.text()).collect();
            shared_with.extend(crate::records::delete::scripts_naming_list(conn, world, kind, id)?);
            p.lists.push(PlanList { kind, id, title: lists::list_title(&names, kind, id), shared_with });
        }
    }
    // A quest left with no objective goes too.
    crate::records::delete::delete_emptied_quests(conn, world, patch, &mut p)?;
    Ok(p)
}

/// The items that delete the object (and, `with_lists`, the lists only it uses).
pub fn items(conn: &mut Conn, world: &str, plan: &DeletePlan, fix: bool) -> Result<Vec<Item>, HistoryError> {
    delete_items(conn, world, plan, OWNED, fix)
}

#[cfg(test)]
#[path = "delete_tests.rs"]
mod tests;
