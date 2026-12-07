//! Tests of this folder's `mod.rs` and the files beside it: the check, the files' text, the summaries.

use super::*;

/// A shape for tests: `id` (and `patch` where a table has it) is the key; kinds by name.
pub(crate) struct TestShape;

impl Shape for TestShape {
    fn key(&self, table: &str) -> Vec<String> {
        match table {
            "creature_template" => vec!["entry".into(), "patch".into()],
            "no_key" => Vec::new(),
            _ => vec!["id".into()],
        }
    }

    fn columns(&self, table: &str) -> Vec<String> {
        let names: &[&str] = match table {
            "creature_template" => &["entry", "patch", "faction", "scale", "name", "rate"],
            "gameobject" => &["id", "x", "big", "note", "name", "flags"],
            _ => &["id", "faction", "level", "name"],
        };
        names.iter().map(|n| n.to_string()).collect()
    }

    fn kind(&self, _table: &str, column: &str) -> Kind {
        match column {
            "x" | "scale" => Kind::Float,
            "big" => Kind::UInt,
            "name" | "note" => Kind::Text,
            "rate" => Kind::Double,
            _ => Kind::Int,
        }
    }
}

fn row(cells: &[(&str, Value)]) -> Row {
    cells.iter().map(|(c, v)| (c.to_string(), v.clone())).collect()
}

fn text(s: &str) -> Value {
    Value::Bytes(s.as_bytes().to_vec())
}

#[test]
fn a_row_put_back_is_no_longer_tracked() {
    let a = row(&[("id", Value::Int(1)), ("faction", Value::Int(35)), ("name", text("Hogger"))]);
    let mut b = a.clone();
    b[1].1 = Value::Int(85);
    let c = merge(None, Some(&a), Some(&b)).unwrap();
    assert_eq!(c, Change::Changed(vec![Col { name: "faction".into(), was: Value::Int(35), set: Value::Int(85) }]));
    // A second change keeps the first "was"; back to it, nothing is left.
    let mut b2 = b.clone();
    b2[1].1 = Value::Int(90);
    let c2 = merge(Some(&c), Some(&b), Some(&b2)).unwrap();
    assert_eq!(c2, Change::Changed(vec![Col { name: "faction".into(), was: Value::Int(35), set: Value::Int(90) }]));
    assert_eq!(merge(Some(&c2), Some(&b2), Some(&a)), None);
}

/// A Restore that writes only the name, on a row whose level was put back outside forge
/// already: nothing is left in the file.
#[test]
fn a_column_put_back_outside_forge_leaves_the_file_with_the_next_write() {
    let c = Change::Changed(vec![
        Col { name: "name".into(), was: text("Yugrek"), set: text("Yugrek Boinghole") },
        Col { name: "level".into(), was: Value::UInt(55), set: Value::UInt(60) },
    ]);
    let before = row(&[("entry", Value::Int(11139)), ("name", text("Yugrek Boinghole")), ("level", Value::Int(55))]);
    let after = row(&[("entry", Value::Int(11139)), ("name", text("Yugrek")), ("level", Value::Int(55))]);
    assert_eq!(merge(Some(&c), Some(&before), Some(&after)), None);
    // One changed outside forge since stays, as it is now.
    let other = row(&[("entry", Value::Int(11139)), ("name", text("Yugrek")), ("level", Value::Int(58))]);
    let mut b2 = other.clone();
    b2[1].1 = text("Yugrek Boinghole");
    assert_eq!(
        merge(Some(&c), Some(&b2), Some(&other)),
        Some(Change::Changed(vec![Col { name: "level".into(), was: Value::UInt(55), set: Value::Int(58) }]))
    );
}

