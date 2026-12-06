//! Deleting an item (its template), from the item editor. The creature delete's rules
//! ([`crate::creature_delete`]), for items:
//! - nothing may point at it afterwards: the rows keyed to its entry go (template rows,
//!   translations, its use targets, its forbidden-item rows, its own contents), and a
//!   reference inside another record blocks until it's changed: any loot table holding it, a
//!   vendor, a weapon set, a quest (asks for it, rewards it, gives it), new characters' start
//!   items, the auction house bot, a script step making or taking it, a condition, a spell
//!   making it or using it as a reagent or tool (`spell_template`, the server's copy of the
//!   spells), and a lock it's the key of (Lock.dbc, checked by the editor:
//!   [`lock_blockers`]);
//! - "Item and its lists" also deletes its disenchant table, never one another item uses
//!   (kept and named);
//! - the quest it starts, its page text and its random suffixes stay (a note says when the
//!   quest is left with no starter); copies test characters hold are the server's to clear
//!   (it drops unknown items from a character at login).
//!
//! One history entry, so one undo puts everything back.

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::creature_delete::{count, delete_items, quest_title, script_tables, DeletePlan, PlanList};
use crate::history::{q, HistoryError, Item};
use crate::lists::Owner;
use crate::lists;

/// Tables whose rows exist only for this item (keyed by its entry): they always go.
const OWNED: &[(&str, &str, &str)] = &[
    ("item_template", "entry", "its template rows"),
    ("locales_item", "entry", "translations"),
    ("item_required_target", "entry", "what it can be used on"),
    ("forbidden_items", "entry", "its forbidden-item rows"),
    ("item_loot_template", "entry", "what opening it gives"),
];

/// Loot tables (`item` = an item unless `mincountOrRef` < 0, a shared drop list) and what
/// each holds.
const LOOT_TABLES: &[(&str, &str)] = &[
    ("creature_loot_template", "Kill loot table"),
    ("pickpocketing_loot_template", "Pickpocket loot table"),
    ("skinning_loot_template", "Skinning loot table"),
    ("gameobject_loot_template", "Object loot table"),
    ("fishing_loot_template", "Fishing loot of area"),
    ("item_loot_template", "The contents of item"),
    ("disenchant_loot_template", "Disenchant table"),
    ("mail_loot_template", "Mail loot table"),
    ("reference_loot_template", "Shared drop list"),
];

/// `quest_template` columns naming an item, by what the quest does with it.
pub(crate) const QUEST_COLUMNS: &[(&str, usize, &str)] = &[
    ("ReqItemId", 4, "asks for it"),
    ("ReqSourceId", 4, "has it as an objective's source item"),
    ("RewChoiceItemId", 6, "offers it as a reward choice"),
    ("RewItemId", 4, "rewards it"),
    ("SrcItemId", 0, "gives it at the start"),
];

/// Spell effects making an item (`effectItemType` = its entry): CREATE_ITEM (24),
/// SUMMON_CHANGE_ITEM (34); and the aura CHANNEL_DEATH_ITEM (86). Elsewhere `effectItemType`
/// is a class mask, not an item.
const MAKE_EFFECTS: &str = "24, 34";
const DEATH_ITEM_AURA: u32 = 86;

/// Script commands naming an item in `datalong`: CREATE_ITEM (17), REMOVE_ITEM (40).
const SCRIPT_COMMANDS: &str = "17, 40";

/// Conditions on an item in `value1`: ITEM (2), ITEM_EQUIPPED (3), ITEM_WITH_BANK (23).
const CONDITION_TYPES: &str = "2, 3, 23";

/// At most this many blockers of one kind are named; the rest are counted.
const NAMED: usize = 8;

