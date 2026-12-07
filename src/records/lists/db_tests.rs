//! Tests of this folder's `mod.rs`, against a real MySQL/MariaDB: run only with `FORGE_TEST_DB` (see `testing.rs`).

use super::*;

#[test]
fn a_user_is_its_owner_only() {
    let chest = User::Object(2843, "Battered Chest".into());
    assert!(chest.is(Owner::Object, 2843));
    assert!(!chest.is(Owner::Creature, 2843), "a creature with the same entry is another");
    assert!(!chest.is(Owner::Object, 2844));
    assert!(!User::List("reference", 2843).is(Owner::Object, 2843));
}
use crate::testing::test_db;

/// A loot table's users and index, an edit, a copy to a new table, and trainer rows matched
/// by their unique key (the table has no primary key).
#[test]
fn lists_load_index_save_and_copy() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_liw_{n}");
    let root = crate::testing::temp_dir("lists");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    for db in [&world] {
        c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        let w = q(db);
        for sql in [
            format!(
                "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                     DEFAULT '', `loot_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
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
                "CREATE TABLE {w}.`reference_loot_template` LIKE {w}.`creature_loot_template`"
            ),
            format!(
                "CREATE TABLE {w}.`npc_trainer` (`entry` MEDIUMINT UNSIGNED NOT NULL DEFAULT \
                     0, `spell` SMALLINT UNSIGNED NOT NULL DEFAULT 0, `spellcost` INT UNSIGNED NOT \
                     NULL DEFAULT 0, `build_max` SMALLINT UNSIGNED NOT NULL DEFAULT 5875, UNIQUE \
                     KEY `entry_spell` (`entry`, `spell`, `build_max`)) ENGINE=MyISAM"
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
        format!(
            "INSERT INTO {w}.`creature_loot_template` (`entry`, `item`, `mincountOrRef`) \
                 VALUES (448, 1, 1), (448, 24000, -24000)"
        ),
        format!("INSERT INTO {w}.`reference_loot_template` (`entry`, `item`) VALUES (24000, 5)"),
        format!("INSERT INTO {w}.`npc_trainer` VALUES (448, 10, 100, 5875)"),
    ] {
        c.query_drop(sql).unwrap();
    }
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

    let loot = load(&mut c, &world, 10, &LOOT, 448).unwrap();
    assert_eq!(loot.record.rows(LOOT.table).len(), 2);
    assert_eq!(
        loot.users,
        vec![User::Creature(99, "Gnoll".into()), User::Creature(448, "Hogger".into())]
    );
    assert_eq!(loot.references.get(&24000).map(Vec::len), Some(1));
    let idx = index(&mut c, &world, 10, &LOOT).unwrap();
    assert_eq!((idx[0].id, idx[0].rows, idx[0].users), (448, 2, 2));
    let refs = users(&mut c, &world, 10, &REFERENCE, 24000).unwrap();
    assert_eq!(refs, vec![User::List("loot", 448)]);

    // Edit: one more item, quest only.
    let mut after = loot.record.clone();
    let mut row = after.new_row(LOOT.table, &[("entry", 448), ("item", 7)]).unwrap();
    record::set_float(&mut row, "ChanceOrQuestChance", -25.0);
    after.rows_mut(LOOT.table).push(row);
    let items = save_items(&mut h, &mut c, &loot, &after).unwrap();
    assert_eq!(items.len(), 1);
    h.record(&mut c, "Edit loot table 448", &items).unwrap();

    // Copy to a new table: every row under the next free id; 448 stays.
    assert_eq!(next_id(&mut c, &world, &LOOT, Some(448)).unwrap(), 449);
    assert_eq!(next_id(&mut c, &world, &LOOT, Some(99)).unwrap(), 99);
    let id = next_id(&mut c, &world, &LOOT, None).unwrap();
    assert_eq!(id, 449);
    let saved = load(&mut c, &world, 10, &LOOT, 448).unwrap();
    let mut empty = saved.clone();
    empty.id = id;
    empty.record.rows_mut(LOOT.table).clear();
    let mut copy = saved.record.clone();
    for r in copy.rows_mut(LOOT.table) {
        record::set_int(r, "entry", id as i64);
    }
    let items = save_items(&mut h, &mut c, &empty, &copy).unwrap();
    assert_eq!(items.len(), 3);
    h.record(&mut c, "Copy loot table 448 to 449", &items).unwrap();
    assert_eq!(load(&mut c, &world, 10, &LOOT, 449).unwrap().record.rows(LOOT.table).len(), 3);
    assert_eq!(load(&mut c, &world, 10, &LOOT, 448).unwrap().record.rows(LOOT.table).len(), 3);

    // Trainer: the cost changes in place, matched by the unique key.
    let tr = load(&mut c, &world, 10, &TRAINER, 448).unwrap();
    let mut after = tr.record.clone();
    record::set_int(&mut after.rows_mut(TRAINER.table)[0], "spellcost", 250);
    let items = save_items(&mut h, &mut c, &tr, &after).unwrap();
    assert!(matches!(&items[..], [Item { before: Some(_), after: Some(_), .. }]));
    h.record(&mut c, "Edit trainer spells of Hogger", &items).unwrap();
    let tr = load(&mut c, &world, 10, &TRAINER, 448).unwrap();
    assert_eq!(record::int(&tr.record.rows(TRAINER.table)[0], "spellcost"), 250);

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

/// A gossip menu: its texts and options load with who else uses them; a new menu seeded
/// with a greeting and an option saves as one entry and reads back.
#[test]
fn gossip_menus_load_and_new_ones_save() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_gow_{n}");
    let root = crate::testing::temp_dir("gossip");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    for db in [&world] {
        c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        let w = q(db);
        let slots: String = (0..8)
            .map(|k| {
                format!(
                    ", `BroadcastTextID{k}` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                         `Probability{k}` FLOAT NOT NULL DEFAULT 0"
                )
            })
            .collect();
        for sql in [
            format!(
                "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                     DEFAULT '', `gossip_menu_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`gossip_menu` (`entry` SMALLINT UNSIGNED NOT NULL DEFAULT \
                     0, `text_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `script_id` MEDIUMINT \
                     UNSIGNED NOT NULL DEFAULT 0, `condition_id` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, PRIMARY KEY (`entry`, `text_id`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`gossip_menu_option` (`menu_id` SMALLINT UNSIGNED NOT NULL \
                     DEFAULT 0, `id` SMALLINT UNSIGNED NOT NULL DEFAULT 0, `option_icon` \
                     MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `option_text` TEXT, \
                     `option_broadcast_text` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `option_id` \
                     TINYINT UNSIGNED NOT NULL DEFAULT 0, `npc_option_npcflag` INT UNSIGNED NOT \
                     NULL DEFAULT 0, `action_menu_id` MEDIUMINT NOT NULL DEFAULT 0, \
                     `action_poi_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `action_script_id` \
                     MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `box_broadcast_text` MEDIUMINT \
                     UNSIGNED NOT NULL DEFAULT 0, `condition_id` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, PRIMARY KEY (`menu_id`, `id`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`npc_text` (`ID` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0\
                     {slots}, PRIMARY KEY (`ID`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`broadcast_text` (`entry` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `male_text` LONGTEXT, `female_text` LONGTEXT, PRIMARY KEY \
                     (`entry`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`gossip_scripts` (`id` INT UNSIGNED NOT NULL DEFAULT 0, \
                     `delay` INT UNSIGNED NOT NULL DEFAULT 0, `command` TINYINT UNSIGNED NOT NULL \
                     DEFAULT 0, `dataint` INT NOT NULL DEFAULT 0, `dataint2` INT NOT NULL DEFAULT \
                     0, `dataint3` INT NOT NULL DEFAULT 0, `dataint4` INT NOT NULL DEFAULT 0, \
                     `comments` VARCHAR(255) NOT NULL DEFAULT '') ENGINE=MyISAM"
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
    }
    let w = q(&world);
    for sql in [
        format!(
            "INSERT INTO {w}.`creature_template` (`entry`, `name`, `gossip_menu_id`) VALUES \
                 (328, 'Zaldimar', 1)"
        ),
        format!("INSERT INTO {w}.`gossip_menu` (`entry`, `text_id`) VALUES (1, 538), (2, 538)"),
        format!(
            "INSERT INTO {w}.`gossip_menu_option` (`menu_id`, `id`, `option_broadcast_text`, \
                 `option_id`, `npc_option_npcflag`, `action_menu_id`) VALUES (1, 0, 101, 1, 1, 2)"
        ),
        format!(
            "INSERT INTO {w}.`npc_text` (`ID`, `BroadcastTextID0`, `Probability0`) VALUES \
                 (538, 100, 1)"
        ),
        format!(
            "INSERT INTO {w}.`broadcast_text` (`entry`, `male_text`) VALUES (100, 'Hello'), \
                 (101, 'Teach me')"
        ),
        format!("INSERT INTO {w}.`gossip_scripts` (`id`, `command`, `dataint`) VALUES (5, 0, 101)"),
    ] {
        c.query_drop(sql).unwrap();
    }
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

    let menu = load(&mut c, &world, 10, &GOSSIP, 1).unwrap();
    let g = menu.gossip.as_deref().unwrap();
    assert_eq!(menu.record.rows(OPTIONS).len(), 1);
    assert_eq!(menu.record.rows(NPC_TEXT).len(), 1);
    assert_eq!(menu.record.rows(BROADCAST).len(), 2);
    assert_eq!(g.text_others.get(&538), Some(&vec![2]));
    assert_eq!(g.broadcast_others.get(&101), Some(&1), "the script's line");
    assert_eq!(g.broadcast_others.get(&100), None);
    assert_eq!((g.next_text, g.next_broadcast), (539, 102));
    assert_eq!(menu.users, vec![User::Creature(328, "Zaldimar".into())]);
    let two = load(&mut c, &world, 10, &GOSSIP, 2).unwrap();
    assert_eq!(two.users, vec![User::List("gossip", 1)]);

    // A new menu: one greeting (a new npc_text and broadcast text) and "Goodbye.".
    let id = next_id(&mut c, &world, &GOSSIP, None).unwrap();
    assert_eq!(id, 3);
    let fresh = load(&mut c, &world, 10, &GOSSIP, id).unwrap();
    let mut after = fresh.record.clone();
    let mut alloc = crate::records::lists::gossip::seed::Alloc::from(fresh.gossip.as_deref().unwrap());
    crate::records::lists::gossip::seed::seed(&mut after, id, &mut alloc);
    let items = save_items(&mut h, &mut c, &fresh, &after).unwrap();
    assert_eq!(items.len(), 4, "{items:?}");
    h.record(&mut c, "Add gossip menu 3", &items).unwrap();
    let saved = load(&mut c, &world, 10, &GOSSIP, id).unwrap();
    assert_eq!(saved.record.rows(GOSSIP.table).len(), 1);
    assert_eq!(record::int(&saved.record.rows(GOSSIP.table)[0], "text_id"), 539);
    assert_eq!(record::text(&saved.record.rows(OPTIONS)[0], "option_text"), "Goodbye.");
    assert_eq!(record::text(&saved.record.rows(BROADCAST)[0], "male_text"), "Greetings, $N.");

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

/// A spell list: one row of 8 slots; it loads with its users and scripts, counts its spells,
/// and a new list saves as one row.
#[test]
fn spell_lists_load_count_and_save() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_spw_{n}");
    let root = crate::testing::temp_dir("spells");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    let slots: String = (1..=SPELL_SLOTS)
        .map(|k| {
            format!(
                ", `spellId_{k}` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `probability_{k}` \
                     TINYINT UNSIGNED NOT NULL DEFAULT 100, `castTarget_{k}` TINYINT UNSIGNED \
                     NOT NULL DEFAULT 1, `targetParam1_{k}` INT UNSIGNED NOT NULL DEFAULT 0, \
                     `targetParam2_{k}` INT UNSIGNED NOT NULL DEFAULT 0, `castFlags_{k}` \
                     SMALLINT UNSIGNED NOT NULL DEFAULT 0, `delayInitialMin_{k}` SMALLINT \
                     UNSIGNED NOT NULL DEFAULT 0, `delayInitialMax_{k}` SMALLINT UNSIGNED NOT \
                     NULL DEFAULT 0, `delayRepeatMin_{k}` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                     `delayRepeatMax_{k}` SMALLINT UNSIGNED NOT NULL DEFAULT 0, `scriptId_{k}` \
                     INT UNSIGNED NOT NULL DEFAULT 0"
            )
        })
        .collect();
    for db in [&world] {
        c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        let w = q(db);
        for sql in [
            format!(
                "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                     DEFAULT '', `spell_list_id` INT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_spells` (`entry` INT UNSIGNED NOT NULL, `name` \
                     VARCHAR(255) NOT NULL DEFAULT ''{slots}, PRIMARY KEY (`entry`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_spells_scripts` (`id` INT UNSIGNED NOT NULL \
                     DEFAULT 0, `delay` INT UNSIGNED NOT NULL DEFAULT 0, `command` INT UNSIGNED \
                     NOT NULL DEFAULT 0, `comments` VARCHAR(255) NOT NULL DEFAULT '') \
                     ENGINE=MyISAM"
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
    }
    let w = q(&world);
    for sql in [
        format!(
            "INSERT INTO {w}.`creature_template` (`entry`, `name`, `spell_list_id`) VALUES \
                 (448, 'Hogger', 4480), (99, 'Gnoll', 0)"
        ),
        // Two spells; the other slots empty as in the data (chance 0, target 0).
        format!(
            "INSERT INTO {w}.`creature_spells` (`entry`, `name`, `spellId_1`, `scriptId_1`, \
                 `spellId_2`, `delayRepeatMin_2`, `delayRepeatMax_2`{}) VALUES (4480, \
                 'Hogger', 6268, 7, 8040, 10, 15{})",
            (3..=SPELL_SLOTS)
                .map(|k| format!(", `probability_{k}`, `castTarget_{k}`"))
                .collect::<String>(),
            ", 0, 0".repeat(SPELL_SLOTS - 2)
        ),
        format!(
            "INSERT INTO {w}.`creature_spells_scripts` VALUES (7, 0, 0, 'Hogger yells')"
        ),
    ] {
        c.query_drop(sql).unwrap();
    }
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

    let l = load(&mut c, &world, 10, &SPELLS, 4480).unwrap();
    assert_eq!(l.users, vec![User::Creature(448, "Hogger".into())]);
    assert_eq!(l.scripts.get(&7).map(Vec::len), Some(1));
    assert_eq!(index(&mut c, &world, 10, &SPELLS).unwrap().iter().find(|x| x.id == 4480).map_or(0, |x| x.rows), 2);
    let idx = index(&mut c, &world, 10, &SPELLS).unwrap();
    assert_eq!((idx[0].id, idx[0].rows), (4480, 2));

    // The second spell's chance changes.
    let mut after = l.record.clone();
    record::set_int(&mut after.rows_mut(SPELLS.table)[0], "probability_2", 50);
    let items = save_items(&mut h, &mut c, &l, &after).unwrap();
    assert_eq!(items.len(), 1);
    h.record(&mut c, "Edit spell list 4480", &items).unwrap();
    let l = load(&mut c, &world, 10, &SPELLS, 4480).unwrap();
    assert_eq!(record::int(&l.record.rows(SPELLS.table)[0], "probability_2"), 50);

    // A new list for the Gnoll takes entry × 10 and saves as one row.
    let id = next_id(&mut c, &world, &SPELLS, Some(990)).unwrap();
    assert_eq!(id, 990);
    assert_eq!(next_id(&mut c, &world, &SPELLS, Some(4480)).unwrap(), 4481);
    let empty = load(&mut c, &world, 10, &SPELLS, id).unwrap();
    let mut new = empty.record.clone();
    let mut row = new.new_row(SPELLS.table, &[("entry", id as i64)]).unwrap();
    record::set_int(&mut row, "spellId_1", 133);
    new.rows_mut(SPELLS.table).push(row);
    let items = save_items(&mut h, &mut c, &empty, &new).unwrap();
    h.record(&mut c, "Add spell list 990", &items).unwrap();
    assert_eq!(index(&mut c, &world, 10, &SPELLS).unwrap().iter().find(|x| x.id == 990).map_or(0, |x| x.rows), 1);

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

/// AI events: a creature's rows by `creature_id` with their scripts and conditions; free
/// event ids start at entry × 100; a new event saves as one row.
#[test]
fn ai_events_load_and_a_new_one_saves() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_aiw_{n}");
    let root = crate::testing::temp_dir("ai");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    for db in [&world] {
        c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        let w = q(db);
        for sql in [
            format!(
                "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                     DEFAULT '', PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_ai_events` (`id` INT UNSIGNED NOT NULL \
                     AUTO_INCREMENT, `creature_id` INT UNSIGNED NOT NULL DEFAULT 0, \
                     `condition_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `event_type` TINYINT \
                     UNSIGNED NOT NULL DEFAULT 0, `event_inverse_phase_mask` INT NOT NULL \
                     DEFAULT 0, `event_chance` TINYINT UNSIGNED NOT NULL DEFAULT 100, \
                     `event_flags` INT UNSIGNED NOT NULL DEFAULT 0, `event_param1` INT NOT NULL \
                     DEFAULT 0, `event_param2` INT NOT NULL DEFAULT 0, `event_param3` INT NOT \
                     NULL DEFAULT 0, `event_param4` INT NOT NULL DEFAULT 0, `action1_script` INT \
                     UNSIGNED NOT NULL DEFAULT 0, `action2_script` INT UNSIGNED NOT NULL DEFAULT \
                     0, `action3_script` INT UNSIGNED NOT NULL DEFAULT 0, `comment` VARCHAR(255) \
                     NOT NULL DEFAULT '', PRIMARY KEY (`id`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`creature_ai_scripts` (`id` INT UNSIGNED NOT NULL DEFAULT \
                     0, `delay` INT UNSIGNED NOT NULL DEFAULT 0, `command` INT UNSIGNED NOT NULL \
                     DEFAULT 0, `comments` VARCHAR(255) NOT NULL DEFAULT '') ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`conditions` (`condition_entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `type` TINYINT NOT NULL DEFAULT 0, `value1` INT NOT NULL DEFAULT 0, `value2` \
                     INT NOT NULL DEFAULT 0, `value3` INT NOT NULL DEFAULT 0, `value4` INT NOT \
                     NULL DEFAULT 0, PRIMARY KEY (`condition_entry`)) ENGINE=MyISAM"
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
    }
    let w = q(&world);
    for sql in [
        format!("INSERT INTO {w}.`creature_template` (`entry`, `name`) VALUES (448, 'Hogger')"),
        format!(
            "INSERT INTO {w}.`creature_ai_events` (`id`, `creature_id`, `condition_id`, \
                 `event_type`, `event_flags`, `event_param1`, `action1_script`, `comment`) VALUES \
                 (44801, 448, 5, 2, 0, 30, 44801, 'Hogger - Yell at 30% HP'), \
                 (44802, 448, 0, 4, 0, 0, 44802, 'Hogger - Aggro')"
        ),
        format!("INSERT INTO {w}.`creature_ai_scripts` VALUES (44801, 0, 0, 'yell')"),
        format!("INSERT INTO {w}.`conditions` VALUES (5, 8, 123, 0, 0, 0)"),
    ] {
        c.query_drop(sql).unwrap();
    }
    // Another creature's event holds 44803: it isn't handed out.
    c.query_drop(format!(
        "INSERT INTO {}.`creature_ai_events` (`id`, `creature_id`) VALUES (44803, 449)",
        q(&world)
    ))
    .unwrap();
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

    let l = load(&mut c, &world, 10, &AI_EVENTS, 448).unwrap();
    assert_eq!(l.record.rows(AI_EVENTS.table).len(), 2);
    assert_eq!(l.users, vec![User::Creature(448, "Hogger".into())]);
    assert_eq!(l.scripts.get(&44801).map(Vec::len), Some(1));
    let ai = l.ai.as_ref().unwrap();
    assert!(ai.conditions.get(&5).is_some_and(|t| t.contains("123")));
    assert_eq!(&ai.free_ids[..2], &[44804, 44805]);
    assert_eq!(index(&mut c, &world, 10, &AI_EVENTS).unwrap().iter().find(|x| x.id == 448).map_or(0, |x| x.rows), 2);
    let idx = index(&mut c, &world, 10, &AI_EVENTS).unwrap();
    assert_eq!((idx[0].id, idx[0].rows), (448, 2));

    // A new event.
    let mut after = l.record.clone();
    let mut row = after
        .new_row(AI_EVENTS.table, &[("id", 44804), ("creature_id", 448), ("event_type", 6)])
        .unwrap();
    record::set_int(&mut row, "action1_script", 44801);
    after.rows_mut(AI_EVENTS.table).push(row);
    let items = save_items(&mut h, &mut c, &l, &after).unwrap();
    assert_eq!(items.len(), 1);
    h.record(&mut c, "Edit AI events of Hogger (448)", &items).unwrap();
    assert_eq!(index(&mut c, &world, 10, &AI_EVENTS).unwrap().iter().find(|x| x.id == 448).map_or(0, |x| x.rows), 3);

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

/// Object loot tables: their users are the chests (by type and data1, effective rows), the
/// index names them, and a shared drop list they roll counts them as users.
#[test]
fn object_loot_tables_are_used_by_objects() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_olw_{n}");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    c.query_drop(format!("CREATE DATABASE {}", q(&world))).unwrap();
    let w = q(&world);
    for sql in [
        format!(
            "CREATE TABLE {w}.`gameobject_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `type` TINYINT UNSIGNED NOT NULL \
                 DEFAULT 0, `name` VARCHAR(100) NOT NULL DEFAULT '', `data1` INT NOT NULL DEFAULT \
                 0, PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
        ),
        format!(
            "CREATE TABLE {w}.`gameobject_loot_template` (`entry` MEDIUMINT UNSIGNED NOT \
                 NULL DEFAULT 0, `item` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                 `ChanceOrQuestChance` FLOAT NOT NULL DEFAULT 100, `groupid` TINYINT UNSIGNED \
                 NOT NULL DEFAULT 0, `mincountOrRef` MEDIUMINT NOT NULL DEFAULT 1, `maxcount` \
                 TINYINT UNSIGNED NOT NULL DEFAULT 1, `patch_min` TINYINT UNSIGNED NOT NULL \
                 DEFAULT 0, `patch_max` TINYINT UNSIGNED NOT NULL DEFAULT 10, PRIMARY KEY \
                 (`entry`, `item`, `groupid`, `patch_min`, `patch_max`)) ENGINE=MyISAM"
        ),
        format!("CREATE TABLE {w}.`reference_loot_template` LIKE {w}.`gameobject_loot_template`"),
        // Two chests share table 2264; a door's data1 (its lock) isn't a loot table; an
        // old patch row of 77 used 2264 but its effective row uses 9.
        format!(
            "INSERT INTO {w}.`gameobject_template` VALUES (75, 0, 3, 'Chest', 2264), \
                 (76, 0, 3, 'Crate', 2264), (80, 0, 0, 'Door', 2264), (77, 0, 3, 'Old', 2264), \
                 (77, 5, 3, 'Old', 9)"
        ),
        format!(
            "INSERT INTO {w}.`gameobject_loot_template` (`entry`, `item`, `mincountOrRef`) \
                 VALUES (2264, 1, 1), (2264, 24000, -24000)"
        ),
    ] {
        c.query_drop(sql).unwrap();
    }
    let users = users(&mut c, &world, 10, &GO_LOOT, 2264).unwrap();
    assert_eq!(
        users,
        vec![User::Object(75, "Chest".into()), User::Object(76, "Crate".into())]
    );
    let idx = index(&mut c, &world, 10, &GO_LOOT).unwrap();
    assert_eq!((idx[0].id, idx[0].rows, idx[0].users), (2264, 2, 2));
    let refs = super::users(&mut c, &world, 10, &REFERENCE, 24000).unwrap();
    assert_eq!(refs, vec![User::List("go_loot", 2264)]);
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}
