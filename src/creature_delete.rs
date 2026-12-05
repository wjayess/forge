//! Deleting a creature (its template), from the creature editor. Jacob's rules:
//! - nothing may point at it afterwards, so every row keyed to its entry goes (its own vendor
//!   items, trainer spells, AI events, quest giver/ender links, translations …), and a reference
//!   inside another record (a quest that needs it killed, a script step summoning it, another
//!   creature linked to it, a spawn) blocks the delete until it's changed;
//! - "Creature and its lists" also deletes the lists it names (loot, weapons, gossip, spell
//!   list, shared vendor/trainer list), but never one anything else uses: those are kept and
//!   named;
//! - a creature with spawns isn't deleted (no mass deletes): its spawns go first, one by one.
//!
//! One history entry, so one undo puts everything back.

use std::collections::HashSet;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::history::{q, read_rows, HistoryError, Item};
use crate::lists::{self, ListKind};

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

/// The lists a creature names (`creature_template` columns), deleted with "and its lists".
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
    /// References inside other records: while any stands, it can't be deleted.
    pub blockers: Vec<String>,
    /// Blockers for "Just the …" only (its own lists that would still name it).
    pub just_blockers: Vec<String>,
    /// What goes either way: "translations (1 row)".
    pub always: Vec<String>,
    /// Worth knowing: "Quest X (12) will have no one starting it".
    pub notes: Vec<String>,
    pub lists: Vec<PlanList>,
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

pub(crate) fn count(conn: &mut Conn, world: &str, table: &str, column: &str, id: u32) -> Result<u64, HistoryError> {
    if !crate::edits::has_column(conn, world, table, column)? {
        return Ok(0);
    }
    let n: Option<u64> = conn.exec_first(
        format!("SELECT COUNT(*) FROM {}.{} WHERE {} = ?", q(world), q(table), q(column)),
        (id,),
    )?;
    Ok(n.unwrap_or(0))
}

