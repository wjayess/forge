//! Deleting a creature (its template), from the creature editor. Rules:
//! - nothing may point at it afterwards, so every row keyed to its entry goes (its own vendor
//!   items, trainer spells, AI events, quest giver/ender links, translations …);
//! - its spawns go with it, each with its own rows (2026-12-06: the one exception to
//!   "no mass deletes"), and so do the lists it names (loot, weapons, gossip, spell list,
//!   shared vendor/trainer list), but never one anything else uses: those are kept and named;
//! - the red Confirm takes away what points at it from other records: a
//!   quest's kill objective and a spell list's spell at it go (later ones move up), and rows
//!   that exist only to point at it go (others' AI events summoning it, linking, game event
//!   data, formation limits, spell/item targets, event mail);
//! - a script step naming it and a condition only block (Cancel): script tables have no key
//!   the history can undo by, and conditions are shared.
//!
//! One history entry, so one undo puts everything back.

use std::collections::HashSet;
use std::path::Path;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, HistoryError, Item};
use crate::records::delete::{count, delete_emptied_quests, delete_items, fix_objectives, fix_rows, fix_spell_lists, int, cell, quest_notes, rows_of, script_tables, scripts_naming_list, spawns_go, DeletePlan, PlanList};
use crate::records::lists::{self, ListKind};

/// Tables whose rows exist only for this creature (keyed by its entry): they always go.
const OWNED: &[(&str, &str, &str)] = &[
    ("creature_template", "entry", "its template rows"),
    ("locales_creature", "entry", "translations"),
    ("creature_onkill_reputation", "creature_id", "reputation on kill"),
    ("creature_questrelation", "id", "quests it starts"),
    ("creature_involvedrelation", "id", "quests it ends"),
    ("npc_vendor", "entry", "its own vendor items"),
    ("npc_trainer", "entry", "its own trainer spells"),
    ("npc_trainer_greeting", "entry", "trainer greeting"),
    ("creature_ai_events", "creature_id", "AI events"),
    ("creature_movement_template", "entry", "its waypoint path"),
    ("creature_linking_template", "entry", "its link to another creature"),
    ("creature_charm_spells", "entry", "charm spells"),
    ("pet_levelstats", "entry", "pet stats"),
    ("petcreateinfo_spell", "entry", "pet spells"),
];

/// The lists a creature names (`creature_template` columns), deleted with it when nothing
/// else uses them.
fn list_kinds() -> [&'static ListKind; 8] {
    [
        &lists::LOOT,
        &lists::PICKPOCKET,
        &lists::SKINNING,
        &lists::EQUIPMENT,
        &lists::GOSSIP,
        &lists::SPELLS,
        &lists::VENDOR_TEMPLATE,
        &lists::TRAINER_TEMPLATE,
    ]
}

/// The name a creature goes by (its newest row ≤ `patch`, else any).
fn creature_name(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<String, HistoryError> {
    crate::records::sql::template_name(conn, world, patch, "creature_template", "name", entry)
}

/// Script steps naming a creature entry: summon (10), update entry (27), remove guardians
/// (56), morph/mount to it (23/24 with datalong2 = 0), or a target "creature with entry"
/// (10, 28). Returns (table, script id) once per script.
fn scripts_naming(conn: &mut Conn, world: &str, entry: u32) -> Result<Vec<(String, u32)>, HistoryError> {
    let mut out = Vec::new();
    for t in script_tables(conn, world)? {
        if !crate::records::sql::has_column(conn, world, &t, "target_param1")? {
            continue;
        }
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `id` FROM {}.{} WHERE \
                 (`command` IN (10, 27, 56) AND `datalong` = ?) \
                 OR (`command` IN (23, 24) AND `datalong2` = 0 AND `datalong` = ?) \
                 OR (`target_type` IN (10, 28) AND `target_param1` = ?) ORDER BY `id`",
                q(world),
                q(&t)
            ),
            (entry, entry, entry),
        )?;
        out.extend(ids.into_iter().map(|i| (t.clone(), i)));
    }
    Ok(out)
}