/// The name an item goes by (its newest row ≤ `patch`, else any).
fn item_name(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<String, HistoryError> {
    let n: Option<Option<String>> = conn.exec_first(
        format!(
            "SELECT `name` FROM {}.`item_template` WHERE `entry` = ? \
             ORDER BY (`patch` <= ?) DESC, `patch` DESC LIMIT 1",
            q(world)
        ),
        (entry, patch),
    )?;
    Ok(n.flatten().unwrap_or_default())
}

/// Push `lines` as blockers, the first [`NAMED`] by name and the rest as "…and N more `what`".
pub(crate) fn push_some(out: &mut Vec<String>, lines: Vec<String>, what: &str) {
    let more = lines.len().saturating_sub(NAMED);
    out.extend(lines.into_iter().take(NAMED));
    if more > 0 {
        out.push(format!("…and {more} more {what}."));
    }
}

/// What deleting item `entry` would do. `world` is the sandbox; `characters` the test realm's
/// characters DB (its copies are only counted, and only when it can be read).
pub fn plan(
    conn: &mut Conn,
    world: &str,
    meta: &str,
    characters: Option<&str>,
    patch: u32,
    entry: u32,
) -> Result<DeletePlan, HistoryError> {
    if count(conn, world, "item_template", "entry", entry)? == 0 {
        return Err(HistoryError::Other(format!("item {entry} doesn't exist")));
    }
    let mut p = DeletePlan {
        entry,
        name: item_name(conn, world, patch, entry)?,
        ..Default::default()
    };

    // Rows that always go.
    for &(table, column, what) in OWNED {
        let n = count(conn, world, table, column, entry)?;
        if n > 0 {
            p.always.push(format!("{what} ({n} row{})", if n == 1 { "" } else { "s" }));
        }
    }

    // References inside other records: these block.
    for &(table, what) in LOOT_TABLES {
        if !crate::edits::has_column(conn, world, table, "mincountOrRef")? {
            continue;
        }
        // Its own contents go with it.
        let own = if table == "item_loot_template" { "AND `entry` <> ?" } else { "AND ? = ?" };
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `entry` FROM {}.{} WHERE `item` = ? AND `mincountOrRef` >= 0 {own} \
                 ORDER BY `entry`",
                q(world),
                q(table)
            ),
            if table == "item_loot_template" {
                vec![Value::from(entry), Value::from(entry)]
            } else {
                vec![Value::from(entry), Value::from(0), Value::from(0)]
            },
        )?;
        let lines = ids.into_iter().map(|id| format!("{what} {id} drops it ({table}).")).collect();
        push_some(&mut p.blockers, lines, &format!("{table} lists"));
    }
    if crate::edits::has_column(conn, world, "npc_vendor", "item")? {
        let rows: Vec<u32> = conn.exec(
            format!("SELECT DISTINCT `entry` FROM {}.`npc_vendor` WHERE `item` = ? ORDER BY `entry`", q(world)),
            (entry,),
        )?;
        let mut lines = Vec::new();
        for e in rows {
            let n: Option<Option<String>> = conn.exec_first(
                format!(
                    "SELECT `name` FROM {}.`creature_template` WHERE `entry` = ? \
                     ORDER BY (`patch` <= ?) DESC, `patch` DESC LIMIT 1",
                    q(world)
                ),
                (e, patch),
            )?;
            lines.push(format!("{} ({e}) sells it.", n.flatten().unwrap_or_default()));
        }
        push_some(&mut p.blockers, lines, "vendors");
    }
    if crate::edits::has_column(conn, world, "npc_vendor_template", "item")? {
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `entry` FROM {}.`npc_vendor_template` WHERE `item` = ? ORDER BY `entry`",
                q(world)
            ),
            (entry,),
        )?;
        let lines = ids.into_iter().map(|id| format!("Shared vendor list {id} sells it.")).collect();
        push_some(&mut p.blockers, lines, "shared vendor lists");
    }
    if crate::edits::has_column(conn, world, "creature_equip_template", "item3")? {
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `entry` FROM {}.`creature_equip_template` WHERE ? IN \
                 (`item1`, `item2`, `item3`) ORDER BY `entry`",
                q(world)
            ),
            (entry,),
        )?;
        let lines = ids.into_iter().map(|id| format!("Weapon set {id} holds it.")).collect();
        push_some(&mut p.blockers, lines, "weapon sets");
    }
    if crate::edits::has_column(conn, world, "quest_template", "SrcItemId")? {
        let mut lines = Vec::new();
        for &(base, n, what) in QUEST_COLUMNS {
            let cols: Vec<String> = if n == 0 {
                vec![q(base)]
            } else {
                (1..=n).map(|k| q(&format!("{base}{k}"))).collect()
            };
            let quests: Vec<u32> = conn.exec(
                format!(
                    "SELECT DISTINCT `entry` FROM {}.`quest_template` WHERE ? IN ({}) ORDER BY `entry`",
                    q(world),
                    cols.join(", ")
                ),
                (entry,),
            )?;
            for quest in quests {
                let title = quest_title(conn, world, patch, quest)?;
                lines.push(format!("Quest {title} ({quest}) {what}."));
            }
        }
        push_some(&mut p.blockers, lines, "quests");
    }
    for (table, column, what) in [
        ("playercreateinfo_item", "itemid", "new characters start with it"),
        ("player_premade_item", "item", "premade characters get it"),
        ("auctionhousebot", "item", "the auction house bot sells it"),
    ] {
        let n = count(conn, world, table, column, entry)?;
        if n > 0 {
            p.blockers.push(format!(
                "{}{} ({n} {table} row{}).",
                what[..1].to_uppercase(),
                &what[1..],
                if n == 1 { "" } else { "s" }
            ));
        }
    }
    if crate::edits::has_column(conn, world, "player_factionchange_items", "horde_id")? {
        let n: Option<u64> = conn.exec_first(
            format!(
                "SELECT COUNT(*) FROM {}.`player_factionchange_items` WHERE ? IN (`alliance_id`, `horde_id`)",
                q(world)
            ),
            (entry,),
        )?;
        if n.unwrap_or(0) > 0 {
            p.blockers.push("A faction change swaps it (player_factionchange_items).".into());
        }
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
        lines.extend(ids.into_iter().map(|id| format!("A script step gives or takes it ({t} {id}).")));
    }
    push_some(&mut p.blockers, lines, "script steps");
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
    if crate::edits::has_column(conn, world, "spell_template", "effectItemType3")? {
        let makes = (1..=3)
            .map(|k| {
                format!(
                    "((`effect{k}` IN ({MAKE_EFFECTS}) OR `effectApplyAuraName{k}` = {DEATH_ITEM_AURA}) \
                     AND `effectItemType{k}` = ?)"
                )
            })
            .collect::<Vec<_>>()
            .join(" OR ");
        let uses = (1..=8)
            .map(|k| format!("`reagent{k}`"))
            .chain((1..=2).map(|k| format!("`totem{k}`")))
            .collect::<Vec<_>>()
            .join(", ");
        let spells: Vec<(u32, Option<String>, u8)> = conn.exec(
            format!(
                "SELECT `entry`, MAX(`name`), MAX(CASE WHEN {makes} THEN 1 ELSE 0 END) \
                 FROM {}.`spell_template` WHERE ({makes}) OR ? IN ({uses}) \
                 GROUP BY `entry` ORDER BY `entry`",
                q(world)
            ),
            // `makes` twice (3 each), then the reagents and tools.
            vec![Value::from(entry); 7],
        )?;
        let lines = spells
            .into_iter()
            .map(|(s, name, makes)| {
                format!(
                    "Spell {} ({s}) {} (spell_template: the DBC editor will change spells).",
                    name.unwrap_or_default(),
                    if makes == 1 { "makes it" } else { "needs it (a reagent or tool)" }
                )
            })
            .collect();
        push_some(&mut p.blockers, lines, "spells");
    }
    if crate::edits::has_column(conn, world, "spell_effect_mod", "EffectItemType")? {
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `Id` FROM {}.`spell_effect_mod` WHERE `EffectItemType` = ? ORDER BY `Id`",
                q(world)
            ),
            (entry,),
        )?;
        for s in ids {
            p.blockers.push(format!("Spell {s}'s effect change names it (spell_effect_mod)."));
        }
    }

    // Worth knowing.
    if crate::edits::has_column(conn, world, "item_template", "start_quest")? {
        let quests: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `start_quest` FROM {}.`item_template` WHERE `entry` = ? \
                 AND `start_quest` > 0 ORDER BY `start_quest`",
                q(world)
            ),
            (entry,),
        )?;
        for quest in quests {
            let mut others = count(conn, world, "creature_questrelation", "quest", quest)?
                + count(conn, world, "gameobject_questrelation", "quest", quest)?;
            let items: Option<u64> = conn.exec_first(
                format!(
                    "SELECT COUNT(*) FROM {}.`item_template` WHERE `start_quest` = ? AND `entry` <> ?",
                    q(world)
                ),
                (quest, entry),
            )?;
            others += items.unwrap_or(0);
            if others == 0 {
                let title = quest_title(conn, world, patch, quest)?;
                p.notes.push(format!("Quest {title} ({quest}) will have no one starting it."));
            }
        }
    }
    if let Some(chars) = characters {
        // Only when forge may read it (the test realm's copy may not exist yet).
        let n: Result<Option<u64>, _> = conn.exec_first(
            format!("SELECT COUNT(*) FROM {}.`item_instance` WHERE `item_id` = ?", q(chars)),
            (entry,),
        );
        if let Ok(Some(n)) = n {
            if n > 0 {
                p.notes.push(format!(
                    "Test characters hold {n} cop{}: the test realm removes {} at their next login.",
                    if n == 1 { "y" } else { "ies" },
                    if n == 1 { "it" } else { "them" }
                ));
            }
        }
    }

    // Its disenchant table (any of its patch rows).
    if crate::edits::has_column(conn, world, "item_template", "disenchant_id")? {
        let ids: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `disenchant_id` FROM {}.`item_template` WHERE `entry` = ? \
                 AND `disenchant_id` > 0 ORDER BY `disenchant_id`",
                q(world)
            ),
            (entry,),
        )?;
        let names = lists::list_names(conn, meta).unwrap_or_default();
        for id in ids {
            let kind = &lists::DISENCHANT;
            let l = lists::load(conn, world, world, patch, kind, id)?;
            let shared_with: Vec<String> =
                l.users.iter().filter(|u| !u.is(Owner::Item, entry)).map(|u| u.text()).collect();
            p.lists.push(PlanList { kind, id, title: lists::list_title(&names, kind, id), shared_with });
        }
    }
    Ok(p)
}

