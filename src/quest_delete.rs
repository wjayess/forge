//! Deleting a quest, from the quest editor. The creature delete's rules
//! ([`crate::creature_delete`]), for quests:
//! - nothing may point at it afterwards: what is only about it goes (its template rows,
//!   translations, its links to who starts and ends it (the NPCs and objects stay, and the
//!   prompt says so by name), its explore area, its game events, and the "starts
//!   quest" of an item that starts it, which the quest editor shows as a starter), and a
//!   reference inside another record blocks until it's changed: another quest's Previous
//!   quest / Unlocks quest / Next in chain / Breadcrumb for, an object's "Needs quest", a
//!   condition, a script step completing or failing it, a spell completing it
//!   (`spell_template`, the server's copy of the spells), a zone aura, an escort, an event
//!   mail, a faction change;
//! - a quest has no lists of its own, so there is one way to delete it;
//! - its start and complete scripts stay (those tables have no key the history can undo by).
//!
//! One history entry, so one undo puts everything back.

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::creature_delete::{count, delete_items, quest_title, script_tables, DeletePlan};
use crate::go_types::{self, K};
use crate::history::{q, read_rows, HistoryError, Item};
use crate::item_delete::push_some;
use crate::record;

/// Tables whose rows exist only for this quest (keyed by its id): they always go.
const OWNED: &[(&str, &str, &str)] = &[
    ("quest_template", "entry", "its template rows"),
    ("locales_quest", "entry", "translations"),
    // Who starts and ends it: the plan names them instead ([`GIVERS`]).
    ("creature_questrelation", "quest", "its link to an NPC that starts it"),
    ("creature_involvedrelation", "quest", "its link to an NPC that ends it"),
    ("gameobject_questrelation", "quest", "its link to an object that starts it"),
    ("gameobject_involvedrelation", "quest", "its link to an object that ends it"),
    ("areatrigger_involvedrelation", "quest", "its explore area"),
    ("game_event_quest", "quest", "its game events"),
];

/// Who starts and ends it: only the link goes, never the NPC or object, so each line names it
/// and says what it no longer does (table, the template its `id` names, what it is, the verb).
const GIVERS: &[(&str, &str, &str, &str)] = &[
    ("creature_questrelation", "creature_template", "NPC", "starts"),
    ("creature_involvedrelation", "creature_template", "NPC", "ends"),
    ("gameobject_questrelation", "gameobject_template", "Object", "starts"),
    ("gameobject_involvedrelation", "gameobject_template", "Object", "ends"),
];

/// Another quest's fields that name a quest, as the quest editor calls them. A negative
/// value names the same quest (it changes what the link means, not which quest).
const LINKS: &[(&str, &str)] = &[
    ("PrevQuestId", "Previous quest"),
    ("NextQuestId", "Unlocks quest"),
    ("NextQuestInChain", "Next in chain"),
    ("BreadcrumbForQuestId", "Breadcrumb for"),
];

/// Conditions about a quest (`value1` = its id): QUESTREWARDED 8, QUESTTAKEN 9,
/// QUESTAVAILABLE 19, QUEST_NONE 22.
const CONDITION_TYPES: &str = "8, 9, 19, 22";

/// Script commands naming a quest in `datalong`: QUEST_EXPLORED 7, FAIL_QUEST 70.
const SCRIPT_COMMANDS: &str = "7, 70";

/// The spell effect that completes a quest (`EffectMiscValue` = its id): QUEST_COMPLETE.
const COMPLETE_EFFECT: u32 = 16;

/// The `WHERE` for objects whose "Needs quest" (any quest field of their type) is `?`, from
/// [`go_types`], and how many `?` it has.
fn needs_condition() -> (String, usize) {
    let mut parts = Vec::new();
    for (t, _, _) in go_types::TYPES {
        for f in go_types::fields(*t).iter().filter(|f| f.kind == K::Quest) {
            parts.push(format!("(`type` = {t} AND `data{}` = ?)", f.data));
        }
    }
    let n = parts.len();
    (parts.join(" OR "), n)
}