/// Everything else using a list the creature names (any patch row of any other creature;
/// spawns and events for weapons; objects, menus and scripts for a gossip menu; scripts for a
/// spell list).
fn list_users(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    kind: &ListKind,
    id: u32,
    entry: u32,
) -> Result<Vec<String>, HistoryError> {
    let Some(column) = kind.column else { return Ok(Vec::new()) };
    let mut out: Vec<String> = crate::records::creatures::users_of(conn, world, patch, column, id, entry)?
        .into_iter()
        .map(|(e, n)| format!("{n} ({e})"))
        .collect();
    if kind.key == lists::EQUIPMENT.key {
        for (table, what) in [
            ("creature_addon", "a spawn's own weapons"),
            ("game_event_creature_data", "a game event's weapons"),
        ] {
            let n = count(conn, world, table, "equipment_id", id)?;
            if n > 0 {
                out.push(format!("{what} ({n} {table} rows)"));
            }
        }
    }
    if kind.key == lists::GOSSIP.key {
        if crate::records::sql::has_column(conn, world, "gameobject_template", "data19")? {
            let rows: Vec<(u32, Option<String>)> = conn.exec(
                format!(
                    "SELECT `entry`, MAX(`name`) FROM {}.`gameobject_template` WHERE \
                     (`type` = 2 AND `data3` = ?) OR (`type` = 10 AND `data19` = ?) \
                     GROUP BY `entry` ORDER BY `entry`",
                    q(world)
                ),
                (id, id),
            )?;
            out.extend(
                rows.into_iter()
                    .map(|(e, n)| format!("{} (object {e})", n.unwrap_or_default())),
            );
        }
        if crate::records::sql::has_column(conn, world, lists::OPTIONS, "action_menu_id")? {
            let menus: Vec<u32> = conn.exec(
                format!(
                    "SELECT DISTINCT `menu_id` FROM {}.{} WHERE `action_menu_id` = ? \
                     AND `menu_id` <> ? ORDER BY `menu_id`",
                    q(world),
                    q(lists::OPTIONS)
                ),
                (id, id),
            )?;
            out.extend(menus.into_iter().map(|m| format!("gossip menu {m}")));
        }
    }
    out.extend(scripts_naming_list(conn, world, kind, id)?);
    Ok(out)
}

