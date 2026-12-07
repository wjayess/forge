//! Tests of `delete.rs`.

use super::*;
use crate::changes::history::History;
use crate::testing::test_db;

/// The real tables' shapes (copied from `mangos`), a few items: one with its own contents
/// and disenchant table, two sharing a disenchant table, and one each blocked by a creature's
/// loot, a vendor, a quest reward and a crafting spell (a class-mask `effectItemType`
/// doesn't count). "Item and its lists" takes only its own table; one undo brings it all
/// back. `FORGE_TEST_DB=… cargo test --release items::delete`.
#[test]
fn delete_blocks_and_keeps_what_others_use() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_idw_{n}");
    let root = crate::testing::temp_dir("item_delete");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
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
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();
    let rows = |c: &mut Conn, table: &str, column: &str, id: u32| -> u64 {
        c.exec_first(format!("SELECT COUNT(*) FROM {w}.`{table}` WHERE `{column}` = ?"), (id,))
            .unwrap()
            .unwrap()
    };

    // Blocked: a crafting spell.
    let p = plan(&mut c, &world, &root, None, 10, 106).unwrap();
    assert!(p.blockers.iter().any(|b| b.contains("Make Thing (7) makes it")), "{:?}", p.blockers);
    assert!(items(&mut c, &world, &p, true).is_err());
    // the red Confirm: a creature's loot row, a vendor's row, a quest's reward slot.
    for (entry, says) in [
        (103, "Kill loot table 7"),
        (104, "Trader (9) sells it"),
        (105, "Reward of Quest Win it (11)"),
    ] {
        let p = plan(&mut c, &world, &root, None, 10, entry).unwrap();
        assert!(p.blockers.is_empty(), "{entry}: {:?}", p.blockers);
        assert!(p.fixable.iter().any(|b| b.contains(says)), "{entry}: {:?}", p.fixable);
        assert!(items(&mut c, &world, &p, false).is_err());
    }
    let p = plan(&mut c, &world, &root, None, 10, 105).unwrap();
    let its = items(&mut c, &world, &p, true).unwrap();
    let id = h.record(&mut c, "Delete item Reward (105)", &its).unwrap();
    assert_eq!(rows(&mut c, "quest_template", "RewItemId2", 105), 0);
    assert_eq!(rows(&mut c, "quest_template", "entry", 11), 1, "the quest stays");
    h.undo(&mut c, id).unwrap();
    assert_eq!(rows(&mut c, "quest_template", "RewItemId2", 105), 1);
    // A talent's class mask in effectItemType isn't the item; a shared drop list's row
    // (mincountOrRef < 0) isn't either.
    let p = plan(&mut c, &world, &root, None, 10, 107).unwrap();
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);

    // Its own contents and disenchant table go; a shared one stays. The quest it starts
    // has no one else: a note.
    let p = plan(&mut c, &world, &root, None, 10, 100).unwrap();
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);
    assert_eq!(p.lists.len(), 1);
    assert!(p.lists[0].shared_with.is_empty(), "{:?}", p.lists);
    assert!(p.notes.iter().any(|n| n.contains("Open it (10)")), "{:?}", p.notes);
    let shared = plan(&mut c, &world, &root, None, 10, 101).unwrap();
    assert_eq!(shared.lists[0].shared_with.len(), 1, "{:?}", shared.lists);

    let its = items(&mut c, &world, &p, false).unwrap();
    let id = h.record(&mut c, "Delete item Own Box (100)", &its).unwrap();
    assert_eq!(rows(&mut c, "item_template", "entry", 100), 0);
    assert_eq!(rows(&mut c, "item_loot_template", "entry", 100), 0);
    assert_eq!(rows(&mut c, "locales_item", "entry", 100), 0);
    assert_eq!(rows(&mut c, "disenchant_loot_template", "entry", 50), 0);
    assert_eq!(rows(&mut c, "disenchant_loot_template", "entry", 60), 1, "shared: kept");
    h.undo(&mut c, id).unwrap();
    assert_eq!(rows(&mut c, "item_template", "entry", 100), 1);
    assert_eq!(rows(&mut c, "item_loot_template", "entry", 100), 2);
    assert_eq!(rows(&mut c, "disenchant_loot_template", "entry", 50), 1);

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

/// What deleting a few real items would do, and how long the check takes (reads only).
/// `cargo test --release real_item_plans -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_item_plans() {
    let Some(mut c) = test_db() else { return };
    for entry in [2589u32, 19019, 6948, 5571, 2770, 17] {
        let t = std::time::Instant::now();
        match plan(&mut c, "mangos", Path::new(""), Some("characters"), 10, entry) {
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
    let cat = crate::client::catalog::Catalogs {
        locks: std::collections::HashMap::from([
            (5, vec![crate::client::catalog::LockCase::Item(100), crate::client::catalog::LockCase::Skill(1, 25)]),
            (6, vec![crate::client::catalog::LockCase::Skill(2, 0)]),
        ]),
        ..Default::default()
    };
    let b = lock_blockers(&cat, 100);
    assert_eq!(b.len(), 1);
    assert!(b[0].starts_with("Lock 5 "));
    assert!(lock_blockers(&cat, 101).is_empty());
}
