//! Tests of `delete.rs`.

use super::*;
use crate::changes::history::History;
use crate::testing::test_db;

/// The real tables' shapes (copied from `mangos`), a few quests: one with a starter NPC, an
/// item starter, a translation and an event, and one each blocked by a later quest in its
/// chain, a chest that needs it, a condition, a script step and a spell. The free one goes
/// whole (the item stays, starting nothing); one undo brings it all back.
/// `FORGE_TEST_DB=… cargo test --release quests::delete`.
#[test]
fn delete_blocks_and_takes_its_links() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_qdw_{n}");
    let root = crate::testing::temp_dir("quest_delete");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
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
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();
    let rows = |c: &mut Conn, table: &str, column: &str, id: u32| -> u64 {
        c.exec_first(format!("SELECT COUNT(*) FROM {w}.`{table}` WHERE `{column}` = ?"), (id,))
            .unwrap()
            .unwrap()
    };

    // Links, and a chest that needs it: the red Confirm clears them.
    for (entry, says) in [
        (11, "Second (12), Previous quest"),
        (12, "First (11), Next in chain"),
        (13, "Quest Chest (70)"),
    ] {
        let p = plan(&mut c, &world, None, 10, entry).unwrap();
        assert!(p.blockers.is_empty(), "{entry}: {:?}", p.blockers);
        assert!(p.fixable.iter().any(|b| b.contains(says)), "{entry}: {:?}", p.fixable);
        assert!(items(&mut c, &world, &p, false).is_err());
    }
    let p = plan(&mut c, &world, None, 10, 13).unwrap();
    let its = items(&mut c, &world, &p, true).unwrap();
    let id = h.record(&mut c, "Delete quest Chest (13)", &its).unwrap();
    assert_eq!(rows(&mut c, "gameobject_template", "data8", 13), 0, "Needs quest cleared");
    assert_eq!(rows(&mut c, "gameobject_template", "entry", 70), 1, "the chest stays");
    h.undo(&mut c, id).unwrap();
    assert_eq!(rows(&mut c, "gameobject_template", "data8", 13), 1);
    // Conditions, script steps and spells only block.
    for (entry, says) in [(14, "Condition 900"), (15, "event_scripts 40"), (16, "Finish (7)")] {
        let p = plan(&mut c, &world, None, 10, entry).unwrap();
        assert!(p.blockers.iter().any(|b| b.contains(says)), "{entry}: {:?}", p.blockers);
        assert!(items(&mut c, &world, &p, true).is_err());
    }

    let p = plan(&mut c, &world, None, 10, 10).unwrap();
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);
    assert!(p.always.iter().any(|a| a.contains("Note (50)")), "{:?}", p.always);
    // Its starter is named and said to stay (only the link goes).
    assert!(p.always.iter().any(|a| a == "NPC Giver (5) no longer starts this quest"), "{:?}", p.always);
    let its = items(&mut c, &world, &p, false).unwrap();
    let id = h.record(&mut c, "Delete quest Free (10)", &its).unwrap();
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

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

#[test]
fn needs_quest_is_every_quest_field() {
    let (cond, n) = needs_condition();
    assert!(n >= 4, "{cond}");
    assert!(cond.contains("(`type` = 3 AND `data8` = ?)"));
    assert_eq!(cond.matches('?').count(), n);
}
