//! Tests of this folder's `mod.rs`, against a real MySQL/MariaDB: run only with `FORGE_TEST_DB` (see `testing.rs`).

use super::*;
use mysql::prelude::Queryable;
use crate::testing::test_db;

/// Load a quest, change its title, NPCs, translations and starting item, save it as one
/// entry, then undo it.
#[test]
fn a_quest_saves_and_undoes() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_questw_{n}");
    let root = crate::testing::temp_dir("quest");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    c.query_drop(format!("CREATE DATABASE {}", q(&world))).unwrap();
    let w = q(&world);
    for sql in [
        format!(
            "CREATE TABLE {w}.`quest_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `Title` TEXT, \
                 `QuestLevel` SMALLINT NOT NULL DEFAULT 1, `RewXP` INT UNSIGNED NOT NULL \
                 DEFAULT 0, PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
        ),
        format!(
            "CREATE TABLE {w}.`creature_questrelation` (`id` MEDIUMINT UNSIGNED NOT NULL, \
                 `quest` MEDIUMINT UNSIGNED NOT NULL, `patch_min` TINYINT UNSIGNED NOT NULL \
                 DEFAULT 0, `patch_max` TINYINT UNSIGNED NOT NULL DEFAULT 10, \
                 PRIMARY KEY (`id`, `quest`)) ENGINE=MyISAM"
        ),
        format!(
            "CREATE TABLE {w}.`locales_quest` (`entry` MEDIUMINT UNSIGNED NOT NULL \
                 PRIMARY KEY, `Title_loc2` TEXT) ENGINE=MyISAM"
        ),
        format!(
            "CREATE TABLE {w}.`item_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `start_quest` MEDIUMINT \
                 UNSIGNED NOT NULL DEFAULT 0, PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
        ),
        format!(
            "INSERT INTO {w}.`quest_template` VALUES (7, 0, 'Old title', 4, 100), \
                 (7, 5, 'Kobold Camp Cleanup', 5, 170)"
        ),
        format!("INSERT INTO {w}.`creature_questrelation` VALUES (197, 7, 0, 10)"),
        format!("INSERT INTO {w}.`item_template` VALUES (1307, 0, 0)"),
    ] {
        c.query_drop(sql).unwrap();
    }
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

    let before = load(&mut c, &world, 10, 7).unwrap();
    let eff = before.effective().unwrap();
    assert_eq!(record::int(&before.record.rows("quest_template")[eff], "patch"), 5);
    assert_eq!(before.record.rows("creature_questrelation").len(), 1);
    assert!(before.item_starters.is_empty());

    let mut after = before.record.clone();
    record::set_text(&mut after.rows_mut("quest_template")[eff], "Title", "Kobolds");
    let rel = after
        .new_row("creature_questrelation", &[("id", 823), ("quest", 7)])
        .unwrap();
    after.rows_mut("creature_questrelation").clear();
    after.rows_mut("creature_questrelation").push(rel);
    let mut loc = after.new_row("locales_quest", &[("entry", 7)]).unwrap();
    record::set_text(&mut loc, "Title_loc2", "Kobolds (fr)");
    after.rows_mut("locales_quest").push(loc);
    let items = save_items(&mut h, &mut c, &before, &after, &[1307]).unwrap();
    // Title update, relation delete + insert, translation insert, item update.
    assert_eq!(items.len(), 5, "{items:?}");
    h.record(&mut c, "Edit quest Kobolds (7)", &items).unwrap();

    let saved = load(&mut c, &world, 10, 7).unwrap();
    assert_eq!(record::text(&saved.record.rows("quest_template")[eff], "Title"), "Kobolds");
    assert_eq!(record::text(&saved.record.rows("quest_template")[0], "Title"), "Old title");
    let ids: Vec<i64> = saved
        .record
        .rows("creature_questrelation")
        .iter()
        .map(|r| record::int(r, "id"))
        .collect();
    assert_eq!(ids, vec![823]);
    assert_eq!(saved.record.rows("locales_quest").len(), 1);
    assert_eq!(saved.item_starters, vec![1307]);
    // Saving what's there changes nothing.
    let again = save_items(&mut h, &mut c, &saved, &saved.record, &[1307]).unwrap();
    assert!(again.is_empty(), "{again:?}");

    h.undo(&mut c, 1).unwrap();
    let undone = load(&mut c, &world, 10, 7).unwrap();
    assert_eq!(undone.record.parts, before.record.parts);
    assert!(undone.item_starters.is_empty());

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