/// Each change is its own line, newest first, with each row it wrote; a row's steps go
/// into its file and come back as they were.
#[test]
fn each_change_is_listed_and_kept_in_the_file() {
    let dir = std::env::temp_dir().join(format!("forge-summary-{}", std::process::id()));
    let mut content = Content::empty(&dir);
    let key = |patch: u64| vec![("entry".to_string(), Value::UInt(11139)), ("patch".to_string(), Value::UInt(patch))];
    let col = |name: &str, was: Value, set: Value| Col { name: name.into(), was, set };
    let renamed = Change::Changed(vec![col("name", text("Yugrek"), text("Yugrek Boinghole"))]);
    let leveled = Change::Changed(vec![col("scale", Value::Float(1.0), Value::Float(2.0))]);
    let both = Change::Changed(vec![col("scale", Value::Float(1.0), Value::Float(2.0)), col("name", text("Yugrek"), text("Yugrek Boinghole"))]);
    let row1 = Id::of("creature_template", &key(1));
    let row0 = Id::of("creature_template", &key(0));
    content.put(row1.clone(), key(1), Some(both));
    content.put(row0.clone(), key(0), Some(leveled.clone()));
    let step = |id: &str, time: u64, label: &str, change: &Change| Logged { id: id.into(), time, label: label.into(), change: change.clone() };
    content.apply(&LogOp::Add(row1.clone(), key(1), step("1", 100, "Rename", &renamed)), true);
    content.apply(&LogOp::Add(row1.clone(), key(1), step("2", 200, "Scale", &leveled)), true);
    content.apply(&LogOp::Add(row0.clone(), key(0), step("2", 200, "Scale", &leveled)), true);

    let list = content.changes();
    assert_eq!(list.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Scale", "Rename"]);
    assert_eq!(list[1].rows, vec![RowSummary { head: String::new(), how: "changed", cols: vec![("name".into(), "name \"Yugrek\" → \"Yugrek Boinghole\"".into())] }]);
    assert_eq!(list[0].rows.iter().map(|r| r.head.as_str()).collect::<Vec<_>>(), ["creature_template 11139 / 0", "creature_template 11139 / 1"]);

    // In the file and back.
    let entries = content.in_file(&row1.file());
    let text = file_text("Scale", &entries, &content.logs);
    let (_, back) = read_file(&text, &TestShape).unwrap();
    let steps: Vec<&str> = back.iter().flat_map(|(_, s)| s.iter().map(|l| l.label.as_str())).collect();
    assert_eq!(steps, ["Scale", "Rename", "Scale"], "{text}");
    assert_eq!(back.iter().find(|(e, _)| e.id == row1).unwrap().1[0], step("1", 100, "Rename", &renamed));

    // Taken out and put back where it was.
    let op = LogOp::Remove(row1.clone(), 0, step("1", 100, "Rename", &renamed));
    content.apply(&op, true);
    assert_eq!(content.changes().len(), 1);
    content.apply(&op, false);
    assert_eq!(content.log(&row1)[0].label, "Rename");
}

/// Restoring an older change takes the same columns from later ones: a later change left
/// with nothing goes, one with other columns keeps them. Undoing the steps puts them back.
#[test]
fn an_older_restore_takes_its_columns_from_later_changes() {
    let dir = std::env::temp_dir().join(format!("forge-plan-{}", std::process::id()));
    let mut content = Content::empty(&dir);
    let key = vec![("id".to_string(), Value::Int(1))];
    let id = Id::of("creature", &key);
    let col = |name: &str, was: i64, set: i64| Col { name: name.into(), was: Value::Int(was), set: Value::Int(set) };
    let step = |sid: &str, time: u64, cols: Vec<Col>| Logged { id: sid.into(), time, label: "Edit creature Hogger (1)".into(), change: Change::Changed(cols) };
    content.put(id.clone(), key.clone(), Some(Change::Changed(vec![col("faction", 1, 3), col("level", 5, 9)])));
    for st in [step("a", 1, vec![col("faction", 1, 2)]), step("b", 2, vec![col("faction", 2, 3), col("level", 5, 9)]), step("c", 3, vec![col("faction", 3, 3)])] {
        content.apply(&LogOp::Add(id.clone(), key.clone(), st), true);
    }
    let before = content.log(&id).to_vec();
    let plan = content.restore_plan(&BTreeSet::from(["a".to_string()]));
    assert_eq!(plan.rows.len(), 1);
    assert_eq!(plan.rows[0].goal, Goal::Cols { cols: vec![("faction".into(), Value::Int(1))], base: None });
    assert_eq!(
        plan.affected.iter().map(|a| (a.id.as_str(), a.whole, a.cols.clone())).collect::<Vec<_>>(),
        [("b", false, vec!["faction".to_string()]), ("c", true, vec!["faction".to_string()])]
    );
    for op in &plan.ops {
        content.apply(op, true);
    }
    assert_eq!(content.log(&id), [step("b", 2, vec![col("level", 5, 9)])]);
    for op in plan.ops.iter().rev() {
        content.apply(op, false);
    }
    assert_eq!(content.log(&id), before);
    // One thing changed, with its three changes.
    let records = content.records();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].changes.len(), 3);
}