/// The name a creature goes by (its newest row ≤ `patch`, else any).
fn creature_name(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<String, HistoryError> {
    let n: Option<Option<String>> = conn.exec_first(
        format!(
            "SELECT `name` FROM {}.`creature_template` WHERE `entry` = ? \
             ORDER BY (`patch` <= ?) DESC, `patch` DESC LIMIT 1",
            q(world)
        ),
        (entry, patch),
    )?;
    Ok(n.flatten().unwrap_or_default())
}

pub(crate) fn quest_title(conn: &mut Conn, world: &str, patch: u32, id: u32) -> Result<String, HistoryError> {
    let t: Option<Option<String>> = conn.exec_first(
        format!(
            "SELECT `Title` FROM {}.`quest_template` WHERE `entry` = ? \
             ORDER BY (`patch` <= ?) DESC, `patch` DESC LIMIT 1",
            q(world)
        ),
        (id, patch),
    )?;
    Ok(t.flatten().unwrap_or_default())
}

/// The script tables (`*_scripts`) in `world`.
pub(crate) fn script_tables(conn: &mut Conn, world: &str) -> Result<Vec<String>, HistoryError> {
    Ok(conn.exec(
        "SELECT `table_name` FROM information_schema.tables \
         WHERE `table_schema` = ? AND `table_name` LIKE '%\\_scripts' ORDER BY `table_name`",
        (world,),
    )?)
}

/// Script steps naming a creature entry: summon (10), update entry (27), remove guardians
/// (56), morph/mount to it (23/24 with datalong2 = 0), or a target "creature with entry"
/// (10, 28). Returns (table, script id) once per script.
fn scripts_naming(conn: &mut Conn, world: &str, entry: u32) -> Result<Vec<(String, u32)>, HistoryError> {
    let mut out = Vec::new();
    for t in script_tables(conn, world)? {
        if !crate::edits::has_column(conn, world, &t, "target_param1")? {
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
        if !crate::edits::has_column(conn, world, &t, "datalong4")? {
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
    let mut out: Vec<String> = crate::creatures::users_of(conn, world, patch, column, id, entry)?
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
        if crate::edits::has_column(conn, world, "gameobject_template", "data19")? {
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
        if crate::edits::has_column(conn, world, lists::OPTIONS, "action_menu_id")? {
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

/// What deleting `entry` would do. `world` is the sandbox.
pub fn plan(
    conn: &mut Conn,
    world: &str,
    meta: &str,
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
    p.spawns = count(conn, world, "creature", "id", entry)?;
    if p.spawns > 0 {
        p.blockers.push(format!(
            "It has {} spawn{} in the world: delete {} first (🎯 goes to the nearest).",
            p.spawns,
            if p.spawns == 1 { "" } else { "s" },
            if p.spawns == 1 { "it" } else { "them" }
        ));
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
            ("creature_questrelation", "gameobject_questrelation", "starting"),
            ("creature_involvedrelation", "gameobject_involvedrelation", "ending"),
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
            (entry,),
        )?;
        for quest in quests {
            let title = quest_title(conn, world, patch, quest)?;
            p.blockers.push(format!("Quest {title} ({quest}) has it as a kill objective."));
        }
    }
    // Its own AI events' scripts go unused with them, so their steps don't count.
    let own_ai: HashSet<u32> = ai_scripts(conn, world, "`creature_id` = ?", entry)?;
    let other_ai: HashSet<u32> = ai_scripts(conn, world, "`creature_id` <> ?", entry)?;
    for (table, id) in scripts_naming(conn, world, entry)? {
        if table == "creature_ai_scripts" && own_ai.contains(&id) && !other_ai.contains(&id) {
            continue;
        }
        p.blockers.push(format!("A script step names it ({table} {id})."));
    }
    if crate::edits::has_column(conn, world, "creature_ai_events", "event_param1")? {
        let rows: Vec<(u32, u32)> = conn.exec(
            format!(
                "SELECT `id`, `creature_id` FROM {}.`creature_ai_events` WHERE `event_type` IN (17, 25) \
                 AND `event_param1` = ? AND `creature_id` <> ? ORDER BY `id`",
                q(world)
            ),
            (entry, entry),
        )?;
        for (id, c) in rows {
            let n = creature_name(conn, world, patch, c)?;
            p.blockers.push(format!("{n} ({c}) has an AI event about it (event {id})."));
        }
    }
    let (own_spells, spell_cols) = (own_lists(conn, world, entry, "spell_list_id")?, 8);
    if crate::edits::has_column(conn, world, "creature_spells", "targetParam1_8")? {
        let cond = (1..=spell_cols)
            .map(|k| format!("(`castTarget_{k}` IN (10, 28) AND `targetParam1_{k}` = ?)"))
            .collect::<Vec<_>>()
            .join(" OR ");
        let ids: Vec<u32> = conn.exec(
            format!("SELECT `entry` FROM {}.`creature_spells` WHERE {cond} ORDER BY `entry`", q(world)),
            vec![Value::from(entry); spell_cols],
        )?;
        for id in ids {
            let line = format!("Spell list {id} casts at it.");
            if own_spells.contains(&id) {
                // Goes with "and its lists" when only it uses that list (checked below).
                p.just_blockers.push(line);
            } else {
                p.blockers.push(line);
            }
        }
    }
    if crate::edits::has_column(conn, world, "conditions", "value4")? {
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
            if !crate::edits::has_column(conn, world, table, column)? {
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
            if !crate::edits::has_column(conn, world, table, column)? {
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
            p.blockers.push(format!("{s} ({n} {table} row{}).", if n == 1 { "" } else { "s" }));
        }
    }

    // The lists it names (any of its patch rows).
    let mut seen: HashSet<(&str, u32)> = HashSet::new();
    // forge's own names for shared lists (ids when they can't be read).
    let names = lists::list_names(conn, meta).unwrap_or_default();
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
    // A spell list of its own that casts at it is fine with "and its lists" only when it goes.
    let gone_spells: HashSet<u32> = p
        .lists
        .iter()
        .filter(|l| l.kind.key == lists::SPELLS.key && l.shared_with.is_empty())
        .map(|l| l.id)
        .collect();
    let (stay, go): (Vec<String>, Vec<String>) = std::mem::take(&mut p.just_blockers)
        .into_iter()
        .partition(|line| {
            let id: u32 = line
                .trim_start_matches("Spell list ")
                .split(' ')
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            !gone_spells.contains(&id)
        });
    p.blockers.extend(stay);
    p.just_blockers = go;
    Ok(p)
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
        if !crate::edits::has_column(conn, world, table, "quest")? {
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
            let theirs: u64 = if crate::edits::has_column(conn, world, other, "quest")? {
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

/// The distinct non-zero values of `column` over every patch row of `entry`.
fn own_lists(conn: &mut Conn, world: &str, entry: u32, column: &str) -> Result<Vec<u32>, HistoryError> {
    if !crate::edits::has_column(conn, world, "creature_template", column)? {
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
    if !crate::edits::has_column(conn, world, "creature_ai_events", "action3_script")? {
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

/// The history items for the delete; refused while a blocker stands. Lists anything else uses
/// are never touched.
pub fn items(
    conn: &mut Conn,
    world: &str,
    plan: &DeletePlan,
    with_lists: bool,
) -> Result<Vec<Item>, HistoryError> {
    delete_items(conn, world, plan, with_lists, OWNED, "creature")
}

/// The items that delete `plan`'s record: every `owned` table's rows keyed to its entry and,
/// `with_lists`, the rows of each list only it uses. Refused while a blocker stands.
pub(crate) fn delete_items(
    conn: &mut Conn,
    world: &str,
    plan: &DeletePlan,
    with_lists: bool,
    owned: &[(&str, &str, &str)],
    noun: &str,
) -> Result<Vec<Item>, HistoryError> {
    if let Some(b) = plan.blockers.first() {
        return Err(HistoryError::Other(format!("can't delete it: {b}")));
    }
    if let (false, Some(b)) = (with_lists, plan.just_blockers.first()) {
        return Err(HistoryError::Other(format!("can't delete just the {noun}: {b}")));
    }
    let mut parts: Vec<(&str, &str, u32)> = owned.iter().map(|&(t, c, _)| (t, c, plan.entry)).collect();
    if with_lists {
        for l in plan.lists.iter().filter(|l| l.shared_with.is_empty()) {
            for (t, c) in lists::owned_parts(l.kind) {
                parts.push((t, c, l.id));
            }
        }
    }
    let mut items = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for (table, column, id) in parts {
        if !crate::edits::has_column(conn, world, table, column)? {
            continue;
        }
        let rows = read_rows(
            conn,
            &format!("SELECT * FROM {}.{} WHERE {} = ?", q(world), q(table), q(column)),
            vec![Value::from(id)],
        )?;
        for row in rows {
            if seen.insert((table.to_string(), crate::history::row_to_json(&row))) {
                items.push(Item::Row {
                    table: table.to_string(),
                    before: Some(row),
                    after: None,
                });
            }
        }
    }
    Ok(items)
}

#[cfg(test)]
mod db_tests {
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

    /// A creature with a list of its own and a shared one: "and its lists" takes only its own
    /// (the shared one is kept and named), the rows about it go, one undo brings it all back;
    /// spawns and a quest's kill objective block.
    #[test]
    fn delete_keeps_what_others_use() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_cdw_{n}");
        let meta = format!("forge_test_cdm_{n}");
        let root = crate::store::tests::temp_dir("creature_delete");
        for db in [&world, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        c.query_drop(format!("CREATE DATABASE {}", q(&world))).unwrap();
        let w = q(&world);
        for sql in [
            format!(
                "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL DEFAULT '', \
                 `loot_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `equipment_id` MEDIUMINT \
                 UNSIGNED NOT NULL DEFAULT 0, PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_loot_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `item` MEDIUMINT UNSIGNED NOT NULL, PRIMARY KEY (`entry`, `item`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_equip_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `item1` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, PRIMARY KEY (`entry`, `item1`)) \
                 ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_questrelation` (`id` MEDIUMINT UNSIGNED NOT NULL, \
                 `quest` MEDIUMINT UNSIGNED NOT NULL, PRIMARY KEY (`id`, `quest`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`locales_creature` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `name_loc1` VARCHAR(100), PRIMARY KEY (`entry`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature` (`guid` INT UNSIGNED NOT NULL, `id` MEDIUMINT \
                 UNSIGNED NOT NULL, PRIMARY KEY (`guid`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`quest_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, `patch` \
                 TINYINT UNSIGNED NOT NULL DEFAULT 0, `Title` TEXT, `ReqCreatureOrGOId1` INT NOT \
                 NULL DEFAULT 0, `ReqCreatureOrGOId2` INT NOT NULL DEFAULT 0, `ReqCreatureOrGOId3` \
                 INT NOT NULL DEFAULT 0, `ReqCreatureOrGOId4` INT NOT NULL DEFAULT 0, PRIMARY KEY \
                 (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "INSERT INTO {w}.`creature_template` (`entry`, `name`, `loot_id`, `equipment_id`) \
                 VALUES (448, 'Hogger', 448, 700), (99, 'Gnoll', 0, 700), (500, 'Spawned', 0, 0), \
                 (600, 'Target', 0, 0)"
            ),
            format!("INSERT INTO {w}.`creature_loot_template` VALUES (448, 1), (448, 2)"),
            format!("INSERT INTO {w}.`creature_equip_template` VALUES (700, 5)"),
            format!("INSERT INTO {w}.`creature_questrelation` VALUES (448, 10)"),
            format!("INSERT INTO {w}.`locales_creature` VALUES (448, 'Hogger')"),
            format!("INSERT INTO {w}.`creature` VALUES (1, 500)"),
            format!(
                "INSERT INTO {w}.`quest_template` (`entry`, `Title`, `ReqCreatureOrGOId2`) VALUES \
                 (10, 'Hunt', 600)"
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

        let p = plan(&mut c, &world, &meta, 10, 448).unwrap();
        assert!(p.blockers.is_empty(), "{:?}", p.blockers);
        assert_eq!(p.lists.len(), 2);
        let loot = p.lists.iter().find(|l| l.kind.key == lists::LOOT.key).unwrap();
        assert!(loot.shared_with.is_empty(), "{loot:?}");
        let equip = p.lists.iter().find(|l| l.kind.key == lists::EQUIPMENT.key).unwrap();
        assert_eq!(equip.shared_with, vec!["Gnoll (99)".to_string()]);
        assert_eq!(p.kept().len(), 1);
        assert!(p.notes.iter().any(|n| n.contains("Hunt (10)")), "{:?}", p.notes);

        let items = items(&mut c, &world, &p, true).unwrap();
        let id = h.record(&mut c, "Delete creature Hogger (448) and its lists", None, &items).unwrap();
        assert_eq!(rows(&mut c, "creature_template", "entry", 448), 0);
        assert_eq!(rows(&mut c, "creature_loot_template", "entry", 448), 0);
        assert_eq!(rows(&mut c, "creature_equip_template", "entry", 700), 1, "shared: kept");
        assert_eq!(rows(&mut c, "creature_questrelation", "id", 448), 0);
        assert_eq!(rows(&mut c, "locales_creature", "entry", 448), 0);
        assert_eq!(rows(&mut c, "creature_template", "entry", 99), 1);
        h.undo(&mut c, id).unwrap();
        assert_eq!(rows(&mut c, "creature_template", "entry", 448), 1);
        assert_eq!(rows(&mut c, "creature_loot_template", "entry", 448), 2);
        assert_eq!(rows(&mut c, "creature_questrelation", "id", 448), 1);

        // "Just the creature" keeps its own loot.
        let p = plan(&mut c, &world, &meta, 10, 448).unwrap();
        let items = super::items(&mut c, &world, &p, false).unwrap();
        h.record(&mut c, "Delete creature Hogger (448)", None, &items).unwrap();
        assert_eq!(rows(&mut c, "creature_template", "entry", 448), 0);
        assert_eq!(rows(&mut c, "creature_loot_template", "entry", 448), 2);

        // Spawns and a kill objective block.
        let p = plan(&mut c, &world, &meta, 10, 500).unwrap();
        assert_eq!(p.spawns, 1);
        assert!(super::items(&mut c, &world, &p, true).is_err());
        let p = plan(&mut c, &world, &meta, 10, 600).unwrap();
        assert!(p.blockers.iter().any(|b| b.contains("Hunt (10)")), "{:?}", p.blockers);
        assert!(super::items(&mut c, &world, &p, false).is_err());

        for db in [&world, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    /// What deleting a few creatures in the sandbox would do, and how long the check takes
    /// (reads only). `cargo test --release real_plans -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_plans() {
        let Some(mut c) = conn() else { return };
        for entry in [448u32, 1, 6, 3100, 15263] {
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
}
