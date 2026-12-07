//! Tests of `snapshot.rs`: what a check finds, on rows as the snapshot stores them.

use super::*;
use crate::changes::content::Col;

fn table() -> Table {
    Table::new(
        "creature_template",
        vec![("entry".into(), Kind::UInt), ("patch".into(), Kind::UInt), ("name".into(), Kind::Text), ("scale".into(), Kind::Float)],
        &["entry".into(), "patch".into()],
    )
}

fn row(entry: u64, name: &str, scale: f32) -> Vec<Value> {
    // As MySQL gives it: signed, though the columns are unsigned.
    vec![Value::Int(entry as i64), Value::Int(0), Value::Bytes(name.as_bytes().to_vec()), Value::Float(scale)]
}

fn key(entry: u64) -> Vec<(String, Value)> {
    // As a changes-folder file gives it: typed by the column, unsigned.
    vec![("entry".into(), Value::UInt(entry)), ("patch".into(), Value::UInt(0))]
}

/// A snapshot of `rows`, then a check against `now`.
fn run(t: &Table, rows: Vec<Vec<Value>>, tracked_then: &[Tracked], now: Vec<Vec<Value>>, tracked_now: &[Tracked]) -> Checked {
    let then: Vec<&Tracked> = tracked_then.iter().collect();
    let mut w = Writer::new(t, &then);
    for r in rows {
        w.row(r).unwrap();
    }
    let mut body = Vec::new();
    let n = w.finish(Some(7), &mut body).unwrap();
    let file = file_bytes("db", Info { taken: 1, rows: n, tables: 1 }, &body);
    let (info, blocks) = parse(&file, "db").unwrap();
    assert_eq!(info, Info { taken: 1, rows: n, tables: 1 });
    assert!(parse(&file, "other").is_err(), "another database's snapshot is never used");
    let block = &blocks[t.name.as_str()];
    assert_eq!(block.sum, Some(7));
    let mut out = Checked::default();
    let tracked: Vec<&Tracked> = tracked_now.iter().collect();
    let mut c = Comparer::new(t, block, &tracked).unwrap();
    for r in now {
        c.row(r, &mut out).unwrap();
    }
    c.finish(&mut out).unwrap();
    out
}

#[test]
fn values_come_back_exactly() {
    let all = vec![
        Value::NULL,
        Value::Int(-5),
        Value::UInt(u64::MAX),
        Value::Float(1.1),
        Value::Double(-0.0),
        Value::Bytes(vec![0, 255, b'a']),
        Value::Date(2026, 12, 6, 14, 3, 59, 7),
        Value::Time(true, 3, 4, 5, 6, 7),
    ];
    let (mut bytes, mut starts) = (Vec::new(), Vec::new());
    encode(&all, &mut bytes, &mut starts);
    assert_eq!(values(&bytes).unwrap(), all);
    let mut again = Vec::new();
    spans(&bytes, &mut again).unwrap();
    assert_eq!(again, starts);
    assert!(values(&bytes[..bytes.len() - 1]).is_err(), "a file cut short is said, not guessed at");
}

#[test]
fn rows_added_changed_and_deleted_outside_are_found() {
    let t = table();
    let then = vec![row(1, "Wolf", 1.0), row(2, "Boar", 1.0), row(3, "Bear", 1.5)];
    let now = vec![row(1, "Wolf", 1.0), row(2, "Big Boar", 1.0), row(4, "Cat", 1.0)];
    let out = run(&t, then, &[], now, &[]);
    assert_eq!(out.total, 3);
    let by = |how: &str| out.rows.iter().find(|r| r.how() == how).unwrap();
    assert_eq!(by("changed").detail(), "name \"Boar\" → \"Big Boar\"");
    assert_eq!(by("changed").key, vec![("entry".to_string(), Value::Int(2)), ("patch".to_string(), Value::Int(0))]);
    assert_eq!(by("added").now.as_ref().unwrap()[2].1, Value::Bytes(b"Cat".to_vec()));
    assert_eq!(by("deleted").was.as_ref().unwrap()[0].1, Value::Int(3));
}

