//! Tests against a real MySQL/MariaDB, run only with `FORGE_TEST_DB` (see `testing.rs`).

use super::*;
use crate::testing::test_db;

fn setup(conn: &mut Conn, tag: &str) -> (String, PathBuf) {
    let world = format!("forge_test_{tag}_w");
    conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    conn.query_drop(format!("CREATE DATABASE {}", q(&world))).unwrap();
    conn.query_drop(format!(
        "CREATE TABLE {}.`creature` (`guid` INT UNSIGNED NOT NULL PRIMARY KEY, \
             `id` MEDIUMINT UNSIGNED NOT NULL, `position_x` FLOAT NOT NULL, \
             `comment` VARCHAR(64) NULL, `spawned` DATETIME NULL) ENGINE=MyISAM",
        q(&world)
    ))
    .unwrap();
    conn.query_drop(format!(
        "INSERT INTO {}.`creature` VALUES (1, 448, -8913.23, 'Hogger', '2026-01-02 03:04:05'), \
             (2, 6, 0.1, NULL, NULL), (3, 7, 1e-7, 'x', NULL)",
        q(&world)
    ))
    .unwrap();
    let root = crate::testing::temp_dir(tag);
    (world, root)
}

fn teardown(conn: &mut Conn, world: &str, root: &Path) {
    conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(world))).unwrap();
    let _ = std::fs::remove_dir_all(root);
}

fn all(conn: &mut Conn, world: &str) -> Vec<Row> {
    read_rows(conn, &format!("SELECT * FROM {}.`creature` ORDER BY `guid`", q(world)), vec![]).unwrap()
}

fn one(conn: &mut Conn, world: &str, guid: u32) -> Option<Row> {
    read_rows(conn, &format!("SELECT * FROM {}.`creature` WHERE `guid` = {guid}", q(world)), vec![])
        .unwrap()
        .into_iter()
        .next()
}

fn delete_items(conn: &mut Conn, world: &str, guids: &[u32]) -> Vec<Item> {
    guids
        .iter()
        .map(|g| Item { table: "creature".into(), before: one(conn, world, *g), after: None })
        .collect()
}

/// An item that sets a creature's x.
fn set_x(conn: &mut Conn, world: &str, guid: u32, x: f32) -> Item {
    let before = one(conn, world, guid).unwrap();
    let mut after = before.clone();
    after.iter_mut().find(|(c, _)| c == "position_x").unwrap().1 = Value::Float(x);
    Item { table: "creature".into(), before: Some(before), after: Some(after) }
}

fn x_of(conn: &mut Conn, world: &str, guid: u32) -> f32 {
    conn.query_first(format!("SELECT `position_x` FROM {}.`creature` WHERE `guid` = {guid}", q(world))).unwrap().unwrap()
}

#[test]
fn delete_undo_redo_restores_rows_exactly() {
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "undo");
    let original = all(&mut conn, &world);
    let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();

    let items = delete_items(&mut conn, &world, &[1, 3]);
    let id = h.record(&mut conn, "delete two", &items).unwrap();
    assert_eq!(all(&mut conn, &world).len(), 1);
    assert!(root.join("creature").join("1.toml").is_file(), "the changes folder says what was deleted");

    h.undo(&mut conn, id).unwrap();
    assert_eq!(all(&mut conn, &world), original, "undo restores every value exactly");
    assert!(!root.join("creature").exists(), "nothing is changed any more, so nothing is kept");
    assert_eq!(h.latest_redoable(), Some(id));

    h.redo(&mut conn, id).unwrap();
    assert_eq!(all(&mut conn, &world).len(), 1);
    assert_eq!(h.latest_applied(), Some(id));
    assert!(h.list(10)[0].applied);
    teardown(&mut conn, &world, &root);
}