/// The wizard's quest: the next free id across both databases, its rows, the quest-giver
/// flag on the template row the server uses, and undo.
#[test]
fn a_new_quest_is_added_and_undone() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_nqw_{n}");
    let root = crate::testing::temp_dir("newquest");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    let w = q(&world);
    c.query_drop(format!("CREATE DATABASE {w}")).unwrap();
    c.query_drop(format!(
        "CREATE TABLE {w}.`quest_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
             `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `Title` TEXT, `Details` TEXT, \
             `Method` TINYINT UNSIGNED NOT NULL DEFAULT 2, `QuestLevel` SMALLINT NOT NULL \
             DEFAULT 1, `ReqCreatureOrGOId1` MEDIUMINT NOT NULL DEFAULT 0, \
             `ReqCreatureOrGOCount1` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
             PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
    ))
    .unwrap();
    for t in ["creature_questrelation", "creature_involvedrelation"] {
        c.query_drop(format!(
            "CREATE TABLE {w}.`{t}` (`id` MEDIUMINT UNSIGNED NOT NULL, \
                 `quest` MEDIUMINT UNSIGNED NOT NULL, `patch_min` TINYINT UNSIGNED NOT NULL \
                 DEFAULT 0, `patch_max` TINYINT UNSIGNED NOT NULL DEFAULT 10, \
                 PRIMARY KEY (`id`, `quest`)) ENGINE=MyISAM"
        ))
        .unwrap();
    }
    c.query_drop(format!(
        "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
             `patch` TINYINT UNSIGNED NOT NULL, `npc_flags` INT UNSIGNED NOT NULL DEFAULT 0, \
             PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
    ))
    .unwrap();
    c.query_drop(format!(
        "CREATE TABLE {w}.`item_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
             `patch` TINYINT UNSIGNED NOT NULL, `start_quest` MEDIUMINT UNSIGNED NOT NULL \
             DEFAULT 0, PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
    ))
    .unwrap();
    c.query_drop(format!("INSERT INTO {w}.`creature_template` VALUES (197, 0, 0), (197, 5, 1)"))
        .unwrap();
    c.query_drop(format!("INSERT INTO {w}.`quest_template` (`entry`, `Title`) VALUES (7, 'A')"))
        .unwrap();
    c.query_drop(format!(
        "INSERT INTO {}.`quest_template` (`entry`, `Title`) VALUES (20, 'B')",
        q(&world)
    ))
    .unwrap();
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

    let entry = next_quest_entry(&mut c, &world).unwrap();
    assert_eq!(entry, 21);
    let mut nq = NewQuest {
        entry,
        title: "Kobold Camp Cleanup".into(),
        level: 4,
        min_level: 1,
        giver: (false, 197),
        ender: (false, 197),
        make_giver: true,
        kills: vec![(6, 10)],
        details: "Clear them out, $N.".into(),
        ..Default::default()
    };
    // Taken ids are refused.
    for taken in [7, 20] {
        let mut t = nq.clone();
        t.entry = taken;
        assert!(new_quest(&mut c, &world, 10, &t).is_err());
    }
    let items = new_quest(&mut c, &world, 10, &nq).unwrap();
    // The quest, who gives it, who takes it, the flag.
    assert_eq!(items.len(), 4, "{items:?}");
    h.record(&mut c, "Add quest Kobold Camp Cleanup (21)", &items).unwrap();

    let added = load(&mut c, &world, 10, 21).unwrap();
    let row = &added.record.rows("quest_template")[0];
    assert_eq!(record::text(row, "Title"), "Kobold Camp Cleanup");
    assert_eq!(record::int(row, "ReqCreatureOrGOId1"), 6);
    assert_eq!(record::int(row, "ReqCreatureOrGOCount1"), 10);
    assert_eq!(record::int(row, "Method"), 2);
    assert_eq!(added.record.rows("creature_questrelation").len(), 1);
    assert_eq!(added.record.rows("creature_involvedrelation").len(), 1);
    let flags = |c: &mut Conn| -> Vec<(u32, u32)> {
        c.query(format!(
            "SELECT `patch`, `npc_flags` FROM {w}.`creature_template` ORDER BY `patch`"
        ))
        .unwrap()
    };
    // Only the row the server uses (patch 5) gets the flag.
    assert_eq!(flags(&mut c), vec![(0, 0), (5, 3)]);
    // Already a quest giver: no flag change the second time.
    nq.entry = 22;
    assert_eq!(new_quest(&mut c, &world, 10, &nq).unwrap().len(), 3);

    h.undo(&mut c, 1).unwrap();
    assert!(load(&mut c, &world, 10, 21).is_err());
    assert_eq!(flags(&mut c), vec![(0, 0), (5, 1)]);

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    let _ = std::fs::remove_dir_all(&root);
}
