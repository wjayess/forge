//! Tests of `spawns.rs`, against a real MySQL/MariaDB: run only with `FORGE_TEST_DB` (see `testing.rs`).

use mysql::prelude::Queryable;

use super::*;
use crate::testing::test_db;
use crate::changes::history::History;

fn num(conn: &mut Conn, sql: &str) -> Vec<f64> {
    let row = read_rows(conn, sql, vec![]).unwrap().remove(0);
    row.iter().map(|(_, v)| match v {
        Value::Float(f) => *f as f64,
        Value::Double(d) => *d,
        Value::Int(i) => *i as f64,
        Value::UInt(u) => *u as f64,
        _ => f64::NAN,
    })
    .collect()
}

#[test]
fn a_move_takes_the_path_and_undoes() {
    let Some(mut conn) = test_db() else { return };
    let world = "forge_test_move_w";
    conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(world))).unwrap();
    conn.query_drop(format!("CREATE DATABASE {}", q(world))).unwrap();
    for sql in [
        "CREATE TABLE {w}.`creature` (`guid` INT UNSIGNED NOT NULL PRIMARY KEY, \
             `position_x` FLOAT NOT NULL, `position_y` FLOAT NOT NULL, \
             `position_z` FLOAT NOT NULL, `orientation` FLOAT NOT NULL) ENGINE=MyISAM",
        "CREATE TABLE {w}.`creature_movement` (`id` INT UNSIGNED NOT NULL, \
             `point` MEDIUMINT UNSIGNED NOT NULL, `position_x` FLOAT NOT NULL, \
             `position_y` FLOAT NOT NULL, `position_z` FLOAT NOT NULL, \
             `orientation` FLOAT NOT NULL DEFAULT 100, PRIMARY KEY (`id`, `point`)) ENGINE=MyISAM",
        "CREATE TABLE {w}.`gameobject` (`guid` INT UNSIGNED NOT NULL PRIMARY KEY, \
             `position_x` FLOAT NOT NULL, `position_y` FLOAT NOT NULL, \
             `position_z` FLOAT NOT NULL, `orientation` FLOAT NOT NULL, \
             `rotation0` FLOAT NOT NULL, `rotation1` FLOAT NOT NULL, \
             `rotation2` FLOAT NOT NULL, `rotation3` FLOAT NOT NULL) ENGINE=MyISAM",
        "INSERT INTO {w}.`creature` VALUES (7, 100, 200, 10, 1), (8, 0, 0, 0, 0)",
        "INSERT INTO {w}.`creature_movement` VALUES (7, 1, 110, 200, 10, 100), \
             (7, 2, 110, 210, 11, 100), (8, 1, 5, 5, 5, 100)",
        "INSERT INTO {w}.`gameobject` VALUES (9, 1, 2, 3, 0, 0, 0, 0, 1)",
    ] {
        conn.query_drop(sql.replace("{w}", &q(world))).unwrap();
    }
    let root = crate::testing::temp_dir("move");
    let mut h = History::new(world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

    // Moved without turning (facing 1 as before), so the path only shifts; a turn's effect
    // on it is `waypoints_turn_about_the_old_spot_then_move`'s.
    let to = Placement {
        pos: [103.0, 196.0, 12.0],
        orientation: 1.0,
        rotation: None,
    };
    let items = move_spawn(&mut conn, world, SpawnKind::Creature, 7, &to, true).unwrap();
    // The spawn and its two waypoints; guid 8's path stays.
    assert_eq!(items.len(), 3);
    let id = h.record(&mut conn, "Move", &items).unwrap();
    let w = q(world);
    assert_eq!(
        num(&mut conn, &format!("SELECT * FROM {w}.`creature` WHERE `guid` = 7")),
        vec![7.0, 103.0, 196.0, 12.0, 1.0]
    );
    assert_eq!(
        num(
            &mut conn,
            &format!("SELECT * FROM {w}.`creature_movement` WHERE `id` = 7 AND `point` = 2")
        ),
        vec![7.0, 2.0, 113.0, 206.0, 13.0, 100.0]
    );
    assert_eq!(
        num(&mut conn, &format!("SELECT * FROM {w}.`creature_movement` WHERE `id` = 8")),
        vec![8.0, 1.0, 5.0, 5.0, 5.0, 100.0]
    );
    // Without the path, only the spawn moves; the same spot again is no change.
    let items = move_spawn(&mut conn, world, SpawnKind::Creature, 7, &to, false).unwrap();
    assert!(items.is_empty());

    h.undo(&mut conn, id).unwrap();
    assert_eq!(
        num(&mut conn, &format!("SELECT * FROM {w}.`creature` WHERE `guid` = 7")),
        vec![7.0, 100.0, 200.0, 10.0, 1.0]
    );
    assert_eq!(
        num(
            &mut conn,
            &format!("SELECT * FROM {w}.`creature_movement` WHERE `id` = 7 AND `point` = 2")
        ),
        vec![7.0, 2.0, 110.0, 210.0, 11.0, 100.0]
    );
    assert_eq!(h.entry_rows(&mut conn, id).unwrap()[0].0, "creature");

    // A gameobject's rotation is written with its facing; a wrapped facing is stored in range.
    let half = std::f32::consts::FRAC_PI_4;
    let to = Placement {
        pos: [1.0, 2.0, 3.0],
        orientation: std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU,
        rotation: Some([0.0, 0.0, half.sin(), half.cos()]),
    };
    let items = move_spawn(&mut conn, world, SpawnKind::GameObject, 9, &to, true).unwrap();
    h.record(&mut conn, "Turn", &items).unwrap();
    let got = num(&mut conn, &format!("SELECT * FROM {w}.`gameobject` WHERE `guid` = 9"));
    assert!((got[4] - std::f64::consts::FRAC_PI_2).abs() < 1e-5, "{got:?}");
    assert!((got[7] - half.sin() as f64).abs() < 1e-6);
    assert!((got[8] - half.cos() as f64).abs() < 1e-6);

    conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(world))).unwrap();
    let _ = std::fs::remove_dir_all(root);
}
/// VMaNGOS' own `creature` and `gameobject` columns, so the typed defaults are checked
/// against the real shapes.
const CREATURE_DDL: &str = "CREATE TABLE {w}.`creature` (\
        `guid` int(10) unsigned NOT NULL AUTO_INCREMENT, `id` mediumint(8) unsigned NOT NULL DEFAULT 0, \
        `id2` mediumint(8) unsigned NOT NULL DEFAULT 0, `id3` mediumint(8) unsigned NOT NULL DEFAULT 0, \
        `id4` mediumint(8) unsigned NOT NULL DEFAULT 0, `id5` mediumint(8) unsigned NOT NULL DEFAULT 0, \
        `map` smallint(5) unsigned NOT NULL DEFAULT 0, `position_x` float NOT NULL DEFAULT 0, \
        `position_y` float NOT NULL DEFAULT 0, `position_z` float NOT NULL DEFAULT 0, \
        `orientation` float NOT NULL DEFAULT 0, `spawntimesecsmin` int(10) unsigned NOT NULL DEFAULT 120, \
        `spawntimesecsmax` int(10) unsigned NOT NULL DEFAULT 120, `wander_distance` float NOT NULL DEFAULT 5, \
        `health_percent` float NOT NULL DEFAULT 100, `mana_percent` float unsigned NOT NULL DEFAULT 100, \
        `movement_type` tinyint(3) unsigned NOT NULL DEFAULT 0, `spawn_flags` int(10) unsigned NOT NULL DEFAULT 0, \
        `visibility_mod` float NOT NULL DEFAULT 0, `patch_min` tinyint(3) unsigned NOT NULL DEFAULT 0, \
        `patch_max` tinyint(3) unsigned NOT NULL DEFAULT 10, PRIMARY KEY (`guid`)) ENGINE=MyISAM";