/// What deleting quest `entry` would do. `world` is the sandbox; `characters` the test realm's
/// characters DB (only counted, and only when it can be read).
pub fn plan(
    conn: &mut Conn,
    world: &str,
    characters: Option<&str>,
    patch: u32,
    entry: u32,
) -> Result<DeletePlan, HistoryError> {
    if count(conn, world, "quest_template", "entry", entry)? == 0 {
        return Err(HistoryError::Other(format!("quest {entry} doesn't exist")));
    }
    let mut p = DeletePlan {
        entry,
        name: quest_title(conn, world, patch, entry)?,
        ..Default::default()
    };

    // Rows that always go.
    for &(table, column, what) in OWNED {
        if GIVERS.iter().any(|g| g.0 == table) {
            continue;
        }
        let n = count(conn, world, table, column, entry)?;
        if n > 0 {
            p.always.push(format!("{what} ({n} row{})", if n == 1 { "" } else { "s" }));
        }
    }
    for &(table, template, what, does) in GIVERS {
        let who: Vec<(u32, Option<String>)> = conn.exec(
            format!(
                "SELECT r.`id`, (SELECT MAX(t.`name`) FROM {w}.`{template}` t WHERE t.`entry` = r.`id`) \
                 FROM {w}.`{table}` r WHERE r.`quest` = ? GROUP BY r.`id` ORDER BY r.`id`",
                w = q(world)
            ),
            (entry,),
        )?;
        let lines = who
            .into_iter()
            .map(|(id, name)| format!("{what} {} ({id}) no longer {does} this quest", name.unwrap_or_default()))
            .collect();
        push_some(&mut p.always, lines, &format!("that no longer {} this quest", does.trim_end_matches('s')));
    }
    if crate::edits::has_column(conn, world, "item_template", "start_quest")? {
        let items: Vec<(u32, Option<String>)> = conn.exec(
            format!(
                "SELECT `entry`, MAX(`name`) FROM {}.`item_template` WHERE `start_quest` = ? \
                 GROUP BY `entry` ORDER BY `entry`",
                q(world)
            ),
            (entry,),
        )?;
        let lines = items
            .into_iter()
            .map(|(i, name)| format!("Item {} ({i}) no longer starts this quest", name.unwrap_or_default()))
            .collect();
        push_some(&mut p.always, lines, "items");
    }

    // References inside other records: these block.
    let links: Vec<&(&str, &str)> = {
        let mut have = Vec::new();
        for l in LINKS {
            if crate::edits::has_column(conn, world, "quest_template", l.0)? {
                have.push(l);
            }
        }
        have
    };
    if !links.is_empty() {
        let which = links
            .iter()
            .map(|(c, _)| format!("MAX(ABS(`{c}`) = ?)"))
            .collect::<Vec<_>>()
            .join(", ");
        let any = links.iter().map(|(c, _)| format!("ABS(`{c}`) = ?")).collect::<Vec<_>>().join(" OR ");
        let rows: Vec<mysql::Row> = conn.exec(
            format!(
                "SELECT `entry`, {which} FROM {}.`quest_template` WHERE `entry` <> ? AND ({any}) \
                 GROUP BY `entry` ORDER BY `entry`",
                q(world)
            ),
            {
                let mut v = vec![Value::from(entry); links.len()];
                v.push(Value::from(entry));
                v.extend(vec![Value::from(entry); links.len()]);
                v
            },
        )?;
        let mut lines = Vec::new();
        for row in rows {
            let other: u32 = row.get(0).unwrap_or(0);
            let as_what: Vec<&str> = links
                .iter()
                .enumerate()
                .filter(|(i, _)| row.get::<Option<i64>, _>(i + 1).flatten().unwrap_or(0) != 0)
                .map(|(_, (_, name))| *name)
                .collect();
            let title = quest_title(conn, world, patch, other)?;
            lines.push(format!("Quest {title} ({other}) names it as its {}.", as_what.join(" and ")));
        }
        push_some(&mut p.blockers, lines, "quests");
    }
    let (needs, n) = needs_condition();
    if n > 0 && crate::edits::has_column(conn, world, "gameobject_template", "data23")? {
        let objects: Vec<(u32, Option<String>)> = conn.exec(
            format!(
                "SELECT `entry`, MAX(`name`) FROM {}.`gameobject_template` WHERE {needs} \
                 GROUP BY `entry` ORDER BY `entry`",
                q(world)
            ),
            vec![Value::from(entry); n],
        )?;
        let lines = objects
            .into_iter()
            .map(|(o, name)| format!("Object {} ({o}) needs it (Needs quest).", name.unwrap_or_default()))
            .collect();
        push_some(&mut p.blockers, lines, "objects");
    }
    if crate::edits::has_column(conn, world, "conditions", "value1")? {
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT `condition_entry` FROM {}.`conditions` WHERE `type` IN ({CONDITION_TYPES}) \
                 AND `value1` = ? ORDER BY `condition_entry`",
                q(world)
            ),
            (entry,),
        )?;
        let lines = ids.into_iter().map(|id| format!("Condition {id} checks for it.")).collect();
        push_some(&mut p.blockers, lines, "conditions");
    }
    let mut lines = Vec::new();
    for t in script_tables(conn, world)? {
        if !crate::edits::has_column(conn, world, &t, "datalong")? {
            continue;
        }
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `id` FROM {}.{} WHERE `command` IN ({SCRIPT_COMMANDS}) AND `datalong` = ? \
                 ORDER BY `id`",
                q(world),
                q(&t)
            ),
            (entry,),
        )?;
        lines.extend(ids.into_iter().map(|id| format!("A script step completes or fails it ({t} {id}).")));
    }
    push_some(&mut p.blockers, lines, "script steps");
    if crate::edits::has_column(conn, world, "spell_template", "effectMiscValue3")? {
        let cond = (1..=3)
            .map(|k| format!("(`effect{k}` = {COMPLETE_EFFECT} AND `effectMiscValue{k}` = ?)"))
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
        let lines = spells
            .into_iter()
            .map(|(s, name)| {
                format!(
                    "Spell {} ({s}) completes it (spell_template: the DBC editor will change spells).",
                    name.unwrap_or_default()
                )
            })
            .collect();
        push_some(&mut p.blockers, lines, "spells");
    }
    if crate::edits::has_column(conn, world, "spell_area", "quest_start")? {
        let spells: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `spell` FROM {}.`spell_area` WHERE ? IN (`quest_start`, `quest_end`) \
                 ORDER BY `spell`",
                q(world)
            ),
            (entry,),
        )?;
        let lines = spells.into_iter().map(|s| format!("A zone aura depends on it (spell_area, spell {s}).")).collect();
        push_some(&mut p.blockers, lines, "zone auras");
    }
    // One line each: (table, the quest column, what to say).
    for (table, column, says) in [
        ("script_escort_data", "quest", "An escort is for it (script_escort_data)."),
        ("game_event_mail", "quest", "A game event's mail waits for it (game_event_mail)."),
    ] {
        if count(conn, world, table, column, entry)? > 0 {
            p.blockers.push(says.into());
        }
    }
    if crate::edits::has_column(conn, world, "player_factionchange_quests", "horde_id")? {
        let n: Option<u64> = conn.exec_first(
            format!(
                "SELECT COUNT(*) FROM {}.`player_factionchange_quests` WHERE ? IN (`alliance_id`, `horde_id`)",
                q(world)
            ),
            (entry,),
        )?;
        if n.unwrap_or(0) > 0 {
            p.blockers.push("A faction change swaps it (player_factionchange_quests).".into());
        }
    }

    // Worth knowing.
    if count(conn, world, "quest_start_scripts", "id", entry)? + count(conn, world, "quest_end_scripts", "id", entry)? > 0 {
        p.notes.push("Its start and complete scripts stay (forge can't undo those tables).".into());
    }
    if let Some(chars) = characters {
        // Only when forge may read it (the test realm's copy may not exist yet).
        let n: Result<Option<u64>, _> = conn.exec_first(
            format!("SELECT COUNT(*) FROM {}.`character_queststatus` WHERE `quest` = ?", q(chars)),
            (entry,),
        );
        if let Ok(Some(n)) = n {
            if n > 0 {
                p.notes.push(format!(
                    "{n} test character{} it in the log or done: the test realm drops it at their next login.",
                    if n == 1 { " has" } else { "s have" }
                ));
            }
        }
    }
    Ok(p)
}