#[test]
fn undo_refuses_when_a_later_change_touched_the_row() {
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "conflict");
    let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();

    // Change 1 moves guid 2; change 2 deletes guid 2.
    let first = { let it = set_x(&mut conn, &world, 2, 5.0); h.record(&mut conn, "move", &[it]) }.unwrap();
    let items = delete_items(&mut conn, &world, &[2]);
    let second = h.record(&mut conn, "delete", &items).unwrap();

    match h.undo(&mut conn, first) {
        Err(HistoryError::Conflict { blockers, items }) => {
            assert_eq!(items, 1);
            assert_eq!(blockers, vec![(second, "delete".to_string())]);
        }
        other => panic!("expected a conflict, got {other:?}"),
    }
    // Newest first works, and leaves the row as it first was.
    h.undo(&mut conn, second).unwrap();
    h.undo(&mut conn, first).unwrap();
    assert_eq!(x_of(&mut conn, &world, 2), 0.1);
    assert!(h.files(&mut conn).unwrap().is_empty());
    teardown(&mut conn, &world, &root);
}

/// The point of the changes folder: lose the database's changes (a fresh copy, another
/// machine) and forge makes them again from the files alone.
#[test]
fn the_game_is_made_again_from_the_folder() {
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "again");
    let original = all(&mut conn, &world);
    {
        let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();
        { let it = set_x(&mut conn, &world, 1, 12.5); h.record(&mut conn, "Move creature Hogger (guid 1)", &[it]) }.unwrap();
        let items = delete_items(&mut conn, &world, &[3]);
        h.record(&mut conn, "Delete creature (guid 3)", &items).unwrap();
        let mut new = original[1].clone();
        new[0].1 = Value::UInt(50);
        h.record(&mut conn, "Add creature (guid 50)", &[Item { table: "creature".into(), before: None, after: Some(new) }]).unwrap();
    }
    let edited = all(&mut conn, &world);
    let text = std::fs::read_to_string(root.join("creature").join("1.toml")).unwrap();
    assert!(text.contains("position_x = { was = -8913.23, set = 12.5 }"), "{text}");
    assert!(text.starts_with("# Move creature Hogger (guid 1)"), "{text}");

    // A fresh database: the world as it was, and nothing noted as applied.
    conn.query_drop(format!("DELETE FROM {}.`creature`", q(&world))).unwrap();
    conn.query_drop(format!(
        "INSERT INTO {}.`creature` VALUES (1, 448, -8913.23, 'Hogger', '2026-01-02 03:04:05'), \
             (2, 6, 0.1, NULL, NULL), (3, 7, 1e-7, 'x', NULL)",
        q(&world)
    ))
    .unwrap();
    std::fs::remove_file(Applied::beside(&root).path()).unwrap();
    let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();
    let done = h.sync(&mut conn).unwrap();
    assert_eq!((done.written, done.clashes), (3, 0));
    assert_eq!(all(&mut conn, &world), edited, "every value exactly, from the text files");
    // And nothing is left to do.
    assert_eq!(h.sync(&mut conn).unwrap(), Synced::default());
    teardown(&mut conn, &world, &root);
}

/// A record that leaves the folder (an older commit checked out, a pull) is put back as it was.
#[test]
fn what_leaves_the_folder_goes_back_to_what_it_was() {
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "leave");
    let original = all(&mut conn, &world);
    let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();
    { let it = set_x(&mut conn, &world, 1, 12.5); h.record(&mut conn, "move", &[it]) }.unwrap();
    let items = delete_items(&mut conn, &world, &[3]);
    h.record(&mut conn, "delete", &items).unwrap();

    std::fs::remove_dir_all(root.join("creature")).unwrap();
    let done = h.sync(&mut conn).unwrap();
    assert_eq!((done.written, done.clashes), (2, 0));
    assert_eq!(all(&mut conn, &world), original);
    assert!(h.list(10).is_empty(), "the session's undo list starts over");
    teardown(&mut conn, &world, &root);
}

