//! Deleting a gameobject (its template), from the gameobject editor. The creature delete's
//! rules ([`crate::creature_delete`]), for objects:
//! - nothing may point at it afterwards: the rows keyed to its entry go (template rows,
//!   translations, quest starter/ender links, its entry pool), and a reference inside another
//!   record blocks until it's changed: a spawn, a transport, a quest's "use object" objective,
//!   another object's linked trap, a script step summoning or targeting it, a spell list
//!   casting at it, a condition, a spell script target, a spell summoning it (`spell_template`,
//!   the server's copy of the spells);
//! - "Object and its lists" also deletes its loot table and gossip menu, but never one anything
//!   else uses (kept and named);
//! - the event scripts and page text its settings name stay (spells share event ids, and those
//!   tables have no key the history can undo by).
//!
//! One history entry, so one undo puts everything back.

use std::collections::HashSet;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::creature_delete::{count, delete_items, quest_notes, quest_title, script_tables, DeletePlan, PlanList};
use crate::go_types::{self, K};
use crate::history::{q, HistoryError, Item};
use crate::list_editor::Owner;
use crate::lists;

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
    let n: Option<Option<String>> = conn.exec_first(
        format!(
            "SELECT `name` FROM {}.`gameobject_template` WHERE `entry` = ? \
             ORDER BY (`patch` <= ?) DESC, `patch` DESC LIMIT 1",
            q(world)
        ),
        (entry, patch),
    )?;
    Ok(n.flatten().unwrap_or_default())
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

/// What deleting gameobject `entry` would do. `world` is the sandbox.
pub fn plan(
    conn: &mut Conn,
    world: &str,
    meta: &str,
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
    p.spawns = count(conn, world, "gameobject", "id", entry)?;
    if p.spawns > 0 {
        p.blockers.push(format!(
            "It has {} spawn{} in the world: delete {} first (🎯 goes to the nearest).",
            p.spawns,
            if p.spawns == 1 { "" } else { "s" },
            if p.spawns == 1 { "it" } else { "them" }
        ));
    }
    if count(conn, world, "transports", "entry", entry)? > 0 {
        p.blockers.push("It runs as a transport (a transports row): remove that row first.".into());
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

    // References inside other records: these block.
    if crate::edits::has_column(conn, world, "quest_template", "ReqCreatureOrGOId4")? {
        let quests: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `entry` FROM {}.`quest_template` WHERE ? IN \
                 (`ReqCreatureOrGOId1`, `ReqCreatureOrGOId2`, `ReqCreatureOrGOId3`, `ReqCreatureOrGOId4`) \
                 ORDER BY `entry`",
                q(world)
            ),
            (-i64::from(entry),),
        )?;
        for quest in quests {
            let title = quest_title(conn, world, patch, quest)?;
            p.blockers.push(format!("Quest {title} ({quest}) has a \"use object\" objective on it."));
        }
    }
    let (cond, n) = linked_condition();
    if n > 0 && crate::edits::has_column(conn, world, "gameobject_template", "data23")? {
        let mut args = vec![Value::from(entry)];
        args.extend(std::iter::repeat_n(Value::from(entry), n));
        let rows: Vec<(u32, Option<String>)> = conn.exec(
            format!(
                "SELECT `entry`, MAX(`name`) FROM {}.`gameobject_template` WHERE `entry` <> ? \
                 AND ({cond}) GROUP BY `entry` ORDER BY `entry`",
                q(world)
            ),
            args,
        )?;
        for (e, name) in rows {
            p.blockers.push(format!("{} ({e}) has it as its linked trap.", name.unwrap_or_default()));
        }
    }
    for t in script_tables(conn, world)? {
        if !crate::edits::has_column(conn, world, &t, "target_param1")? {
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
    if crate::edits::has_column(conn, world, "creature_spells", "targetParam1_8")? {
        let cond = (1..=8)
            .map(|k| format!("(`castTarget_{k}` IN ({TARGETS_ENTRY}) AND `targetParam1_{k}` = ?)"))
            .collect::<Vec<_>>()
            .join(" OR ");
        let ids: Vec<u32> = conn.exec(
            format!("SELECT `entry` FROM {}.`creature_spells` WHERE {cond} ORDER BY `entry`", q(world)),
            vec![Value::from(entry); 8],
        )?;
        for id in ids {
            p.blockers.push(format!("Spell list {id} casts at it."));
        }
    }
    if crate::edits::has_column(conn, world, "conditions", "value1")? {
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
    if crate::edits::has_column(conn, world, "spell_script_target", "targetEntry")? {
        // Type 0 = a gameobject.
        let spells: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `entry` FROM {}.`spell_script_target` WHERE `type` = 0 \
                 AND `targetEntry` = ? ORDER BY `entry`",
                q(world)
            ),
            (entry,),
        )?;
        for s in spells {
            p.blockers.push(format!("Spell {s} targets it (spell_script_target)."));
        }
    }
    if crate::edits::has_column(conn, world, "spell_template", "effectMiscValue3")? {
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
    let names = lists::list_names(conn, meta).unwrap_or_default();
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
            let l = lists::load(conn, world, world, patch, kind, id)?;
            let mut shared_with: Vec<String> =
                l.users.iter().filter(|u| !u.is(Owner::Object, entry)).map(|u| u.text()).collect();
            shared_with.extend(crate::creature_delete::scripts_naming_list(conn, world, kind, id)?);
            p.lists.push(PlanList { kind, id, title: lists::list_title(&names, kind, id), shared_with });
        }
    }
    Ok(p)
}