/// The items that delete the quest: its own rows, and every row of an item that starts it
/// with "starts quest" back at 0. Refused while a blocker stands.
pub fn items(conn: &mut Conn, world: &str, plan: &DeletePlan) -> Result<Vec<Item>, HistoryError> {
    let mut items = delete_items(conn, world, plan, false, OWNED, "quest")?;
    if crate::edits::has_column(conn, world, "item_template", "start_quest")? {
        let rows = read_rows(
            conn,
            &format!("SELECT * FROM {}.`item_template` WHERE `start_quest` = ?", q(world)),
            vec![Value::from(plan.entry)],
        )?;
        for row in rows {
            let mut after = row.clone();
            record::set_int(&mut after, "start_quest", 0);
            items.push(Item::Row { table: "item_template".into(), before: Some(row), after: Some(after) });
        }
    }
    Ok(items)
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

    /// The real tables' shapes (copied from `mangos`), a few quests: one with a starter NPC, an
    /// item starter, a translation and an event, and one each blocked by a later quest in its
    /// chain, a chest that needs it, a condition, a script step and a spell. The free one goes
    /// whole (the item stays, starting nothing); one undo brings it all back.
    /// `FORGE_TEST_DB=forge:forge@127.0.0.1:3306 cargo test --release quest_delete`.
    #[test]
    fn delete_blocks_and_takes_its_links() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_qdw_{n}");
        let meta = format!("forge_test_qdm_{n}");
        let root = crate::store::tests::temp_dir("quest_delete");
        for db in [&world, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        c.query_drop(format!("CREATE DATABASE {}", q(&world))).unwrap();
        let w = q(&world);
        for t in [
            "quest_template",
            "locales_quest",
            "creature_questrelation",
            "creature_involvedrelation",
            "gameobject_questrelation",
            "gameobject_involvedrelation",
            "areatrigger_involvedrelation",
            "game_event_quest",
            "item_template",
            "creature_template",
            "gameobject_template",
            "conditions",
            "event_scripts",
            "spell_template",
        ] {
            c.query_drop(format!("CREATE TABLE {w}.`{t}` LIKE `mangos`.`{t}`")).unwrap();
        }
        c.query_drop("SET SESSION sql_mode = ''").unwrap();
        for sql in [
            format!(
                "INSERT INTO {w}.`quest_template` (`entry`, `patch`, `Title`, `PrevQuestId`, `NextQuestInChain`) \
                 VALUES (10, 0, 'Free', 0, 0), (10, 5, 'Free', 0, 0), (11, 0, 'First', 0, 12), \
                 (12, 0, 'Second', -11, 0), (13, 0, 'Chest', 0, 0), (14, 0, 'Checked', 0, 0), \
                 (15, 0, 'Scripted', 0, 0), (16, 0, 'Spelled', 0, 0)"
            ),
            format!("INSERT INTO {w}.`locales_quest` (`entry`, `Title_loc1`) VALUES (10, 'Libre')"),
            format!("INSERT INTO {w}.`creature_template` (`entry`, `patch`, `name`) VALUES (5, 0, 'Giver')"),
            format!("INSERT INTO {w}.`creature_questrelation` (`id`, `quest`) VALUES (5, 10)"),
            format!("INSERT INTO {w}.`creature_involvedrelation` (`id`, `quest`) VALUES (5, 10)"),
            format!("INSERT INTO {w}.`game_event_quest` (`quest`, `event`) VALUES (10, 3)"),
            format!(
                "INSERT INTO {w}.`item_template` (`entry`, `patch`, `name`, `start_quest`) \
                 VALUES (50, 0, 'Note', 10), (50, 4, 'Note', 10), (51, 0, 'Other', 11)"
            ),
            format!(
                "INSERT INTO {w}.`gameobject_template` (`entry`, `patch`, `type`, `name`, `data8`) \
                 VALUES (70, 0, 3, 'Quest Chest', 13)"
            ),
            format!("INSERT INTO {w}.`conditions` (`condition_entry`, `type`, `value1`) VALUES (900, 8, 14)"),
            format!("INSERT INTO {w}.`event_scripts` (`id`, `command`, `datalong`) VALUES (40, 7, 15)"),
            format!(
                "INSERT INTO {w}.`spell_template` (`entry`, `name`, `effect1`, `effectMiscValue1`) \
                 VALUES (7, 'Finish', 16, 16)"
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

        for (entry, says) in [
            (11, "Second (12) names it as its Previous quest"),
            (12, "First (11) names it as its Next in chain"),
            (13, "Quest Chest (70)"),
            (14, "Condition 900"),
            (15, "event_scripts 40"),
            (16, "Finish (7)"),
        ] {
            let p = plan(&mut c, &world, None, 10, entry).unwrap();
            assert!(p.blockers.iter().any(|b| b.contains(says)), "{entry}: {:?}", p.blockers);
            assert!(items(&mut c, &world, &p).is_err());
        }

        let p = plan(&mut c, &world, None, 10, 10).unwrap();
        assert!(p.blockers.is_empty(), "{:?}", p.blockers);
        assert!(p.always.iter().any(|a| a.contains("Note (50)")), "{:?}", p.always);
        // Its starter is named and said to stay (only the link goes).
        assert!(p.always.iter().any(|a| a == "NPC Giver (5) no longer starts this quest"), "{:?}", p.always);
        let its = items(&mut c, &world, &p).unwrap();
        let id = h.record(&mut c, "Delete quest Free (10)", None, &its).unwrap();
        assert_eq!(rows(&mut c, "quest_template", "entry", 10), 0);
        assert_eq!(rows(&mut c, "locales_quest", "entry", 10), 0);
        assert_eq!(rows(&mut c, "creature_questrelation", "quest", 10), 0);
        assert_eq!(rows(&mut c, "creature_involvedrelation", "quest", 10), 0);
        assert_eq!(rows(&mut c, "game_event_quest", "quest", 10), 0);
        assert_eq!(rows(&mut c, "item_template", "start_quest", 10), 0);
        assert_eq!(rows(&mut c, "item_template", "entry", 50), 2, "the item stays");
        assert_eq!(rows(&mut c, "item_template", "start_quest", 11), 1, "another quest's starter");
        h.undo(&mut c, id).unwrap();
        assert_eq!(rows(&mut c, "quest_template", "entry", 10), 2);
        assert_eq!(rows(&mut c, "locales_quest", "entry", 10), 1);
        assert_eq!(rows(&mut c, "creature_questrelation", "quest", 10), 1);
        assert_eq!(rows(&mut c, "item_template", "start_quest", 10), 2);

        for db in [&world, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    #[test]
    fn needs_quest_is_every_quest_field() {
        let (cond, n) = needs_condition();
        assert!(n >= 4, "{cond}");
        assert!(cond.contains("(`type` = 3 AND `data8` = ?)"));
        assert_eq!(cond.matches('?').count(), n);
    }
}