#[test]
fn a_row_changed_outside_forge_waits_for_a_decision() {
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "clash");
    let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();
    { let it = set_x(&mut conn, &world, 1, 12.5); h.record(&mut conn, "move 1", &[it]) }.unwrap();
    { let it = set_x(&mut conn, &world, 2, 7.0); h.record(&mut conn, "move 2", &[it]) }.unwrap();
    // Someone else moves both (a GM command, SQL by hand), and renames one.
    conn.query_drop(format!("UPDATE {}.`creature` SET `position_x` = 99, `comment` = 'theirs' WHERE `guid` IN (1, 2)", q(&world))).unwrap();

    let done = h.sync(&mut conn).unwrap();
    assert_eq!((done.written, done.clashes), (0, 2));
    assert_eq!(x_of(&mut conn, &world, 1), 99.0, "nothing is written over it unasked");
    let tokens: Vec<(String, String)> = h.clashes().iter().map(|c| (c.what.clone(), c.token.clone())).collect();
    assert_eq!(tokens[0].0, "creature 1");

    // The folder's side for one: its column is written, theirs (the comment) stays.
    h.settle(&mut conn, &tokens[0].1, true).unwrap();
    assert_eq!(x_of(&mut conn, &world, 1), 12.5);
    let comment: Option<String> = conn.query_first(format!("SELECT `comment` FROM {}.`creature` WHERE `guid` = 1", q(&world))).unwrap();
    assert_eq!(comment.as_deref(), Some("theirs"));
    // What's there for the other: the changes folder follows it.
    h.settle(&mut conn, &tokens[1].1, false).unwrap();
    assert_eq!(x_of(&mut conn, &world, 2), 99.0);
    let text = std::fs::read_to_string(root.join("creature").join("2.toml")).unwrap();
    assert!(text.contains("position_x = { was = 0.1, set = 99.0 }"), "{text}");
    assert_eq!(h.sync(&mut conn).unwrap(), Synced::default());
    teardown(&mut conn, &world, &root);
}

/// The snapshot finds what was changed outside forge; Keep makes it one of forge's changes,
/// Discard writes it back.
#[test]
fn rows_changed_outside_forge_are_found_kept_and_discarded() {
    use crate::changes::snapshot;
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "outside");
    let original = all(&mut conn, &world);
    let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();
    let tracked = |h: &mut History, conn: &mut Conn| -> Vec<snapshot::Tracked> {
        let rows = h.tracked(conn).unwrap();
        rows.into_iter().filter_map(|(id, key, c)| Some(snapshot::Tracked { table: id.table, key, change: c? })).collect()
    };
    // forge moves guid 1, then the snapshot is taken: it holds guid 1 as it was.
    let first = { let it = set_x(&mut conn, &world, 1, 12.5); h.record(&mut conn, "move 1", &[it]) }.unwrap();
    let shape = Tables::read(&mut conn, &world).unwrap();
    let mine = tracked(&mut h, &mut conn);
    let (file, info) = snapshot::take(&mut conn, &world, "test", &shape, &mine).unwrap();
    assert_eq!((info.rows, info.tables), (3, 1));
    assert_eq!(snapshot::check(&mut conn, &world, "test", &file, &shape, &mine, HashSet::new()).unwrap().total, 0);

    // Someone else moves guid 2 and deletes guid 3.
    conn.query_drop(format!("UPDATE {}.`creature` SET `position_x` = 99 WHERE `guid` = 2", q(&world))).unwrap();
    conn.query_drop(format!("DELETE FROM {}.`creature` WHERE `guid` = 3", q(&world))).unwrap();
    let found = snapshot::check(&mut conn, &world, "test", &file, &shape, &mine, HashSet::new()).unwrap();
    assert_eq!(found.total, 2);
    let by = |how: &str| found.rows.iter().find(|o| o.how() == how).unwrap().clone();

    // Keep the move: nothing is written, and it is a change Restore undoes.
    let moved = by("changed");
    h.adopt(&mut conn, &moved.table, &moved.key, moved.was.as_ref()).unwrap();
    assert_eq!(x_of(&mut conn, &world, 2), 99.0);
    let text = std::fs::read_to_string(root.join("creature").join("2.toml")).unwrap();
    h.adopt(&mut conn, &moved.table, &moved.key, moved.was.as_ref()).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("creature").join("2.toml")).unwrap(), text, "kept already: nothing changes");
    let mine = tracked(&mut h, &mut conn);
    assert_eq!(snapshot::check(&mut conn, &world, "test", &file, &shape, &mine, HashSet::new()).unwrap().total, 1);
    restore_one(&mut h, &mut conn, "file:creature/2.toml");
    assert_eq!(x_of(&mut conn, &world, 2), 0.1);

    // Discard the delete: the row is back as it was, and Undo takes that back.
    let gone = by("deleted");
    assert!(h.discard(&mut conn, &gone).unwrap());
    assert_eq!(one(&mut conn, &world, 3).as_ref(), original.get(2));
    let last = h.latest_applied().unwrap();
    h.undo(&mut conn, last).unwrap();
    assert!(one(&mut conn, &world, 3).is_none());
    h.redo(&mut conn, last).unwrap();

    // With forge's own change undone too, the database is what the snapshot has.
    h.undo(&mut conn, first).unwrap();
    assert_eq!(all(&mut conn, &world), original);
    assert!(h.files(&mut conn).unwrap().is_empty());
    assert_eq!(snapshot::check(&mut conn, &world, "test", &file, &shape, &[], HashSet::new()).unwrap().total, 0);
    teardown(&mut conn, &world, &root);
}

