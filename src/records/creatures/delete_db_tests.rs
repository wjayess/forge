//! Tests of `delete.rs`, against a real MySQL/MariaDB: run only with `FORGE_TEST_DB` (see `testing.rs`).

use super::*;
use crate::changes::history::History;
use crate::testing::test_db;

/// A creature with a list of its own and a shared one: the delete takes only its own (the
/// shared one is kept and named), the rows about it go, one undo brings it all back; its
/// spawns go with it; a quest's kill objective waits for the red Confirm.
#[test]
fn delete_keeps_what_others_use() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_cdw_{n}");
    let root = crate::testing::temp_dir("creature_delete");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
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
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();
    let rows = |c: &mut Conn, table: &str, column: &str, id: u32| -> u64 {
        c.exec_first(format!("SELECT COUNT(*) FROM {w}.`{table}` WHERE `{column}` = ?"), (id,))
            .unwrap()
            .unwrap()
    };

    let p = plan(&mut c, &world, &root, 10, 448).unwrap();
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);
    assert_eq!(p.lists.len(), 2);
    let loot = p.lists.iter().find(|l| l.kind.key == lists::LOOT.key).unwrap();
    assert!(loot.shared_with.is_empty(), "{loot:?}");
    let equip = p.lists.iter().find(|l| l.kind.key == lists::EQUIPMENT.key).unwrap();
    assert_eq!(equip.shared_with, vec!["Gnoll (99)".to_string()]);
    assert_eq!(p.kept().len(), 1);
    assert!(p.notes.iter().any(|n| n.contains("Hunt (10)")), "{:?}", p.notes);

    let items = items(&mut c, &world, &p, false).unwrap();
    let id = h.record(&mut c, "Delete creature Hogger (448)", &items).unwrap();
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

    // Its spawns go with it.
    let p = plan(&mut c, &world, &root, 10, 500).unwrap();
    assert_eq!(p.spawns, 1);
    let items = super::items(&mut c, &world, &p, false).unwrap();
    let id = h.record(&mut c, "Delete creature Spawned (500)", &items).unwrap();
    assert_eq!(rows(&mut c, "creature", "id", 500), 0);
    h.undo(&mut c, id).unwrap();
    assert_eq!(rows(&mut c, "creature", "id", 500), 1);

    // A kill objective: only with the red Confirm, which takes the objective out.
    let p = plan(&mut c, &world, &root, 10, 600).unwrap();
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);
    assert!(p.fixable.iter().any(|b| b.contains("Hunt (10)")), "{:?}", p.fixable);
    assert!(super::items(&mut c, &world, &p, false).is_err());
    let items = super::items(&mut c, &world, &p, true).unwrap();
    h.record(&mut c, "Delete creature Target (600)", &items).unwrap();
    assert_eq!(rows(&mut c, "quest_template", "ReqCreatureOrGOId2", 600), 0);
    assert_eq!(rows(&mut c, "quest_template", "entry", 10), 1, "the quest stays");

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

/// What deleting a few creatures would do, and how long the check takes
/// (reads only). `cargo test --release real_plans -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_plans() {
    let Some(mut c) = test_db() else { return };
    for entry in [448u32, 1, 6, 3100, 15263] {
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