/// What deleting `entry` would do. `world` is the world database, `names` the changes folder
/// (the names of shared lists).
pub fn plan(
    conn: &mut Conn,
    world: &str,
    names: &Path,
    patch: u32,
    entry: u32,
) -> Result<DeletePlan, HistoryError> {
    let mut p = DeletePlan {
        entry,
        name: creature_name(conn, world, patch, entry)?,
        ..Default::default()
    };
    if count(conn, world, "creature_template", "entry", entry)? == 0 {
        return Err(HistoryError::Other(format!("creature {entry} doesn't exist")));
    }
    spawns_go(conn, world, crate::records::spawns::SpawnKind::Creature, "creature", entry, &mut p)?;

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
            ("creature_questrelation", "gameobject_questrelation", "starting"),
            ("creature_involvedrelation", "gameobject_involvedrelation", "ending"),
        ],
    )?);

    // References inside other records: the red Confirm takes most away; the rest block.
    let lines = fix_objectives(conn, world, patch, i64::from(entry), &mut p.fixes, "Kill")?;
    p.fixable.extend(lines);
    // Its own AI events' scripts go unused with them, so their steps don't count.
    let own_ai: HashSet<u32> = ai_scripts(conn, world, "`creature_id` = ?", entry)?;
    let other_ai: HashSet<u32> = ai_scripts(conn, world, "`creature_id` <> ?", entry)?;
    for (table, id) in scripts_naming(conn, world, entry)? {
        if table == "creature_ai_scripts" && own_ai.contains(&id) && !other_ai.contains(&id) {
            continue;
        }
        p.blockers.push(format!("A script step names it ({table} {id})."));
    }
    let events = rows_of(
        conn,
        world,
        "creature_ai_events",
        "event_param1",
        "`event_type` IN (17, 25) AND `event_param1` = ? AND `creature_id` <> ? ORDER BY `id`",
        vec![Value::from(entry), Value::from(entry)],
    )?;
    for row in events {
        let (id, c) = (int(cell(&row, "id")), int(cell(&row, "creature_id")) as u32);
        let n = creature_name(conn, world, patch, c)?;
        p.fixable.push(format!("AI event {id} of {n} ({c}) is about it: this event will be deleted."));
        p.fixes.delete("creature_ai_events", &row);
    }

    if crate::records::sql::has_column(conn, world, "conditions", "value4")? {
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT `condition_entry` FROM {}.`conditions` WHERE \
                 (`type` = 16 AND ? IN (`value1`, `value2`, `value3`, `value4`)) \
                 OR (`type` = 20 AND `value1` = ?) ORDER BY `condition_entry`",
                q(world)
            ),
            (entry, entry),
        )?;
        for id in ids {
            p.blockers.push(format!("Condition {id} checks for it."));
        }
    }
    for (table, column, what) in [
        ("creature_linking_template", "master_entry", "another creature is linked to it"),
        ("game_event_creature_data", "entry_id", "a game event turns a spawn into it"),
        ("creature_groups_entry_limit", "creature_id", "a formation counts it"),
        ("spell_script_target", "targetEntry", "a spell targets it"),
        ("item_required_target", "target_entry", "an item can only be used on it"),
        ("game_event_mail", "senderEntry", "a game event's mail comes from it"),
    ] {
        let n = if table == "creature_linking_template" {
            // Its own link rows go with it; only others' count.
            if !crate::records::sql::has_column(conn, world, table, column)? {
                0
            } else {
                let n: Option<u64> = conn.exec_first(
                    format!(
                        "SELECT COUNT(*) FROM {}.{} WHERE `master_entry` = ? AND `entry` <> ?",
                        q(world),
                        q(table)
                    ),
                    (entry, entry),
                )?;
                n.unwrap_or(0)
            }
        } else if matches!(table, "spell_script_target" | "item_required_target") {
            // Type 1 = a creature, 2 = a dead creature (0 = a gameobject).
            if !crate::records::sql::has_column(conn, world, table, column)? {
                0
            } else {
                let n: Option<u64> = conn.exec_first(
                    format!(
                        "SELECT COUNT(*) FROM {}.{} WHERE {} = ? AND `type` IN (1, 2)",
                        q(world),
                        q(table),
                        q(column)
                    ),
                    (entry,),
                )?;
                n.unwrap_or(0)
            }
        } else {
            count(conn, world, table, column, entry)?
        };
        if n > 0 {
            let mut s = what.to_string();
            s[..1].make_ascii_uppercase();
            let cond: String = match table {
                "creature_linking_template" => "`master_entry` = ? AND `entry` <> ?".into(),
                "spell_script_target" | "item_required_target" => format!("{} = ? AND `type` IN (1, 2) AND ? = ?", q(column)),
                _ => format!("{} = ? AND ? = ?", q(column)),
            };
            let args = if table == "creature_linking_template" {
                vec![Value::from(entry), Value::from(entry)]
            } else {
                vec![Value::from(entry), Value::from(0), Value::from(0)]
            };
            if let Some(line) = fix_rows(conn, world, table, column, &cond, args, &s, &mut p.fixes)? {
                p.fixable.push(line);
            }
        }
    }

    // The lists it names (any of its patch rows).
    let mut seen: HashSet<(&str, u32)> = HashSet::new();
    // forge's own names for shared lists (ids when they can't be read).
    let names = lists::list_names(names).unwrap_or_default();
    for kind in list_kinds() {
        let Some(column) = kind.column else { continue };
        for id in own_lists(conn, world, entry, column)? {
            if !seen.insert((kind.key, id)) {
                continue;
            }
            let shared_with = list_users(conn, world, patch, kind, id, entry)?;
            p.lists.push(PlanList {
                kind,
                id,
                title: lists::list_title(&names, kind, id),
                shared_with,
            });
        }
    }
    // Spell lists casting at it: one of its own that goes with it needs nothing; any other
    // loses that spell.
    let gone_spells: Vec<u32> = p
        .lists
        .iter()
        .filter(|l| l.kind.key == lists::SPELLS.key && l.shared_with.is_empty())
        .map(|l| l.id)
        .collect();
    let lines = fix_spell_lists(conn, world, entry, &[10, 28], &gone_spells, &mut p.fixes)?;
    p.fixable.extend(lines);
    // A quest left with no objective goes too.
    delete_emptied_quests(conn, world, patch, &mut p)?;
    Ok(p)
}