/// A column forge didn't change, changed outside it on a row forge did change, is found too.
#[test]
fn a_column_changed_outside_forge_on_a_row_forge_changed_is_found() {
    use crate::changes::snapshot;
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "outmine");
    let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();
    let tracked = |h: &mut History, conn: &mut Conn| -> Vec<snapshot::Tracked> {
        let rows = h.tracked(conn).unwrap();
        rows.into_iter().filter_map(|(id, key, c)| Some(snapshot::Tracked { table: id.table, key, change: c? })).collect()
    };
    { let it = set_x(&mut conn, &world, 1, 12.5); h.record(&mut conn, "move 1", &[it]) }.unwrap();
    let shape = Tables::read(&mut conn, &world).unwrap();
    let mine = tracked(&mut h, &mut conn);
    let (file, _) = snapshot::take(&mut conn, &world, "test", &shape, &mine).unwrap();
    let check = |conn: &mut Conn, mine: &[snapshot::Tracked]| snapshot::check(conn, &world, "test", &file, &shape, mine, HashSet::new()).unwrap();

    // Someone else renames it: not forge's column, so no clash, but the snapshot sees it.
    conn.query_drop(format!("UPDATE {}.`creature` SET `comment` = 'theirs' WHERE `guid` = 1", q(&world))).unwrap();
    assert_eq!(h.sync(&mut conn).unwrap().clashes, 0);
    let found = check(&mut conn, &mine);
    assert_eq!(found.total, 1);
    let renamed = found.rows[0].clone();
    assert!(renamed.mine);
    assert_eq!(renamed.detail(), "comment \"Hogger\" → \"theirs\"");

    // Keep: the column joins forge's change of that row.
    let file = root.join("creature").join("1.toml");
    let only_moved = std::fs::read_to_string(&file).unwrap();
    assert!(h.keep(&mut conn, &renamed).unwrap());
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("comment = { was = \"Hogger\", set = \"theirs\" }") && text.contains("position_x"), "{text}");
    // Undone: the file is as it was and the row is listed again; redone, kept again.
    let keep = h.latest_applied().unwrap();
    h.undo(&mut conn, keep).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), only_moved);
    let (relisted, unlisted) = h.take_answered();
    assert_eq!((relisted.len(), unlisted.len()), (1, 0));
    assert_eq!(relisted[0].0, renamed);
    h.redo(&mut conn, keep).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    assert_eq!(h.take_answered().1, vec![renamed.clone()]);
    let mine = tracked(&mut h, &mut conn);
    assert_eq!(check(&mut conn, &mine).total, 0);
    assert_eq!(h.sync(&mut conn).unwrap().clashes, 0);

    // Discard another: only that column goes back.
    conn.query_drop(format!("UPDATE {}.`creature` SET `id` = 449 WHERE `guid` = 1", q(&world))).unwrap();
    let found = check(&mut conn, &mine);
    assert_eq!(found.total, 1);
    let o = found.rows[0].clone();
    let kept = std::fs::read_to_string(&file).unwrap();
    assert!(h.discard(&mut conn, &o).unwrap());
    let id_of = |conn: &mut Conn| -> u32 { conn.query_first(format!("SELECT `id` FROM {}.`creature` WHERE `guid` = 1", q(&world))).unwrap().unwrap() };
    assert_eq!((id_of(&mut conn), x_of(&mut conn, &world, 1)), (448, 12.5));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), kept, "a discard leaves the changes folder as it was");
    let mine = tracked(&mut h, &mut conn);
    assert_eq!(check(&mut conn, &mine).total, 0);
    // Undone: the row is as it was changed outside forge, listed again, not one of forge's.
    let discard = h.latest_applied().unwrap();
    h.undo(&mut conn, discard).unwrap();
    assert_eq!(id_of(&mut conn), 449);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), kept);
    assert_eq!(h.take_answered().0.len(), 1);
    assert_eq!(check(&mut conn, &mine).total, 1);
    h.redo(&mut conn, discard).unwrap();
    assert_eq!(id_of(&mut conn), 448);
    teardown(&mut conn, &world, &root);
}