#[test]
fn rows_forge_changed_go_in_as_they_were_and_are_skipped_while_tracked() {
    let t = table();
    let renamed = Tracked {
        table: t.name.clone(),
        key: key(2),
        change: Change::Changed(vec![Col { name: "name".into(), was: Value::Bytes(b"Boar".to_vec()), set: Value::Bytes(b"Hog".to_vec()) }]),
    };
    let added = Tracked { table: t.name.clone(), key: key(9), change: Change::New(t.named(row(9, "Mine", 1.0))) };
    let removed = Tracked { table: t.name.clone(), key: key(3), change: Change::Deleted(t.named(row(3, "Bear", 1.5))) };
    let tracked = vec![renamed, added, removed];
    // The database with forge's three changes in it.
    let with = vec![row(1, "Wolf", 1.0), row(2, "Hog", 1.0), row(9, "Mine", 1.0)];
    // Still tracked: nothing to say.
    assert_eq!(run(&t, with.clone(), &tracked, with.clone(), &tracked).total, 0);
    // All three restored: the database is what the snapshot has.
    let without = vec![row(1, "Wolf", 1.0), row(2, "Boar", 1.0), row(3, "Bear", 1.5)];
    assert_eq!(run(&t, with.clone(), &tracked, without, &[]).total, 0);
    // No longer tracked but still there: they differ from the snapshot.
    assert_eq!(run(&t, with.clone(), &tracked, with.clone(), &[]).total, 3);
    // A column forge didn't change, changed outside it on a row forge renamed: found, as
    // the row would be without forge's change.
    let scaled = vec![row(1, "Wolf", 1.0), row(2, "Hog", 2.0), row(9, "Mine", 1.0)];
    let out = run(&t, with.clone(), &tracked, scaled, &tracked);
    assert_eq!(out.total, 1);
    assert!(out.rows[0].mine);
    assert_eq!(out.rows[0].detail(), "scale 1 → 2");
    // forge's own column changed outside it: a clash, not this check's.
    let named = vec![row(1, "Wolf", 1.0), row(2, "Pig", 1.0), row(9, "Mine", 1.0)];
    assert_eq!(run(&t, with, &tracked, named, &tracked).total, 0);
}

#[test]
fn a_files_rows_are_kept_past_the_limit() {
    let t = table();
    let now: Vec<Vec<Value>> = (1..=(LIMIT as u64 + 20)).map(|i| row(i, "New", 1.0)).collect();
    let mut out = Checked { always: HashSet::from(["creature_template/510.toml".to_string()]), ..Default::default() };
    for r in now {
        let named = t.named(r);
        out.push(Outside { table: t.name.clone(), key: t.key_row(&named), was: None, now: Some(named), mine: false });
    }
    assert_eq!(out.rows.len(), LIMIT + 1);
    assert_eq!(out.rows.last().unwrap().key[0].1, Value::Int(510));
}

#[test]
fn a_table_without_a_key_counts_its_rows() {
    let t = Table::new("t", vec![("a".into(), Kind::Int), ("b".into(), Kind::Int)], &[]);
    let r = |a: i64, b: i64| vec![Value::Int(a), Value::Int(b)];
    // The same row twice, then once: one of them was deleted.
    let out = run(&t, vec![r(1, 1), r(1, 1), r(2, 2)], &[], vec![r(1, 1), r(2, 2), r(3, 3)], &[]);
    assert_eq!(out.total, 2);
    assert_eq!(out.rows.iter().filter(|o| o.how() == "deleted").count(), 1);
    assert_eq!(out.rows.iter().filter(|o| o.how() == "added").count(), 1);
}

#[test]
fn only_the_first_rows_are_kept() {
    let t = table();
    let now: Vec<Vec<Value>> = (1..=(LIMIT as u64 + 20)).map(|i| row(i, "New", 1.0)).collect();
    let out = run(&t, Vec::new(), &[], now, &[]);
    assert_eq!((out.rows.len(), out.total), (LIMIT, LIMIT + 20));
}

#[test]
fn a_database_names_its_file() {
    assert_eq!(file_name("127.0.0.1:3306/mangos"), "forge-snapshot-127.0.0.1-3306-mangos.bin");
}

/// Against the real world database, read only: `cargo test snapshot_of_the_real -- --ignored
/// --nocapture` with `FORGE_REAL_DB=<user>:<password>@<host>:<port>/<world>`.
#[test]
#[ignore]
fn snapshot_of_the_real_database_matches_it() {
    let Some((mut conn, world)) = crate::testing::real_db() else { return };
    let world = world.as_str();
    let shape = Tables::read(&mut conn, world).unwrap();
    let start = std::time::Instant::now();
    let (file, info) = take(&mut conn, world, "real", &shape, &[]).unwrap();
    println!("taken in {:.1?}: {} rows, {} tables, {:.1} MB", start.elapsed(), info.rows, info.tables, file.len() as f64 / 1048576.0);
    let start = std::time::Instant::now();
    let out = check(&mut conn, world, "real", &file, &shape, &[], HashSet::new()).unwrap();
    println!("checked in {:.1?}: {} outside, notes {:?}", start.elapsed(), out.total, out.notes);
    assert_eq!(out.total, 0);
    // With no checksum to go by, every table is compared row by row.
    let (_, mut blocks) = parse(&file, "real").unwrap();
    let start = std::time::Instant::now();
    let mut all = Checked::default();
    for t in &tables(&mut conn, world, &shape).unwrap() {
        let block = blocks.remove(&t.name).unwrap();
        let mut c = Comparer::new(t, &block, &[]).unwrap();
        each_row(&mut conn, world, t, |values| c.row(values, &mut all)).unwrap();
        c.finish(&mut all).unwrap();
    }
    println!("every row compared in {:.1?}: {} outside", start.elapsed(), all.total);
    assert_eq!(all.total, 0);
}