/// The distinct non-zero values of `column` over every patch row of `entry`.
fn own_lists(conn: &mut Conn, world: &str, entry: u32, column: &str) -> Result<Vec<u32>, HistoryError> {
    if !crate::records::sql::has_column(conn, world, "creature_template", column)? {
        return Ok(Vec::new());
    }
    Ok(conn.exec(
        format!(
            "SELECT DISTINCT {c} FROM {}.`creature_template` WHERE `entry` = ? AND {c} > 0 ORDER BY {c}",
            q(world),
            c = q(column)
        ),
        (entry,),
    )?)
}

/// The script ids AI events point at (`action1..3_script`), for events matching `cond`.
fn ai_scripts(conn: &mut Conn, world: &str, cond: &str, entry: u32) -> Result<HashSet<u32>, HistoryError> {
    let mut out = HashSet::new();
    if !crate::records::sql::has_column(conn, world, "creature_ai_events", "action3_script")? {
        return Ok(out);
    }
    let rows: Vec<(u32, u32, u32)> = conn.exec(
        format!(
            "SELECT `action1_script`, `action2_script`, `action3_script` FROM {}.`creature_ai_events` \
             WHERE {cond}",
            q(world)
        ),
        (entry,),
    )?;
    for (a, b, c) in rows {
        out.extend([a, b, c].into_iter().filter(|&s| s > 0));
    }
    Ok(out)
}

/// The history items for the delete; refused while a blocker stands, or while something
/// the red Confirm would take away stands without `fix`. Lists anything else uses are
/// never touched.
pub fn items(conn: &mut Conn, world: &str, plan: &DeletePlan, fix: bool) -> Result<Vec<Item>, HistoryError> {
    delete_items(conn, world, plan, OWNED, fix)
}

#[cfg(test)]
#[path = "delete_db_tests.rs"]
mod db_tests;

#[cfg(test)]
mod real_tests {
    /// Read only: what deleting Kobold Vermin (6) would do on a real world database, whose
    /// Kobold Camp Cleanup (7) asks only for it. `cargo test --release deleting_kobold_vermin
    /// -- --ignored --nocapture` with `FORGE_REAL_DB=<user>:<password>@<host>:<port>/<world>`.
    #[test]
    #[ignore]
    fn deleting_kobold_vermin_takes_its_quest() {
        let Some((mut conn, world)) = crate::testing::real_db() else { return };
        let names = std::env::temp_dir();
        let p = super::plan(&mut conn, &world, &names, 10, 6).unwrap();
        println!("fixable {:#?}\nblockers {:#?}", p.fixable, p.blockers);
        for q in &p.quests {
            println!("quest {} {}: always {:?} fixable {:?}", q.entry, q.name, q.always, q.fixable);
        }
        assert!(p.quests.iter().any(|q| q.entry == 7), "{:?}", p.fixable);
    }
}