/// Each change is restored on its own, newest first where they share a column; Undo
/// brings it back.
#[test]
fn a_change_is_restored_and_that_can_be_undone() {
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "putback");
    let original = all(&mut conn, &world);
    let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();
    { let it = set_x(&mut conn, &world, 1, 12.5); h.record(&mut conn, "Move creature Hogger (guid 1)", &[it]) }.unwrap();
    { let it = set_x(&mut conn, &world, 1, 13.5); h.record(&mut conn, "move again", &[it]) }.unwrap();
    let edited = all(&mut conn, &world);
    let list = h.changes(&mut conn).unwrap();
    assert_eq!(list.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["move again", "Move creature Hogger (guid 1)"]);
    assert_eq!(list[0].rows[0].cols[0].1, "position_x 12.5 → 13.5");

    // The newer one alone.
    assert_eq!(restore_one(&mut h, &mut conn, &list[0].id), 1);
    assert_eq!(x_of(&mut conn, &world, 1), 12.5);
    assert_eq!(h.changes(&mut conn).unwrap().len(), 1);
    let id = h.latest_applied().unwrap();
    h.undo(&mut conn, id).unwrap();
    assert_eq!(all(&mut conn, &world), edited);
    // The older one takes the newer one's move of the same column with it (it said so
    // first), and Undo brings both back.
    assert_eq!(h.changes(&mut conn).unwrap()[1].affected.iter().map(|a| (a.label.as_str(), a.whole)).collect::<Vec<_>>(), [("move again", true)]);
    restore_one(&mut h, &mut conn, &list[1].id);
    assert_eq!(all(&mut conn, &world), original);
    assert!(h.files(&mut conn).unwrap().is_empty());
    let id = h.latest_applied().unwrap();
    h.undo(&mut conn, id).unwrap();
    assert_eq!(all(&mut conn, &world), edited);
    assert_eq!(h.changes(&mut conn).unwrap().len(), 2);
    h.redo(&mut conn, id).unwrap();
    assert_eq!(all(&mut conn, &world), original);
    assert!(h.changes(&mut conn).unwrap().is_empty());
    teardown(&mut conn, &world, &root);
}

/// Restore one change (`h.restore` with that id alone); how many rows it wrote.
fn restore_one(h: &mut History, conn: &mut Conn, id: &str) -> usize {
    h.restore(conn, &BTreeSet::from([id.to_string()]), "test").unwrap()
}

/// Two changes to different columns of one row are two lines, each restored alone.
#[test]
fn changes_to_one_row_are_restored_alone() {
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "putcol");
    let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();
    let before = one(&mut conn, &world, 1).unwrap();
    let mut named = before.clone();
    named.iter_mut().find(|(c, _)| c == "comment").unwrap().1 = Value::Bytes(b"mine".to_vec());
    h.record(&mut conn, "Rename", &[Item { table: "creature".into(), before: Some(before), after: Some(named) }]).unwrap();
    { let it = set_x(&mut conn, &world, 1, 12.5); h.record(&mut conn, "Move", &[it]) }.unwrap();
    let list = h.changes(&mut conn).unwrap();
    assert_eq!(list.len(), 2);

    restore_one(&mut h, &mut conn, &list[1].id);
    let comment: String = conn.query_first(format!("SELECT `comment` FROM {}.`creature` WHERE `guid` = 1", q(&world))).unwrap().unwrap();
    assert_eq!((comment.as_str(), x_of(&mut conn, &world, 1)), ("Hogger", 12.5));
    let left = h.changes(&mut conn).unwrap();
    assert_eq!(left.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Move"]);
    // The last one goes: the record goes with it.
    restore_one(&mut h, &mut conn, &left[0].id);
    assert!(h.files(&mut conn).unwrap().is_empty());
    teardown(&mut conn, &world, &root);
}

