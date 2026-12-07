//! Tests of `delete.rs`.

use super::*;
use crate::changes::history::History;
use crate::testing::test_db;

/// The real tables' shapes (copied from `mangos`), a few objects: one with loot of its own,
/// two sharing one, and one each blocked by a spawn, a linked trap, a summoning spell and a
/// "use object" objective. "Object and its lists" takes only its own loot; one undo brings
/// it all back. `FORGE_TEST_DB=… cargo test --release gameobjects::delete`.
#[test]
fn delete_blocks_and_keeps_what_others_use() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_gdw_{n}");
    let root = crate::testing::temp_dir("go_delete");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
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
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();
    let rows = |c: &mut Conn, table: &str, column: &str, id: u32| -> u64 {
        c.exec_first(format!("SELECT COUNT(*) FROM {w}.`{table}` WHERE `{column}` = ?"), (id,))
            .unwrap()
            .unwrap()
    };

    // Blocked: a summoning spell.
    let p = plan(&mut c, &world, &root, 10, 106).unwrap();
    assert!(p.blockers.iter().any(|b| b.contains("Make Thing (7)")), "{:?}", p.blockers);
    assert!(items(&mut c, &world, &p, true).is_err());

    // the red Confirm: a lever's linked trap is cleared, a "use object" objective goes.
    for (entry, says) in [(104, "Lever (105)"), (107, "Use objective for Quest Use it (11)")] {
        let p = plan(&mut c, &world, &root, 10, entry).unwrap();
        assert!(p.blockers.is_empty(), "{entry}: {:?}", p.blockers);
        assert!(p.fixable.iter().any(|b| b.contains(says)), "{entry}: {:?}", p.fixable);
        assert!(items(&mut c, &world, &p, false).is_err());
        assert!(items(&mut c, &world, &p, true).is_ok());
    }
    let p = plan(&mut c, &world, &root, 10, 104).unwrap();
    let its = items(&mut c, &world, &p, true).unwrap();
    let id = h.record(&mut c, "Delete gameobject Trap (104)", &its).unwrap();
    assert_eq!(rows(&mut c, "gameobject_template", "data12", 104), 0, "the lever's trap cleared");
    assert_eq!(rows(&mut c, "gameobject_template", "entry", 105), 1, "the lever stays");
    h.undo(&mut c, id).unwrap();
    assert_eq!(rows(&mut c, "gameobject_template", "data12", 104), 1);

    // Its spawns go with it.
    let p = plan(&mut c, &world, &root, 10, 103).unwrap();
    assert_eq!(p.spawns, 1);
    let its = items(&mut c, &world, &p, false).unwrap();
    let id = h.record(&mut c, "Delete gameobject Spawned (103)", &its).unwrap();
    assert_eq!(rows(&mut c, "gameobject", "id", 103), 0);
    h.undo(&mut c, id).unwrap();
    assert_eq!(rows(&mut c, "gameobject", "id", 103), 1);

    // Its own loot goes; a shared one stays.
    let p = plan(&mut c, &world, &root, 10, 100).unwrap();
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);
    assert_eq!(p.lists.len(), 1);
    assert!(p.lists[0].shared_with.is_empty(), "{:?}", p.lists);
    assert!(p.notes.iter().any(|n| n.contains("Open it (10)")), "{:?}", p.notes);
    let shared = plan(&mut c, &world, &root, 10, 101).unwrap();
    assert_eq!(shared.lists[0].shared_with.len(), 1, "{:?}", shared.lists);
    assert_eq!(shared.kept().len(), 1);

    let its = items(&mut c, &world, &p, false).unwrap();
    let id = h.record(&mut c, "Delete gameobject Own Chest (100)", &its).unwrap();
    assert_eq!(rows(&mut c, "gameobject_template", "entry", 100), 0);
    assert_eq!(rows(&mut c, "gameobject_loot_template", "entry", 100), 0);
    assert_eq!(rows(&mut c, "locales_gameobject", "entry", 100), 0);
    assert_eq!(rows(&mut c, "gameobject_questrelation", "id", 100), 0);
    assert_eq!(rows(&mut c, "gameobject_loot_template", "entry", 200), 1, "shared: kept");
    h.undo(&mut c, id).unwrap();
    assert_eq!(rows(&mut c, "gameobject_template", "entry", 100), 1);
    assert_eq!(rows(&mut c, "gameobject_loot_template", "entry", 100), 2);
    assert_eq!(rows(&mut c, "locales_gameobject", "entry", 100), 1);

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

/// What deleting a few real objects would do, and how long the check takes (reads only).
/// `cargo test --release real_go_plans -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_go_plans() {
    let Some(mut c) = test_db() else { return };
    for entry in [2843u32, 1731, 176213, 179697, 20992, 1617] {
        let t = std::time::Instant::now();
        match plan(&mut c, "mangos", Path::new(""), 10, entry) {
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