const GAMEOBJECT_DDL: &str = "CREATE TABLE {w}.`gameobject` (\
        `guid` int(10) unsigned NOT NULL AUTO_INCREMENT, `id` mediumint(8) unsigned NOT NULL DEFAULT 0, \
        `map` smallint(5) unsigned NOT NULL DEFAULT 0, `position_x` float NOT NULL DEFAULT 0, \
        `position_y` float NOT NULL DEFAULT 0, `position_z` float NOT NULL DEFAULT 0, \
        `orientation` float NOT NULL DEFAULT 0, `rotation0` float NOT NULL DEFAULT 0, \
        `rotation1` float NOT NULL DEFAULT 0, `rotation2` float NOT NULL DEFAULT 0, \
        `rotation3` float NOT NULL DEFAULT 0, `spawntimesecsmin` int(11) NOT NULL DEFAULT 0, \
        `spawntimesecsmax` int(11) NOT NULL DEFAULT 0, `animprogress` tinyint(3) unsigned NOT NULL DEFAULT 0, \
        `state` tinyint(3) unsigned NOT NULL DEFAULT 0, `spawn_flags` int(10) unsigned NOT NULL DEFAULT 0, \
        `visibility_mod` float NOT NULL DEFAULT 0, `patch_min` tinyint(3) unsigned NOT NULL DEFAULT 0, \
        `patch_max` tinyint(3) unsigned NOT NULL DEFAULT 10, PRIMARY KEY (`guid`)) ENGINE=MyISAM";