/// A client table's rows go the same way: into the changes folder as a small file, into forge's
/// patch and the server's copy as the whole table; and the changes folder alone makes them again.
#[test]
fn a_client_table_row_is_changed_undone_and_made_again() {
    use crate::client::schemas::LOCK;
    use crate::client::tables::Client;
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "client");
    let data = root.join("game").join("Data");
    let server = root.join("game").join("server");
    std::fs::create_dir_all(server.join("5875").join("dbc")).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let client = Client::patch_alone(&data, Some(&server));
    let folder = root.join("changes");
    let mut h = History::new(&world, &folder, Applied::beside(&folder)).unwrap().with_client(client.clone());

    let table = client.read(&LOCK).unwrap();
    assert!(table.rows.is_empty());
    let mut lock = table.blank(7);
    crate::records::record::set_int(&mut lock, "Type0", 2);
    crate::records::record::set_int(&mut lock, "Index0", 1);
    crate::records::record::set_int(&mut lock, "Skill0", 25);
    let add = Item { table: "dbc:Lock".into(), before: None, after: Some(lock.clone()) };
    let id = h.record(&mut conn, "Edit gameobject Battered Chest (2843)", &[add]).unwrap();
    assert!(folder.join("client").join("Lock").join("7.toml").is_file());
    assert_eq!(client.read(&LOCK).unwrap().find(7), Some(&lock));
    let copy = server.join("5875").join("dbc").join("Lock.dbc");
    assert_eq!(std::fs::read(&copy).unwrap(), client.file(&LOCK).unwrap().to_bytes(), "the server reads the same table");

    let mut harder = lock.clone();
    crate::records::record::set_int(&mut harder, "Skill0", 75);
    let change = Item { table: "dbc:Lock".into(), before: Some(lock.clone()), after: Some(harder.clone()) };
    let second = h.record(&mut conn, "Edit gameobject Battered Chest (2843)", &[change]).unwrap();
    assert_eq!(client.read(&LOCK).unwrap().find(7), Some(&harder));
    h.undo(&mut conn, second).unwrap();
    assert_eq!(client.read(&LOCK).unwrap().find(7), Some(&lock));
    h.redo(&mut conn, second).unwrap();

    // The patch and the server's copy lost (a client put back as shipped): the changes folder
    // makes them again.
    std::fs::remove_file(client.patch()).unwrap();
    std::fs::remove_file(&copy).unwrap();
    let mut h = History::new(&world, &folder, Applied::beside(&folder)).unwrap().with_client(client.clone());
    let done = h.sync(&mut conn).unwrap();
    assert_eq!((done.written, done.clashes), (1, 0));
    assert!(done.tables.contains("dbc:Lock"));
    assert_eq!(client.read(&LOCK).unwrap().find(7), Some(&harder));
    assert!(copy.is_file());

    // Restored: the row is gone from the game and the changes folder.
    let only = h.changes(&mut conn).unwrap()[0].id.clone();
    restore_one(&mut h, &mut conn, &only);
    assert!(client.read(&LOCK).unwrap().find(7).is_none());
    assert!(!folder.join("client").exists());
    let _ = id;
    teardown(&mut conn, &world, &root);
}

/// A key that changes leaves one row and makes another; both are tracked.
#[test]
fn a_row_that_changes_key_is_two_rows_to_the_folder() {
    let Some(mut conn) = test_db() else { return };
    let (world, root) = setup(&mut conn, "rekey");
    let original = all(&mut conn, &world);
    let mut h = History::new(&world, &root, Applied::beside(&root)).unwrap();
    let before = one(&mut conn, &world, 2).unwrap();
    let mut after = before.clone();
    after[0].1 = Value::UInt(20);
    let id = h.record(&mut conn, "renumber", &[Item { table: "creature".into(), before: Some(before), after: Some(after) }]).unwrap();
    let files: Vec<String> = h.files(&mut conn).unwrap().into_iter().collect();
    assert_eq!(files, vec!["creature/2.toml".to_string(), "creature/20.toml".to_string()]);
    h.undo(&mut conn, id).unwrap();
    assert_eq!(all(&mut conn, &world), original);
    teardown(&mut conn, &world, &root);
}
