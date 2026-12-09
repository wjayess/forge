//! Tests of this folder's `mod.rs`, against a real MySQL/MariaDB: run only with `FORGE_TEST_DB` (see `testing.rs`).

use super::*;
use crate::testing::test_db;

/// Edit a creature, then add a new one; each saves as one entry.
#[test]
fn a_creature_saves_and_a_new_one_adds() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_crw_{n}");
    let root = crate::testing::temp_dir("creature");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    for db in [&world] {
        c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        let w = q(db);
        for sql in [
            format!(
                "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                     DEFAULT '', `subname` CHAR(100) DEFAULT NULL, `level_min` TINYINT UNSIGNED \
                     NOT NULL DEFAULT 1, `level_max` TINYINT UNSIGNED NOT NULL DEFAULT 1, \
                     `faction` SMALLINT UNSIGNED NOT NULL DEFAULT 0, `npc_flags` INT UNSIGNED \
                     NOT NULL DEFAULT 0, `display_id1` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `display_probability1` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                     `display_total_probability` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                     `rank` TINYINT UNSIGNED NOT NULL DEFAULT 0, `type` TINYINT UNSIGNED NOT \
                     NULL DEFAULT 0, `equipment_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `health_multiplier` FLOAT NOT NULL DEFAULT 1, `damage_multiplier` FLOAT \
                     NOT NULL DEFAULT 1, PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_equip_template` (`entry` MEDIUMINT UNSIGNED \
                     NOT NULL, `probability` MEDIUMINT UNSIGNED NOT NULL DEFAULT 100, `item1` \
                     MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `item2` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `item3` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, PRIMARY KEY \
                     (`entry`, `item1`, `item2`, `item3`)) ENGINE=MyISAM"
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
    }
    let w = q(&world);
    for sql in [
        format!(
            "INSERT INTO {w}.`creature_template` (`entry`, `patch`, `name`, `display_id1`, \
                 `equipment_id`) VALUES (448, 0, 'Hogger', 384, 448), (99, 0, 'Morgaine', 1, 448)"
        ),
        format!("INSERT INTO {w}.`creature_equip_template` VALUES (448, 100, 1905, 0, 0)"),
        format!(
            "INSERT INTO {}.`creature_equip_template` VALUES (900, 100, 1, 0, 0)",
            q(&world)
        ),
    ] {
        c.query_drop(sql).unwrap();
    }
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

    let before = load(&mut c, &world, 10, 448).unwrap();
    let mut after = before.record.clone();
    record::set_text(&mut after.rows_mut("creature_template")[0], "name", "Hogger the Great");
    let items = save_items(&mut h, &mut c, &before, &after).unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    h.record(&mut c, "Edit creature Hogger (448)", &items).unwrap();
    let saved = load(&mut c, &world, 10, 448).unwrap();
    assert_eq!(
        record::text(&saved.record.rows("creature_template")[0], "name"),
        "Hogger the Great"
    );

    // A new creature.
    let entry = next_creature_entry(&mut c, &world).unwrap();
    assert_eq!(entry, 449);
    let nc = NewCreature {
        entry,
        name: "Gnoll Pup".into(),
        level_min: 3,
        level_max: 2,
        display: 384,
        health_multiplier: 3.0,
        damage_multiplier: 1.7,
        ..Default::default()
    };
    let items = new_creature(&mut c, &world, &nc).unwrap();
    h.record(&mut c, "Add creature Gnoll Pup (449)", &items).unwrap();
    let pup = load(&mut c, &world, 10, 449).unwrap();
    let row = &pup.record.rows("creature_template")[0];
    assert_eq!(record::int(row, "level_max"), 3);
    assert_eq!(record::int(row, "display_total_probability"), 1);
    assert_eq!(record::float(row, "health_multiplier"), 3.0);
    assert_eq!(record::float(row, "damage_multiplier") as f32, 1.7);
    assert!(new_creature(&mut c, &world, &nc).is_err());

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

/// Drops and weapons edited in the creature editor: a change to a shared table for all
/// (one entry with the creature, undone as one), "just this one" (a copy under a new id,
/// only this creature repointed), a set it didn't have, and Same as / Nothing (the id only).
#[test]
fn inline_lists_save_with_the_creature() {
    use crate::records::lists::{self, LOOT, EQUIPMENT};
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_ciw_{n}");
    let root = crate::testing::temp_dir("creature_inline");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    for db in [&world] {
        c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        let w = q(db);
        for sql in [
            format!(
                "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                     DEFAULT '', `loot_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `equipment_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_loot_template` (`entry` MEDIUMINT UNSIGNED NOT \
                     NULL DEFAULT 0, `item` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `ChanceOrQuestChance` FLOAT NOT NULL DEFAULT 100, `groupid` TINYINT UNSIGNED \
                     NOT NULL DEFAULT 0, `mincountOrRef` MEDIUMINT NOT NULL DEFAULT 1, `maxcount` \
                     TINYINT UNSIGNED NOT NULL DEFAULT 1, `patch_min` TINYINT UNSIGNED NOT NULL \
                     DEFAULT 0, `patch_max` TINYINT UNSIGNED NOT NULL DEFAULT 10, PRIMARY KEY \
                     (`entry`, `item`, `groupid`, `patch_min`, `patch_max`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_equip_template` (`entry` MEDIUMINT UNSIGNED \
                     NOT NULL, `probability` MEDIUMINT UNSIGNED NOT NULL DEFAULT 100, `item1` \
                     MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `item2` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `item3` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, PRIMARY KEY \
                     (`entry`, `item1`, `item2`, `item3`)) ENGINE=MyISAM"
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
    }
    let w = q(&world);
    for sql in [
        format!(
            "INSERT INTO {w}.`creature_template` (`entry`, `name`, `loot_id`) VALUES \
                 (448, 'Hogger', 448), (99, 'Gnoll', 448)"
        ),
        format!("INSERT INTO {w}.`creature_loot_template` (`entry`, `item`) VALUES (448, 1)"),
        format!("INSERT INTO {}.`creature_equip_template` VALUES (700, 100, 1, 0, 0)", q(&world)),
    ] {
        c.query_drop(sql).unwrap();
    }
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();
    let loot_rows = |c: &mut Conn, id: u32| -> Vec<u32> {
        c.exec(
            format!("SELECT `item` FROM {w}.`creature_loot_template` WHERE `entry` = ? ORDER BY `item`"),
            (id,),
        )
        .unwrap()
    };
    let column = |c: &mut Conn, entry: u32, col: &str| -> u32 {
        c.exec_first(
            format!("SELECT `{col}` FROM {w}.`creature_template` WHERE `entry` = ?"),
            (entry,),
        )
        .unwrap()
        .unwrap()
    };
    let with_item = |l: &lists::ListRecord, item: i64| {
        let mut e = l.record.clone();
        let mut row = e.new_row(LOOT.table, &[("entry", l.id as i64)]).unwrap();
        record::set_int(&mut row, "item", item);
        e.rows_mut(LOOT.table).push(row);
        e
    };

    // For all: the shared table changes in place, with the creature, in one entry.
    let hog = load(&mut c, &world, 10, 448).unwrap();
    let mut after = hog.record.clone();
    record::set_text(&mut after.rows_mut(TEMPLATE)[0], "name", "Hogger the Great");
    let table = lists::load(&mut c, &world, 10, &LOOT, 448).unwrap();
    assert_eq!(table.users.len(), 2);
    let save = AttachedSave { after: with_item(&table, 2), before: table, own: false, row: 0, column: "loot_id", owner: crate::records::lists::Owner::Creature, entry: 448, parent: None };
    let items = save_all(&mut h, &mut c, &world, 10, &hog, &after, &[save], &[]).unwrap();
    let id = h.record(&mut c, "Edit creature Hogger (448)", &items).unwrap();
    assert_eq!(loot_rows(&mut c, 448), vec![1, 2]);
    assert_eq!(h.list(50).len(), 1, "one history entry");
    h.undo(&mut c, id).unwrap();
    assert_eq!(loot_rows(&mut c, 448), vec![1]);
    let hog = load(&mut c, &world, 10, 448).unwrap();
    assert_eq!(record::text(&hog.record.rows(TEMPLATE)[0], "name"), "Hogger");

    // Just for Hogger: a copy under a new id (448 is taken: one past the highest), only
    // Hogger points at it, the shared table stays.
    let table = lists::load(&mut c, &world, 10, &LOOT, 448).unwrap();
    let save = AttachedSave { after: with_item(&table, 3), before: table, own: true, row: 0, column: "loot_id", owner: crate::records::lists::Owner::Creature, entry: 448, parent: None };
    let items =
        save_all(&mut h, &mut c, &world, 10, &hog, &hog.record.clone(), &[save], &[]).unwrap();
    h.record(&mut c, "Edit creature Hogger (448)", &items).unwrap();
    assert_eq!(column(&mut c, 448, "loot_id"), 449);
    assert_eq!(column(&mut c, 99, "loot_id"), 448);
    assert_eq!(loot_rows(&mut c, 448), vec![1]);
    assert_eq!(loot_rows(&mut c, 449), vec![1, 3]);

    // Weapons it didn't have: a set of its own, one past the highest.
    let gnoll = load(&mut c, &world, 10, 99).unwrap();
    let empty = lists::load(&mut c, &world, 10, &EQUIPMENT, 0).unwrap();
    assert!(empty.users.is_empty());
    let mut set = empty.record.clone();
    let mut row = set.new_row(EQUIPMENT.table, &[]).unwrap();
    record::set_int(&mut row, "item1", 1905);
    set.rows_mut(EQUIPMENT.table).push(row);
    let save = AttachedSave {
        before: empty,
        after: set,
        own: true,
        row: 0,
        column: "equipment_id",
        owner: crate::records::lists::Owner::Creature,
        entry: 99,
        parent: None,
    };
    let items =
        save_all(&mut h, &mut c, &world, 10, &gnoll, &gnoll.record.clone(), &[save], &[]).unwrap();
    h.record(&mut c, "Edit creature Gnoll (99)", &items).unwrap();
    assert_eq!(column(&mut c, 99, "equipment_id"), 701);
    let held: Option<u32> = c
        .exec_first(format!("SELECT `item1` FROM {w}.`creature_equip_template` WHERE `entry` = 701"), ())
        .unwrap();
    assert_eq!(held, Some(1905));

    // Same as / Nothing: only the id changes.
    let gnoll = load(&mut c, &world, 10, 99).unwrap();
    let mut after = gnoll.record.clone();
    record::set_int(&mut after.rows_mut(TEMPLATE)[0], "loot_id", 449);
    record::set_int(&mut after.rows_mut(TEMPLATE)[0], "equipment_id", 0);
    let items = save_all(&mut h, &mut c, &world, 10, &gnoll, &after, &[], &[]).unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    h.record(&mut c, "Edit creature Gnoll (99)", &items).unwrap();
    assert_eq!(column(&mut c, 99, "loot_id"), 449);
    assert_eq!(loot_rows(&mut c, 449), vec![1, 3]);

    // Names of shared lists are a file in the changes folder.
    lists::set_list_name(&root, "reference", 24000, " Gnoll drops ").unwrap();
    let names = lists::list_names(&root).unwrap();
    assert_eq!(names.get(&("reference".to_string(), 24000)).map(String::as_str), Some("Gnoll drops"));
    assert_eq!(lists::list_title(&names, &lists::REFERENCE, 24000), "Gnoll drops");
    assert_eq!(lists::list_title(&names, &lists::REFERENCE, 5), "Shared drop list 5");
    lists::set_list_name(&root, "reference", 24000, "").unwrap();
    assert!(lists::list_names(&root).unwrap().is_empty());
    assert!(!root.join(lists::NAMES_FILE).exists(), "no names, no file");

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

/// "Same as" another vendor's own items: on Save they move into a new shared list
/// (`npc_vendor_template`) and both vendors point at it, in one entry that undoes as one; a
/// vendor already using a shared list is refused.
#[test]
fn own_vendor_items_become_a_shared_list() {
    use crate::records::lists::{self, Promote, VENDOR, VENDOR_TEMPLATE};
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_cvw_{n}");
    let root = crate::testing::temp_dir("creature_vendor");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    for db in [&world] {
        c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        let w = q(db);
        c.query_drop(format!(
            "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                 DEFAULT '', `vendor_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                 PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
        ))
        .unwrap();
        for t in ["npc_vendor", "npc_vendor_template"] {
            c.query_drop(format!(
                "CREATE TABLE {w}.`{t}` (`entry` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `slot` SMALLINT NOT NULL DEFAULT 0, `item` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `maxcount` TINYINT UNSIGNED NOT NULL DEFAULT 0, `incrtime` INT \
                     UNSIGNED NOT NULL DEFAULT 0, `itemflags` INT UNSIGNED NOT NULL DEFAULT 0, \
                     `condition_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, PRIMARY KEY \
                     (`entry`, `item`)) ENGINE=MyISAM"
            ))
            .unwrap();
        }
    }
    let w = q(&world);
    for sql in [
        format!(
            "INSERT INTO {w}.`creature_template` (`entry`, `patch`, `name`, `vendor_id`) VALUES \
                 (100, 0, 'Brew', 0), (100, 5, 'Brew', 0), (200, 0, 'Ale', 0), (300, 0, 'Both', 7)"
        ),
        format!("INSERT INTO {w}.`npc_vendor` (`entry`, `slot`, `item`) VALUES (100, 0, 159), (100, 1, 1179), (300, 0, 5)"),
        format!("INSERT INTO {}.`npc_vendor_template` (`entry`, `item`) VALUES (20, 1)", q(&world)),
    ] {
        c.query_drop(sql).unwrap();
    }
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();
    let ids = |c: &mut Conn, table: &str, entry: u32| -> Vec<u32> {
        c.exec(format!("SELECT `item` FROM {w}.`{table}` WHERE `entry` = ? ORDER BY `item`"), (entry,))
            .unwrap()
    };
    let vendor_ids = |c: &mut Conn, entry: u32| -> Vec<u32> {
        c.exec(format!("SELECT `vendor_id` FROM {w}.`creature_template` WHERE `entry` = ? ORDER BY `patch`"), (entry,))
            .unwrap()
    };

    // Ale picks Brew's own items: a new shared list, one past the highest (21).
    let ale = load(&mut c, &world, 10, 200).unwrap();
    let p = Promote { own: &VENDOR, shared: &VENDOR_TEMPLATE, from: 100, row: 0 };
    let items = save_all(&mut h, &mut c, &world, 10, &ale, &ale.record.clone(), &[], std::slice::from_ref(&p)).unwrap();
    let id = h.record(&mut c, "Edit creature Ale (200)", &items).unwrap();
    assert_eq!(ids(&mut c, "npc_vendor_template", 21), vec![159, 1179]);
    assert!(ids(&mut c, "npc_vendor", 100).is_empty(), "Brew's own rows moved");
    assert_eq!(vendor_ids(&mut c, 100), vec![21, 21], "every patch row of Brew");
    assert_eq!(vendor_ids(&mut c, 200), vec![21]);
    let shared = lists::load(&mut c, &world, 10, &VENDOR_TEMPLATE, 21).unwrap();
    assert_eq!(shared.users.len(), 2);
    h.undo(&mut c, id).unwrap();
    assert_eq!(ids(&mut c, "npc_vendor", 100), vec![159, 1179]);
    assert!(ids(&mut c, "npc_vendor_template", 21).is_empty());
    assert_eq!(vendor_ids(&mut c, 100), vec![0, 0]);
    assert_eq!(vendor_ids(&mut c, 200), vec![0]);

    // One that already names a shared list can't give its own rows too.
    let p = Promote { from: 300, ..p };
    assert!(save_all(&mut h, &mut c, &world, 10, &ale, &ale.record.clone(), &[], &[p]).is_err());

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

/// A shared drop list opened under a loot box and changed "just for" this creature: a copy
/// under the next id, and the loot row now rolls the copy; the original stays.
#[test]
fn a_nested_copy_is_pointed_at_by_its_parent() {
    use crate::records::lists::{self, LOOT, REFERENCE, BY_ENTRY};
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_cnw_{n}");
    let root = crate::testing::temp_dir("creature_nested");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    for db in [&world] {
        c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        let w = q(db);
        c.query_drop(format!(
            "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                 DEFAULT '', `loot_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                 PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
        ))
        .unwrap();
        for t in ["creature_loot_template", "reference_loot_template"] {
            c.query_drop(format!(
                "CREATE TABLE {w}.`{t}` (`entry` MEDIUMINT UNSIGNED NOT \
                     NULL DEFAULT 0, `item` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `ChanceOrQuestChance` FLOAT NOT NULL DEFAULT 100, `groupid` TINYINT UNSIGNED \
                     NOT NULL DEFAULT 0, `mincountOrRef` MEDIUMINT NOT NULL DEFAULT 1, `maxcount` \
                     TINYINT UNSIGNED NOT NULL DEFAULT 1, `patch_min` TINYINT UNSIGNED NOT NULL \
                     DEFAULT 0, `patch_max` TINYINT UNSIGNED NOT NULL DEFAULT 10, PRIMARY KEY \
                     (`entry`, `item`, `groupid`, `patch_min`, `patch_max`)) ENGINE=MyISAM"
            ))
            .unwrap();
        }
    }
    let w = q(&world);
    for sql in [
        format!("INSERT INTO {w}.`creature_template` (`entry`, `name`, `loot_id`) VALUES (448, 'Hogger', 448), (99, 'Gnoll', 99)"),
        format!(
            "INSERT INTO {w}.`creature_loot_template` (`entry`, `item`, `mincountOrRef`) VALUES \
                 (448, 1, 1), (448, 24000, -24000), (99, 24000, -24000)"
        ),
        format!("INSERT INTO {w}.`reference_loot_template` (`entry`, `item`) VALUES (24000, 5)"),
    ] {
        c.query_drop(sql).unwrap();
    }
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();
    let items_of = |c: &mut Conn, table: &str, id: u32| -> Vec<u32> {
        c.exec(format!("SELECT `item` FROM {w}.`{table}` WHERE `entry` = ? ORDER BY `item`"), (id,))
            .unwrap()
    };
    let hog = load(&mut c, &world, 10, 448).unwrap();
    let table = lists::load(&mut c, &world, 10, &LOOT, 448).unwrap();
    let shared = lists::load(&mut c, &world, 10, &REFERENCE, 24000).unwrap();
    assert_eq!(shared.users.len(), 2, "both loot tables roll it");
    let mut more = shared.record.clone();
    let mut row = more.new_row(REFERENCE.table, &[("entry", 24000)]).unwrap();
    record::set_int(&mut row, "item", 6);
    more.rows_mut(REFERENCE.table).push(row);
    let nested = AttachedSave {
        before: shared,
        after: more,
        own: true,
        row: 0,
        column: BY_ENTRY,
        owner: crate::records::lists::Owner::Creature,
        entry: 448,
        parent: Some((LOOT.key, 448)),
    };
    let parent = AttachedSave {
        after: table.record.clone(),
        before: table,
        own: false,
        row: 0,
        column: "loot_id",
        owner: crate::records::lists::Owner::Creature,
        entry: 448,
        parent: None,
    };
    let items = save_all(&mut h, &mut c, &world, 10, &hog, &hog.record.clone(), &[nested, parent], &[]).unwrap();
    let id = h.record(&mut c, "Edit creature Hogger (448)", &items).unwrap();
    assert_eq!(items_of(&mut c, "reference_loot_template", 24001), vec![5, 6], "the copy");
    assert_eq!(items_of(&mut c, "reference_loot_template", 24000), vec![5], "the original stays");
    assert_eq!(items_of(&mut c, "creature_loot_template", 448), vec![1, 24001], "Hogger rolls the copy");
    assert_eq!(items_of(&mut c, "creature_loot_template", 99), vec![24000], "the Gnoll doesn't");
    let refs: Vec<i32> = c
        .exec(format!("SELECT `mincountOrRef` FROM {w}.`creature_loot_template` WHERE `entry` = 448 ORDER BY `item`"), ())
        .unwrap();
    assert_eq!(refs, vec![1, -24001]);
    h.undo(&mut c, id).unwrap();
    assert_eq!(items_of(&mut c, "creature_loot_template", 448), vec![1, 24000]);
    assert!(items_of(&mut c, "reference_loot_template", 24001).is_empty());

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}