/// A value set back cancels with the change it undoes: 55 → 60, 60 → 70, then 70 → 60
/// leaves "55 → 60"; then 60 → 55 leaves nothing of level (the faction stays).
#[test]
fn a_value_set_back_cancels_out() {
    let id = Id::of("creature", &[("id".to_string(), Value::Int(1))]);
    let col = |name: &str, was: i64, set: i64| Col { name: name.into(), was: Value::Int(was), set: Value::Int(set) };
    let step = |sid: &str, cols: Vec<Col>| Logged { id: sid.into(), time: 1, label: "Edit creature Hogger (1)".into(), change: Change::Changed(cols) };
    let log = vec![step("a", vec![col("level", 55, 60), col("faction", 1, 2)]), step("b", vec![col("level", 60, 70)])];
    let (ops, left) = cancel_back(&id, &log, vec![col("level", 70, 60)]);
    assert!(left.is_empty());
    assert_eq!(ops, [LogOp::Remove(id.clone(), 1, log[1].clone())]);

    let log = vec![log[0].clone()];
    let (ops, left) = cancel_back(&id, &log, vec![col("level", 60, 55), col("name", 0, 1)]);
    assert_eq!(left, [col("name", 0, 1)]);
    assert_eq!(ops, [LogOp::Put(id.clone(), log[0].clone(), step("a", vec![col("faction", 1, 2)]))]);
}

#[test]
fn a_label_names_the_thing_changed() {
    assert_eq!(subject("Edit creature Hogger (448)"), ("creature 448".into(), "Creature Hogger (448)".into()));
    assert_eq!(subject("Delete gameobject Chest (2843) and its lists"), ("gameobject 2843".into(), "Gameobject Chest (2843)".into()));
    assert_eq!(subject("Move creature Hogger (guid 1)"), ("creature guid 1".into(), "Creature spawn Hogger (guid 1)".into()));
    assert_eq!(subject("Snap gameobject Mailbox (guid 7) to ground"), ("gameobject guid 7".into(), "Gameobject spawn Mailbox (guid 7)".into()));
    assert_eq!(subject("Edit display 11 (Gnoll)"), ("display 11".into(), "Display 11 (Gnoll)".into()));
    assert_eq!(subject("Edit quest The (Real) Deal (7)"), ("quest 7".into(), "Quest The (Real) Deal (7)".into()));
    assert_eq!(subject("Keep: creature_template 448 / 1"), ("other creature_template 448 / 1".into(), "creature_template 448 / 1".into()));
}

#[test]
fn added_and_deleted_rows_fold_together() {
    let a = row(&[("id", Value::Int(7)), ("name", text("New"))]);
    let new = merge(None, None, Some(&a)).unwrap();
    assert_eq!(new, Change::New(a.clone()));
    // Edited: still new, with the latest values. Deleted: as if it never was.
    let mut a2 = a.clone();
    a2[1].1 = text("Newer");
    assert_eq!(merge(Some(&new), Some(&a), Some(&a2)), Some(Change::New(a2.clone())));
    assert_eq!(merge(Some(&new), Some(&a2), None), None);
    // A changed row deleted remembers the row as it first was; added back the same, nothing.
    let ch = merge(None, Some(&a), Some(&a2)).unwrap();
    let del = merge(Some(&ch), Some(&a2), None).unwrap();
    assert_eq!(del, Change::Deleted(a.clone()));
    assert_eq!(merge(Some(&del), None, Some(&a)), None);
    assert!(matches!(merge(Some(&del), None, Some(&a2)), Some(Change::Changed(_))));
}

