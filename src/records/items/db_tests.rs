//! Tests of this folder's `mod.rs`, against a real MySQL/MariaDB: run only with `FORGE_TEST_DB` (see `testing.rs`).

use super::*;
use crate::testing::test_db;

/// Linen Cloth (2589) drops from many creatures and is a quest's needed item; the test's
/// copy says so. Read only; skipped when the test login can't read a `mangos` with it.
#[test]
fn an_item_knows_where_it_comes_from() {
    let Some(mut c) = test_db() else { return };
    let Ok(i) = load(&mut c, "mangos", 10, 2589) else { return };
    assert_eq!(record::text(&i.record.rows(TEMPLATE)[0], "name"), "Linen Cloth");
    assert!(i.sources.creatures.len() >= 50, "{}", i.sources.creatures.len());
    assert!(i.sources.more.contains(&"creatures"));
    assert!(i.sources.quests.iter().any(|q| q.2 == "needed"), "{:?}", i.sources.quests);
}

/// Edit an item, then add a new one; each saves as one entry.
#[test]
fn an_item_saves_and_a_new_one_adds() {
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_itw_{n}");
    let root = crate::testing::temp_dir("item");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    for db in [&world] {
        c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        let w = q(db);
        for sql in [
            format!(
                "CREATE TABLE {w}.`item_template` (`entry` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `class` TINYINT \
                     UNSIGNED NOT NULL DEFAULT 0, `subclass` TINYINT UNSIGNED NOT NULL DEFAULT 0, \
                     `name` VARCHAR(255) NOT NULL DEFAULT '', `display_id` MEDIUMINT UNSIGNED NOT \
                     NULL DEFAULT 0, `quality` TINYINT UNSIGNED NOT NULL DEFAULT 0, \
                     `inventory_type` TINYINT UNSIGNED NOT NULL DEFAULT 0, `item_level` TINYINT \
                     UNSIGNED NOT NULL DEFAULT 0, `required_level` TINYINT UNSIGNED NOT NULL \
                     DEFAULT 0, `delay` SMALLINT UNSIGNED NOT NULL DEFAULT 1000, `sheath` TINYINT \
                     UNSIGNED NOT NULL DEFAULT 0, `page_text` MEDIUMINT UNSIGNED NOT NULL DEFAULT \
                     0, `spellcategory_1` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                     `spellcategory_2` SMALLINT UNSIGNED NOT NULL DEFAULT 0, `spellcategory_3` \
                     SMALLINT UNSIGNED NOT NULL DEFAULT 0, `spellcategory_4` SMALLINT UNSIGNED NOT \
                     NULL DEFAULT 0, `spellcategory_5` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`page_text` (`entry` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `text` LONGTEXT NOT NULL, `next_page` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`locales_page_text` (`entry` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `Text_loc1` LONGTEXT, `Text_loc2` LONGTEXT, `Text_loc3` LONGTEXT, `Text_loc4` LONGTEXT, `Text_loc5` LONGTEXT, `Text_loc6` LONGTEXT, `Text_loc7` LONGTEXT, `Text_loc8` LONGTEXT, PRIMARY KEY (`entry`)) ENGINE=MyISAM"
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
    }
    let w = q(&world);
    for sql in [
        // A letter with two pages, and a dagger to model a new one on.
        format!(
            "INSERT INTO {w}.`item_template` (`entry`, `class`, `name`, `display_id`, \
                 `page_text`) VALUES (500, 12, 'Letter', 7, 30)"
        ),
        format!(
            "INSERT INTO {w}.`item_template` (`entry`, `class`, `subclass`, `name`, \
                 `display_id`, `delay`, `sheath`) VALUES (501, 2, 15, 'Dagger', 8, 1800, 3)"
        ),
        format!("INSERT INTO {w}.`page_text` VALUES (30, 'Dear friend,', 31), (31, 'Bye.', 0)"),
    ] {
        c.query_drop(sql).unwrap();
    }
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();

    let before = load(&mut c, &world, 10, 500).unwrap();
    let first = record::int(&before.record.rows(TEMPLATE)[0], "page_text") as u32;
    let letter = crate::records::pages::read(&mut c, &world, first).unwrap();
    assert_eq!(letter.pages.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["Dear friend,", "Bye."]);
    assert!(before.sources.is_empty());
    assert_eq!(list(&mut c, &world, 10).unwrap().len(), 2);
    let mut after = before.record.clone();
    record::set_text(&mut after.rows_mut(TEMPLATE)[0], "name", "Old Letter");
    let items = save_items(&mut h, &mut c, &before, &after).unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    h.record(&mut c, "Edit item Letter (500)", &items).unwrap();
    let saved = load(&mut c, &world, 10, 500).unwrap();
    assert_eq!(record::text(&saved.record.rows(TEMPLATE)[0], "name"), "Old Letter");

    // A new dagger modelled on 501: its speed and sheath come along.
    let entry = next_entry(&mut c, &world).unwrap();
    assert_eq!(entry, 502);
    let dagger = load(&mut c, &world, 10, 501).unwrap();
    let like = LIKE_COLUMNS
        .iter()
        .filter_map(|col| {
            record::get(&dagger.record.rows(TEMPLATE)[0], col).map(|v| (col.to_string(), v.clone()))
        })
        .collect();
    let ni = NewItem {
        entry,
        name: "Sharp Dagger".into(),
        class: 2,
        subclass: 15,
        slot: 13,
        quality: 2,
        item_level: 10,
        required_level: 5,
        display: 8,
        like,
    };
    let items = new_item(&mut c, &world, &ni).unwrap();
    h.record(&mut c, "Add item Sharp Dagger (502)", &items).unwrap();
    let made = load(&mut c, &world, 10, 502).unwrap();
    let row = &made.record.rows(TEMPLATE)[0];
    assert_eq!(record::int(row, "inventory_type"), 13);
    assert_eq!(record::int(row, "delay"), 1800);
    assert_eq!(record::int(row, "sheath"), 3);
    assert!(new_item(&mut c, &world, &ni).is_err());

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}

#[test]
fn its_contents_save_in_place_and_disenchant_copies_get_their_own_id() {
    use crate::records::lists::{self, AttachedSave, BY_ENTRY};
    let Some(mut c) = test_db() else { return };
    let n = std::process::id();
    let world = format!("forge_test_icw_{n}");
    let root = crate::testing::temp_dir("item_contents");
    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    for db in [&world] {
        c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
        for t in [
            "item_template",
            "locales_item",
            "item_loot_template",
            "disenchant_loot_template",
            "reference_loot_template",
        ] {
            c.query_drop(format!("CREATE TABLE {}.`{t}` LIKE `mangos`.`{t}`", q(db))).unwrap();
        }
    }
    c.query_drop("SET SESSION sql_mode = ''").unwrap();
    let w = q(&world);
    for sql in [
        format!(
            "INSERT INTO {w}.`item_template` (`entry`, `patch`, `name`, `display_id`, `flags`, \
                 `disenchant_id`) VALUES (600, 0, 'Box', 1, 4, 0), (601, 0, 'Ring', 1, 0, 5), \
                 (602, 0, 'Other Ring', 1, 0, 5)"
        ),
        format!(
            "INSERT INTO {w}.`item_loot_template` (`entry`, `item`, `ChanceOrQuestChance`, \
                 `mincountOrRef`, `maxcount`) VALUES (600, 1, 50, 1, 1), (600, 2, 50, 1, 1)"
        ),
        format!(
            "INSERT INTO {w}.`disenchant_loot_template` (`entry`, `item`, \
                 `ChanceOrQuestChance`, `mincountOrRef`, `maxcount`) VALUES (5, 10, 100, 1, 2)"
        ),
    ] {
        c.query_drop(sql).unwrap();
    }
    let mut h = History::new(&world, &root, crate::changes::applied::Applied::beside(&root)).unwrap();
    let count = |c: &mut Conn, t: &str, e: u32| -> u64 {
        c.query_first(format!("SELECT COUNT(*) FROM {w}.`{t}` WHERE `entry` = {e}")).unwrap().unwrap()
    };

    // Its contents: one row taken out, saved in place; the item keeps its entry.
    let save_contents = |c: &mut Conn, h: &mut History, keep: usize| {
        let before = load(c, &world, 10, 600).unwrap();
        let list = lists::load(c, &world, 10, &lists::ITEM_LOOT, 600).unwrap();
        let mut after = list.record.clone();
        after.rows_mut(lists::ITEM_LOOT.table).truncate(keep);
        let save = AttachedSave {
            before: list,
            after,
            own: false,
            row: 0,
            column: BY_ENTRY,
            owner: crate::records::lists::Owner::Item,
            entry: 600,
            parent: None,
        };
        let items =
            save_all(h, c, &world, 10, &before, &before.record, &[save]).unwrap();
        h.record(c, "Edit item Box (600)", &items).unwrap();
    };
    save_contents(&mut c, &mut h, 1);
    assert_eq!(count(&mut c, "item_loot_template", 600), 1);
    // Emptied: its rows go, and it's still item 600.
    save_contents(&mut c, &mut h, 0);
    assert_eq!(count(&mut c, "item_loot_template", 600), 0);
    assert_eq!(count(&mut c, "item_template", 600), 1);

    // "Just for Ring": a copy under the next disenchant id (not the ring's entry).
    let ring = load(&mut c, &world, 10, 601).unwrap();
    let shared = lists::load(&mut c, &world, 10, &lists::DISENCHANT, 5).unwrap();
    assert_eq!(shared.users.len(), 2);
    let save = AttachedSave {
        after: shared.record.clone(),
        before: shared,
        own: true,
        row: 0,
        column: "disenchant_id",
        owner: crate::records::lists::Owner::Item,
        entry: 601,
        parent: None,
    };
    let items = save_all(&mut h, &mut c, &world, 10, &ring, &ring.record, &[save]).unwrap();
    h.record(&mut c, "Edit item Ring (601)", &items).unwrap();
    let id = |c: &mut Conn, e: u32| -> i64 {
        c.query_first(format!("SELECT `disenchant_id` FROM {w}.`item_template` WHERE `entry` = {e}"))
            .unwrap()
            .unwrap()
    };
    assert_eq!(id(&mut c, 601), 6);
    assert_eq!(id(&mut c, 602), 5);
    assert_eq!(count(&mut c, "disenchant_loot_template", 6), 1);

    c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
}