#[test]
fn an_added_spawn_takes_the_next_guid_and_undoes() {
    let Some(mut conn) = test_db() else { return };
    let world = "forge_test_add_w";
    conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(world))).unwrap();
    for db in [world] {
        conn.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        for ddl in [CREATURE_DDL, GAMEOBJECT_DDL] {
            conn.query_drop(ddl.replace("{w}", &q(db))).unwrap();
        }
    }
    conn.query_drop(format!("INSERT INTO {}.`creature` (`guid`, `id`) VALUES (40, 1)", q(world)))
        .unwrap();
    conn.query_drop(format!("INSERT INTO {}.`creature` (`guid`, `id`) VALUES (41, 1)", q(world)))
        .unwrap();
    let root = crate::testing::temp_dir("add");
    let mut h = History::new(world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

    // Creature: one past the highest guid; random movement wanders 5 yd.
    let guid = next_guid(&mut conn, world, SpawnKind::Creature).unwrap();
    assert_eq!(guid, 42);
    let new = NewSpawn {
        kind: SpawnKind::Creature,
        entry: 448,
        map: 1,
        at: Placement {
            pos: [10.5, -20.25, 3.0],
            orientation: -1.0,
            rotation: None,
        },
        movement_type: 1,
    };
    let items = add_spawn(&mut conn, world, guid, &new).unwrap();
    let id = h.record(&mut conn, "Add", &items).unwrap();
    let w = q(world);
    let got = num(&mut conn, &format!("SELECT * FROM {w}.`creature` WHERE `guid` = 42"));
    let facing = (std::f32::consts::TAU - 1.0) as f64;
    let want = [
        42.0, 448.0, 0.0, 0.0, 0.0, 0.0, 1.0, 10.5, -20.25, 3.0, facing, 300.0, 300.0, 5.0,
        100.0, 100.0, 1.0, 0.0, 0.0, 0.0, 10.0,
    ];
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-5, "{got:?}");
    }
    // The stored row is exactly what the history wrote: undo and redo go through.
    h.undo(&mut conn, id).unwrap();
    assert!(read_rows(&mut conn, &format!("SELECT * FROM {w}.`creature` WHERE `guid` = 42"), vec![])
        .unwrap()
        .is_empty());
    h.redo(&mut conn, id).unwrap();

    // Gameobject: the rotation the server derives from the facing.
    let guid = next_guid(&mut conn, world, SpawnKind::GameObject).unwrap();
    assert_eq!(guid, 1);
    let new = NewSpawn {
        kind: SpawnKind::GameObject,
        entry: 1731,
        map: 0,
        at: Placement {
            pos: [1.0, 2.0, 3.0],
            orientation: std::f32::consts::FRAC_PI_2,
            rotation: None,
        },
        movement_type: 0,
    };
    let items = add_spawn(&mut conn, world, guid, &new).unwrap();
    let id = h.record(&mut conn, "Add", &items).unwrap();
    let got = num(&mut conn, &format!("SELECT * FROM {w}.`gameobject` WHERE `guid` = 1"));
    let half = std::f64::consts::FRAC_PI_4;
    assert!((got[9] - half.sin()).abs() < 1e-6 && (got[10] - half.cos()).abs() < 1e-6);
    assert_eq!(&got[11..15], &[0.0, 0.0, 100.0, 1.0]);
    h.undo(&mut conn, id).unwrap();

    conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(world))).unwrap();
    let _ = std::fs::remove_dir_all(root);
}