#[test]
fn a_row_is_written_only_from_a_state_forge_knows() {
    let was = row(&[("id", Value::Int(1)), ("faction", Value::Int(35)), ("level", Value::Int(5))]);
    let mut set = was.clone();
    set[1].1 = Value::Int(85);
    let now = merge(None, Some(&was), Some(&set)).unwrap();
    // Already as wanted; still as it was (a fresh database); changed by something else.
    assert_eq!(step(Some(&now), None, Some(&set)), Step::Fine);
    assert_eq!(step(Some(&now), None, Some(&was)), Step::Write(Some(set.clone())));
    let mut other = was.clone();
    other[1].1 = Value::Int(12);
    assert!(matches!(step(Some(&now), None, Some(&other)), Step::Conflict(_)));
    // A column forge never changed may hold anything, and is kept.
    let mut moved = was.clone();
    moved[2].1 = Value::Int(60);
    let mut want = moved.clone();
    want[1].1 = Value::Int(85);
    assert_eq!(step(Some(&now), None, Some(&moved)), Step::Write(Some(want)));
    // No longer in the changes folder: back to what it was.
    assert_eq!(step(None, Some(&now), Some(&set)), Step::Write(Some(was.clone())));
    assert_eq!(step(None, Some(&now), Some(&was)), Step::Fine);
    assert_eq!(step(Some(&now), None, None), Step::Conflict("the row is gone".into()));
}

#[test]
fn new_and_deleted_rows_are_checked_too() {
    let r = row(&[("id", Value::Int(9)), ("name", text("Golgol"))]);
    let new = Change::New(r.clone());
    assert_eq!(step(Some(&new), None, None), Step::Write(Some(r.clone())));
    assert_eq!(step(Some(&new), None, Some(&r)), Step::Fine);
    let mut theirs = r.clone();
    theirs[1].1 = text("Someone else's");
    assert_eq!(step(Some(&new), None, Some(&theirs)), Step::Conflict("another row already has this id".into()));
    // Taken out of the changes folder: removed again, unless it was changed since.
    assert_eq!(step(None, Some(&new), Some(&r)), Step::Write(None));
    assert!(matches!(step(None, Some(&new), Some(&theirs)), Step::Conflict(_)));
    assert_eq!(step(None, Some(&new), None), Step::Fine);
    let del = Change::Deleted(r.clone());
    assert_eq!(step(Some(&del), None, Some(&r)), Step::Write(None));
    assert_eq!(step(Some(&del), None, None), Step::Fine);
    assert!(matches!(step(Some(&del), None, Some(&theirs)), Step::Conflict(_)));
    assert_eq!(step(None, Some(&del), None), Step::Write(Some(r.clone())));
    // An edit to a row forge added (the changes folder moved on since it was applied).
    let mut r2 = r.clone();
    r2[1].1 = text("Golgol the Elder");
    assert_eq!(step(Some(&Change::New(r2.clone())), Some(&new), Some(&r)), Step::Write(Some(r2)));
}

#[test]
fn keeping_what_is_there_follows_only_what_still_differs() {
    let was = row(&[("id", Value::Int(1)), ("faction", Value::Int(35)), ("level", Value::Int(5))]);
    let mut set = was.clone();
    set[1].1 = Value::Int(85);
    set[2].1 = Value::Int(9);
    let now = merge(None, Some(&was), Some(&set)).unwrap();
    let mut theirs = was.clone();
    theirs[1].1 = Value::Int(12);
    // faction is theirs now (still not what it was); level is back to what it was.
    assert_eq!(
        adopted(Some(&now), Some(&theirs)),
        Some(Change::Changed(vec![Col { name: "faction".into(), was: Value::Int(35), set: Value::Int(12) }]))
    );
    assert_eq!(adopted(Some(&Change::New(was.clone())), Some(&theirs)), None);
}