/// Locks (Lock.dbc) `entry` is the key of, as blockers: read by the editor from the client's
/// catalog (the DB worker has no DBCs). Changing a lock is the DBC editor's job.
pub fn lock_blockers(cat: &crate::catalog::Catalogs, entry: u32) -> Vec<String> {
    let mut ids: Vec<u32> = cat
        .locks
        .iter()
        .filter(|(_, cases)| cases.contains(&crate::catalog::LockCase::Item(entry)))
        .map(|(id, _)| *id)
        .collect();
    ids.sort_unstable();
    ids.into_iter()
        .map(|id| format!("Lock {id} opens with it as the key (Lock.dbc: the DBC editor will change locks)."))
        .collect()
}

/// The items that delete the item (and, `with_lists`, a disenchant table only it uses).
pub fn items(
    conn: &mut Conn,
    world: &str,
    plan: &DeletePlan,
    with_lists: bool,
) -> Result<Vec<Item>, HistoryError> {
    delete_items(conn, world, plan, with_lists, OWNED, "item")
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

    /// The real tables' shapes (copied from `mangos`), a few items: one with its own contents
    /// and disenchant table, two sharing a disenchant table, and one each blocked by a creature's
    /// loot, a vendor, a quest reward and a crafting spell (a class-mask `effectItemType`
    /// doesn't count). "Item and its lists" takes only its own table; one undo brings it all
    /// back. `FORGE_TEST_DB=forge:forge@127.0.0.1:3306 cargo test --release item_delete`.
    #[test]
    fn delete_blocks_and_keeps_what_others_use() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_idw_{n}");
        let meta = format!("forge_test_idm_{n}");
        let root = crate::store::tests::temp_dir("item_delete");
        for db in [&world, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        c.query_drop(format!("CREATE DATABASE {}", q(&world))).unwrap();
        let w = q(&world);
        for t in [
            "item_template",
            "locales_item",
            "item_loot_template",
            "disenchant_loot_template",
            "creature_loot_template",
            "creature_template",
            "creature_questrelation",
            "gameobject_questrelation",
            "npc_vendor",
            "quest_template",
            "spell_template",
        ] {
            c.query_drop(format!("CREATE TABLE {w}.`{t}` LIKE `mangos`.`{t}`")).unwrap();
        }
        c.query_drop("SET SESSION sql_mode = ''").unwrap();
        for sql in [
            format!(
                "INSERT INTO {w}.`item_template` (`entry`, `patch`, `name`, `disenchant_id`, `start_quest`) \
                 VALUES (100, 0, 'Own Box', 50, 10), (101, 0, 'Shared A', 60, 0), \
                 (102, 0, 'Shared B', 60, 0), (103, 0, 'Dropped', 0, 0), (104, 0, 'Sold', 0, 0), \
                 (105, 0, 'Reward', 0, 0), (106, 0, 'Crafted', 0, 0), (107, 0, 'Masked', 0, 0)"
            ),
            format!("INSERT INTO {w}.`locales_item` (`entry`, `name_loc1`) VALUES (100, 'Boîte')"),
            format!(
                "INSERT INTO {w}.`item_loot_template` (`entry`, `item`, `ChanceOrQuestChance`, \
                 `mincountOrRef`, `maxcount`) VALUES (100, 1, 50, 1, 1), (100, 2, 50, 1, 1)"
            ),
            format!(
                "INSERT INTO {w}.`disenchant_loot_template` (`entry`, `item`, `ChanceOrQuestChance`, \
                 `mincountOrRef`, `maxcount`) VALUES (50, 3, 100, 1, 1), (60, 4, 100, 1, 1)"
            ),
            format!(
                "INSERT INTO {w}.`creature_loot_template` (`entry`, `item`, `ChanceOrQuestChance`, \
                 `mincountOrRef`, `maxcount`) VALUES (7, 103, 5, 1, 1), (8, 100, 0, -100, 1)"
            ),
            format!("INSERT INTO {w}.`creature_template` (`entry`, `patch`, `name`) VALUES (9, 0, 'Trader')"),
            format!("INSERT INTO {w}.`npc_vendor` (`entry`, `item`) VALUES (9, 104)"),
            format!(
                "INSERT INTO {w}.`quest_template` (`entry`, `patch`, `Title`, `RewItemId2`) \
                 VALUES (10, 0, 'Open it', 0), (11, 0, 'Win it', 105)"
            ),
            format!(
                "INSERT INTO {w}.`spell_template` (`entry`, `name`, `effect1`, `effectItemType1`, \
                 `effect2`, `effectApplyAuraName2`, `effectItemType2`) \
                 VALUES (7, 'Make Thing', 24, 106, 0, 0, 0), (8, 'Talent', 6, 107, 6, 107, 107)"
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

        // Blocked: a creature's loot, a vendor, a quest reward, a crafting spell.
        for (entry, says) in [
            (103, "Kill loot table 7"),
            (104, "Trader (9) sells it"),
            (105, "Win it (11) rewards it"),
            (106, "Make Thing (7) makes it"),
        ] {
            let p = plan(&mut c, &world, &meta, None, 10, entry).unwrap();
            assert!(p.blockers.iter().any(|b| b.contains(says)), "{entry}: {:?}", p.blockers);
            assert!(items(&mut c, &world, &p, true).is_err());
        }
        // A talent's class mask in effectItemType isn't the item; a shared drop list's row
        // (mincountOrRef < 0) isn't either.
        let p = plan(&mut c, &world, &meta, None, 10, 107).unwrap();
        assert!(p.blockers.is_empty(), "{:?}", p.blockers);

        // Its own contents always go; its disenchant table with "and its lists"; a shared
        // one stays. The quest it starts has no one else: a note.
        let p = plan(&mut c, &world, &meta, None, 10, 100).unwrap();
        assert!(p.blockers.is_empty(), "{:?}", p.blockers);
        assert_eq!(p.lists.len(), 1);
        assert!(p.lists[0].shared_with.is_empty(), "{:?}", p.lists);
        assert!(p.notes.iter().any(|n| n.contains("Open it (10)")), "{:?}", p.notes);
        let shared = plan(&mut c, &world, &meta, None, 10, 101).unwrap();
        assert_eq!(shared.lists[0].shared_with.len(), 1, "{:?}", shared.lists);

        let its = items(&mut c, &world, &p, true).unwrap();
        let id = h.record(&mut c, "Delete item Own Box (100) and its lists", None, &its).unwrap();
        assert_eq!(rows(&mut c, "item_template", "entry", 100), 0);
        assert_eq!(rows(&mut c, "item_loot_template", "entry", 100), 0);
        assert_eq!(rows(&mut c, "locales_item", "entry", 100), 0);
        assert_eq!(rows(&mut c, "disenchant_loot_template", "entry", 50), 0);
        assert_eq!(rows(&mut c, "disenchant_loot_template", "entry", 60), 1, "shared: kept");
        h.undo(&mut c, id).unwrap();
        assert_eq!(rows(&mut c, "item_template", "entry", 100), 1);
        assert_eq!(rows(&mut c, "item_loot_template", "entry", 100), 2);
        assert_eq!(rows(&mut c, "disenchant_loot_template", "entry", 50), 1);

        // "Just the item" keeps its disenchant table but not its contents.
        let p = plan(&mut c, &world, &meta, None, 10, 100).unwrap();
        let its = items(&mut c, &world, &p, false).unwrap();
        h.record(&mut c, "Delete item Own Box (100)", None, &its).unwrap();
        assert_eq!(rows(&mut c, "item_template", "entry", 100), 0);
        assert_eq!(rows(&mut c, "item_loot_template", "entry", 100), 0);
        assert_eq!(rows(&mut c, "disenchant_loot_template", "entry", 50), 1);

        for db in [&world, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    /// What deleting a few real items would do, and how long the check takes (reads only).
    /// `cargo test --release real_item_plans -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_item_plans() {
        let Some(mut c) = conn() else { return };
        for entry in [2589u32, 19019, 6948, 5571, 2770, 17] {
            let t = std::time::Instant::now();
            match plan(&mut c, "forge_world", "forge_meta", Some("forge_characters"), 10, entry) {
                Ok(p) => println!(
                    "{entry} {} in {:?}: blockers {:?}, always {:?}, lists {:?}, notes {:?}",
                    p.name,
                    t.elapsed(),
                    p.blockers,
                    p.always,
                    p.lists.iter().map(|l| (l.title.clone(), l.shared_with.len())).collect::<Vec<_>>(),
                    p.notes
                ),
                Err(e) => println!("{entry}: {e}"),
            }
        }
    }

    /// Every `quest_template` column naming an item is checked (VMaNGOS' 1.12 quest table).
    #[test]
    fn the_quest_columns_cover_every_item_slot() {
        let total: usize = QUEST_COLUMNS.iter().map(|&(_, n, _)| n.max(1)).sum();
        assert_eq!(total, 4 + 4 + 6 + 4 + 1);
    }

    #[test]
    fn a_lock_key_blocks() {
        let cat = crate::catalog::Catalogs {
            locks: std::collections::HashMap::from([
                (5, vec![crate::catalog::LockCase::Item(100), crate::catalog::LockCase::Skill(1, 25)]),
                (6, vec![crate::catalog::LockCase::Skill(2, 0)]),
            ]),
            ..Default::default()
        };
        let b = lock_blockers(&cat, 100);
        assert_eq!(b.len(), 1);
        assert!(b[0].starts_with("Lock 5 "));
        assert!(lock_blockers(&cat, 101).is_empty());
    }
}