/// The items that delete the object (and, `with_lists`, the lists only it uses).
pub fn items(
    conn: &mut Conn,
    world: &str,
    plan: &DeletePlan,
    with_lists: bool,
) -> Result<Vec<Item>, HistoryError> {
    delete_items(conn, world, plan, with_lists, OWNED, "object")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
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

    /// The real tables' shapes (copied from `mangos`), a few objects: one with loot of its own,
    /// two sharing one, and one each blocked by a spawn, a linked trap, a summoning spell and a
    /// "use object" objective. "Object and its lists" takes only its own loot; one undo brings
    /// it all back. `FORGE_TEST_DB=forge:forge@127.0.0.1:3306 cargo test --release go_delete`.
    #[test]
    fn delete_blocks_and_keeps_what_others_use() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_gdw_{n}");
        let meta = format!("forge_test_gdm_{n}");
        let root = crate::store::tests::temp_dir("go_delete");
        for db in [&world, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        c.query_drop(format!("CREATE DATABASE {}", q(&world))).unwrap();
        let w = q(&world);
        for t in [
            "gameobject_template",
            "gameobject_loot_template",
            "locales_gameobject",
            "gameobject_questrelation",
            "gameobject_involvedrelation",
            "creature_questrelation",
            "creature_involvedrelation",
            "gameobject",
            "quest_template",
            "spell_template",
        ] {
            c.query_drop(format!("CREATE TABLE {w}.`{t}` LIKE `mangos`.`{t}`")).unwrap();
        }
        c.query_drop("SET SESSION sql_mode = ''").unwrap();
        for sql in [
            format!(
                "INSERT INTO {w}.`gameobject_template` (`entry`, `patch`, `type`, `name`, `data1`, `data12`) \
                 VALUES (100, 0, 3, 'Own Chest', 100, 0), (101, 0, 3, 'Shared Chest', 200, 0), \
                 (102, 0, 3, 'Other Chest', 200, 0), (103, 0, 5, 'Spawned', 0, 0), \
                 (104, 0, 6, 'Trap', 0, 0), (105, 0, 10, 'Lever', 0, 104), \
                 (106, 0, 5, 'Summoned', 0, 0), (107, 0, 10, 'Used', 0, 0)"
            ),
            format!(
                "INSERT INTO {w}.`gameobject_loot_template` (`entry`, `item`, `ChanceOrQuestChance`, \
                 `mincountOrRef`, `maxcount`) VALUES (100, 1, 50, 1, 1), (100, 2, 50, 1, 1), (200, 3, 10, 1, 1)"
            ),
            format!("INSERT INTO {w}.`locales_gameobject` (`entry`, `name_loc1`) VALUES (100, 'Coffre')"),
            format!("INSERT INTO {w}.`gameobject_questrelation` (`id`, `quest`) VALUES (100, 10)"),
            format!("INSERT INTO {w}.`gameobject` (`guid`, `id`) VALUES (1, 103)"),
            format!(
                "INSERT INTO {w}.`quest_template` (`entry`, `patch`, `Title`, `ReqCreatureOrGOId1`) \
                 VALUES (10, 0, 'Open it', 0), (11, 0, 'Use it', -107)"
            ),
            format!(
                "INSERT INTO {w}.`spell_template` (`entry`, `name`, `effect2`, `effectMiscValue2`) \
                 VALUES (7, 'Make Thing', 76, 106)"
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
        History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();
        let rows = |c: &mut Conn, table: &str, column: &str, id: u32| -> u64 {
            c.exec_first(format!("SELECT COUNT(*) FROM {w}.`{table}` WHERE `{column}` = ?"), (id,))
                .unwrap()
                .unwrap()
        };

        // Blocked: a spawn, a lever's linked trap, a summoning spell, a "use object" objective.
        for (entry, says) in [(103, "spawn"), (104, "Lever (105)"), (106, "Make Thing (7)"), (107, "Use it (11)")] {
            let p = plan(&mut c, &world, &meta, 10, entry).unwrap();
            assert!(p.blockers.iter().any(|b| b.contains(says)), "{entry}: {:?}", p.blockers);
            assert!(items(&mut c, &world, &p, true).is_err());
        }

        // Its own loot goes with "and its lists"; a shared one stays.
        let p = plan(&mut c, &world, &meta, 10, 100).unwrap();
        assert!(p.blockers.is_empty(), "{:?}", p.blockers);
        assert_eq!(p.lists.len(), 1);
        assert!(p.lists[0].shared_with.is_empty(), "{:?}", p.lists);
        assert!(p.notes.iter().any(|n| n.contains("Open it (10)")), "{:?}", p.notes);
        let shared = plan(&mut c, &world, &meta, 10, 101).unwrap();
        assert_eq!(shared.lists[0].shared_with.len(), 1, "{:?}", shared.lists);
        assert_eq!(shared.kept().len(), 1);

        let its = items(&mut c, &world, &p, true).unwrap();
        let id = h.record(&mut c, "Delete gameobject Own Chest (100) and its lists", None, &its).unwrap();
        assert_eq!(rows(&mut c, "gameobject_template", "entry", 100), 0);
        assert_eq!(rows(&mut c, "gameobject_loot_template", "entry", 100), 0);
        assert_eq!(rows(&mut c, "locales_gameobject", "entry", 100), 0);
        assert_eq!(rows(&mut c, "gameobject_questrelation", "id", 100), 0);
        assert_eq!(rows(&mut c, "gameobject_loot_template", "entry", 200), 1, "shared: kept");
        h.undo(&mut c, id).unwrap();
        assert_eq!(rows(&mut c, "gameobject_template", "entry", 100), 1);
        assert_eq!(rows(&mut c, "gameobject_loot_template", "entry", 100), 2);
        assert_eq!(rows(&mut c, "locales_gameobject", "entry", 100), 1);

        // "Just the object" keeps its loot.
        let p = plan(&mut c, &world, &meta, 10, 100).unwrap();
        let its = items(&mut c, &world, &p, false).unwrap();
        h.record(&mut c, "Delete gameobject Own Chest (100)", None, &its).unwrap();
        assert_eq!(rows(&mut c, "gameobject_template", "entry", 100), 0);
        assert_eq!(rows(&mut c, "gameobject_loot_template", "entry", 100), 2);

        for db in [&world, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    /// What deleting a few real objects would do, and how long the check takes (reads only).
    /// `cargo test --release real_go_plans -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_go_plans() {
        let Some(mut c) = conn() else { return };
        for entry in [2843u32, 1731, 176213, 179697, 20992, 1617] {
            let t = std::time::Instant::now();
            match plan(&mut c, "forge_world", "forge_meta", 10, entry) {
                Ok(p) => println!(
                    "{entry} {} in {:?}: spawns {}, blockers {:?}, always {:?}, lists {:?}, notes {:?}",
                    p.name,
                    t.elapsed(),
                    p.spawns,
                    p.blockers,
                    p.always,
                    p.lists.iter().map(|l| (l.title.clone(), l.shared_with.len())).collect::<Vec<_>>(),
                    p.notes
                ),
                Err(e) => println!("{entry}: {e}"),
            }
        }
    }

    #[test]
    fn linked_traps_are_every_object_field() {
        let (cond, n) = linked_condition();
        // Buttons, chests, spell focuses and goobers link a trap.
        assert_eq!(n, 4, "{cond}");
        assert!(cond.contains("(`type` = 3 AND `data7` = ?)"));
        assert_eq!(cond.matches('?').count(), n);
    }
}