#[test]
fn a_file_reads_back_exactly() {
    let key = vec![("entry".to_string(), Value::Int(448)), ("patch".to_string(), Value::Int(0))];
    let changed = Entry {
        id: Id::of("creature_template", &key),
        key,
        change: Change::Changed(vec![
            Col { name: "faction".into(), was: Value::Int(20), set: Value::Int(85) },
            Col { name: "scale".into(), was: Value::Float(0.1), set: Value::Float(-8913.23) },
            Col { name: "name".into(), was: Value::NULL, set: text("Hogger \"the\" Gnoll\n$B\\ ü") },
            Col { name: "rate".into(), was: Value::Double(1.0), set: Value::Double(0.333_333_333_333) },
        ]),
    };
    let new_row = row(&[
        ("id", Value::Int(7)),
        ("x", Value::Float(1.0e-7)),
        ("big", Value::UInt(u64::MAX)),
        ("note", Value::NULL),
        ("name", Value::Bytes(vec![0xff, 0x00, 0x41])),
        ("flags", Value::Int(-3)),
    ]);
    let key = vec![("id".to_string(), Value::Int(7))];
    let new = Entry { id: Id::of("gameobject", &key), key, change: Change::New(new_row.clone()) };
    let key = vec![("id".to_string(), Value::Int(8))];
    let mut gone_row = new_row;
    gone_row[0].1 = Value::Int(8);
    let gone = Entry { id: Id::of("gameobject", &key), key, change: Change::Deleted(gone_row) };
    let text = file_text("Edit creature Hogger (448)", &[&changed, &new, &gone], &BTreeMap::new());
    let (label, back) = read_file(&text, &TestShape).unwrap();
    assert_eq!(label, "Edit creature Hogger (448)");
    assert_eq!(back.len(), 3, "{text}");
    assert_eq!(back[0].0, changed, "{text}");
    assert_eq!(back[1].0, new, "{text}");
    assert_eq!(back[2].0, gone, "{text}");
}

#[test]
fn every_f32_text_reads_back_as_itself() {
    let mut bits: u32 = 0x9e37_79b9;
    for _ in 0..200_000 {
        // A cheap scramble over every exponent.
        bits ^= bits << 13;
        bits ^= bits >> 17;
        bits ^= bits << 5;
        let f = f32::from_bits(bits);
        if !f.is_finite() {
            continue;
        }
        let y: f64 = format!("{f:?}").parse().unwrap();
        assert_eq!(nearest_f32(y).to_bits(), f.to_bits(), "{f:?}");
    }
}

#[test]
fn rows_go_to_a_file_named_by_their_id() {
    let id = |table: &str, v: Value| Id::of(table, &[("id".to_string(), v)]).file();
    assert_eq!(id("creature_template", Value::Int(448)), "creature_template/448.toml");
    assert_eq!(id("dbc:Lock", Value::UInt(57)), "client/Lock/57.toml");
    assert_eq!(id("script_texts", text("plain_name")), "script_texts/plain_name.toml");
    let odd = id("script_texts", text("a/b: c"));
    assert!(odd.starts_with("script_texts/a_b__c-") && odd.ends_with(".toml"), "{odd}");
    assert_ne!(odd, id("script_texts", text("a/b; c")));
}

#[test]
fn the_folder_is_saved_and_read_again() {
    let root = crate::testing::temp_dir("content");
    let mut content = Content::empty(&root);
    let a = row(&[("id", Value::Int(1)), ("faction", Value::Int(35))]);
    let mut b = a.clone();
    b[1].1 = Value::Int(85);
    let key = vec![("id".to_string(), Value::Int(1))];
    let id = Id::of("creature", &key);
    let mut files = BTreeSet::new();
    files.insert(content.put(id.clone(), key.clone(), merge(None, Some(&a), Some(&b))));
    let key2 = vec![("id".to_string(), Value::Int(2))];
    let mut second = b.clone();
    second[0].1 = Value::Int(2);
    files.insert(content.put(Id::of("creature", &key2), key2, Some(Change::New(second))));
    content.save(&files, Some("Move creature")).unwrap();
    assert!(root.join("creature").join("1.toml").is_file());

    let (back, bad) = Content::open(&root, &TestShape).unwrap();
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(back.entries().count(), 2);
    assert_eq!(back.get(&id), content.get(&id));
    // Rows without steps read as one change per file, dated by the file.
    let mut now = back.changes();
    now.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(now.iter().map(|c| (c.id.as_str(), c.label.as_str(), c.rows[0].how)).collect::<Vec<_>>(),
        [("file:creature/1.toml", "Move creature", "changed"), ("file:creature/2.toml", "Move creature", "added")]);
    assert!(now.iter().all(|c| c.time > 0));

    // Put back: the file and its folder's entry go.
    let mut files = BTreeSet::new();
    files.insert(content.put(id.clone(), key, None));
    content.save(&files, None).unwrap();
    assert!(!root.join("creature").join("1.toml").exists());
    assert!(root.join("creature").join("2.toml").is_file());
    std::fs::remove_dir_all(&root).ok();
}
