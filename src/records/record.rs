//! Records for the editors: one thing (a quest, later a creature or an item) as its rows in
//! several tables. An editor loads a record, edits a copy, and Save turns the differences into
//! one history entry ([`diff`]): rows only in the copy are inserted, rows only in the original
//! deleted, rows in both but changed updated (matched by primary key, or by every value in a
//! table without one).
//!
//! Values keep their MySQL types, as read ([`crate::changes::history::read_rows`]), so an unchanged row
//! compares equal and undo matches exactly. New rows start from [`Record::defaults`], which
//! [`crate::records::sql::default_row`] types the same way.

use std::collections::HashMap;

use mysql::{Conn, Value};

use crate::changes::history::{q, read_rows, History, HistoryError, Item, Row};

/// The client build VMaNGOS serves (1.12.1): of a table's rows by `build`, the one it uses is
/// the newest at or below it ([`served`]).
pub const BUILD: i64 = 5875;

/// Which of these rows (one thing's, by `build`) the server uses.
pub fn served(rows: &[Row]) -> Option<usize> {
    rows.iter().enumerate().filter(|(_, r)| int(r, "build") <= BUILD).max_by_key(|(_, r)| int(r, "build")).map(|(i, _)| i)
}

/// One table's rows in a record.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub table: String,
    pub rows: Vec<Row>,
}

/// A record as loaded: its parts, a new-row template per table, and each integer column's range.
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub parts: Vec<Part>,
    pub defaults: HashMap<String, Row>,
    /// (table, column) → the integer range its type allows.
    pub limits: HashMap<(String, String), (i64, i64)>,
}

impl Record {
    pub fn rows(&self, table: &str) -> &[Row] {
        self.parts
            .iter()
            .find(|p| p.table == table)
            .map_or(&[], |p| p.rows.as_slice())
    }

    pub fn rows_mut(&mut self, table: &str) -> &mut Vec<Row> {
        if let Some(i) = self.parts.iter().position(|p| p.table == table) {
            return &mut self.parts[i].rows;
        }
        self.parts.push(Part {
            table: table.to_string(),
            rows: Vec::new(),
        });
        &mut self.parts.last_mut().unwrap().rows
    }

    /// A new row for `table` with these values set (each kept in its column's type).
    #[cfg(test)]
    pub fn new_row(&self, table: &str, set: &[(&str, i64)]) -> Option<Row> {
        let mut row = self.defaults.get(table)?.clone();
        for (c, v) in set {
            set_int(&mut row, c, *v);
        }
        Some(row)
    }
}

pub fn get<'a>(row: &'a Row, column: &str) -> Option<&'a Value> {
    row.iter().find(|(c, _)| c == column).map(|(_, v)| v)
}

pub fn get_mut<'a>(row: &'a mut Row, column: &str) -> Option<&'a mut Value> {
    row.iter_mut().find(|(c, _)| c == column).map(|(_, v)| v)
}

/// An integer column's value (0 when missing or not a number).
pub fn int(row: &Row, column: &str) -> i64 {
    match get(row, column) {
        Some(Value::Int(i)) => *i,
        Some(Value::UInt(u)) => *u as i64,
        Some(Value::Float(f)) => *f as i64,
        Some(Value::Double(d)) => *d as i64,
        Some(Value::Bytes(b)) => std::str::from_utf8(b)
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0),
        _ => 0,
    }
}

/// A FLOAT as it reads: the shortest decimal that is still the same 32-bit number (1.02,
/// where its bits widened to 64 would read 1.0199999809265137).
pub fn plain(f: f32) -> f64 {
    f.to_string().parse().unwrap_or(f64::from(f))
}

pub fn float(row: &Row, column: &str) -> f64 {
    match get(row, column) {
        Some(Value::Float(f)) => *f as f64,
        Some(Value::Double(d)) => *d,
        _ => int(row, column) as f64,
    }
}

pub fn text(row: &Row, column: &str) -> String {
    match get(row, column) {
        Some(Value::Bytes(b)) => String::from_utf8_lossy(b).into_owned(),
        Some(Value::NULL) | None => String::new(),
        Some(v) => format!("{}", int_of(v)),
    }
}

fn int_of(v: &Value) -> i64 {
    match v {
        Value::Int(i) => *i,
        Value::UInt(u) => *u as i64,
        _ => 0,
    }
}

/// Set an integer column, in its type.
pub fn set_int(row: &mut Row, column: &str, x: i64) {
    if let Some(v) = get_mut(row, column) {
        *v = match v {
            Value::UInt(_) => Value::UInt(x.max(0) as u64),
            Value::Float(_) => Value::Float(x as f32),
            Value::Double(_) => Value::Double(x as f64),
            Value::Bytes(_) => Value::Bytes(x.to_string().into_bytes()),
            _ => Value::Int(x),
        };
    }
}

pub fn set_float(row: &mut Row, column: &str, x: f64) {
    if let Some(v) = get_mut(row, column) {
        *v = match v {
            Value::Double(_) => Value::Double(x),
            Value::Int(_) | Value::UInt(_) => {
                return set_int(row, column, x.round() as i64);
            }
            _ => Value::Float(x as f32),
        };
    }
}

/// Set a text column; an empty text on a NULL column stays NULL.
pub fn set_text(row: &mut Row, column: &str, s: &str) {
    if let Some(v) = get_mut(row, column) {
        if s.is_empty() && *v == Value::NULL {
            return;
        }
        *v = Value::Bytes(s.as_bytes().to_vec());
    }
}

/// The history items that turn `before` into `after` for one table, rows matched by `pk` (every
/// value when the table has no primary key: [`diff_keyless`]).
pub fn diff(table: &str, pk: &[String], before: &[Row], after: &[Row]) -> Vec<Item> {
    if pk.is_empty() {
        return diff_keyless(table, before, after);
    }
    let key = |r: &Row| History::key_json(&History::key_of(pk, r));
    let old: HashMap<String, &Row> = before.iter().map(|r| (key(r), r)).collect();
    let new: HashMap<String, &Row> = after.iter().map(|r| (key(r), r)).collect();
    let mut items = Vec::new();
    // Deletes first, in the original order, so a key that moves frees its old slot.
    for r in before {
        if !new.contains_key(&key(r)) {
            items.push(Item {
                table: table.into(),
                before: Some(r.clone()),
                after: None,
            });
        }
    }
    let mut seen = std::collections::HashSet::new();
    for r in after {
        let k = key(r);
        if !seen.insert(k.clone()) {
            continue;
        }
        match old.get(&k) {
            None => items.push(Item {
                table: table.into(),
                before: None,
                after: Some(r.clone()),
            }),
            Some(o) if !crate::changes::history::same_row(o, r) => items.push(Item {
                table: table.into(),
                before: Some((*o).clone()),
                after: Some(r.clone()),
            }),
            _ => {}
        }
    }
    items
}

/// [`diff`] for a table without a key (script steps): a row is its values, and a table may hold
/// the same row twice. A row whose count is the same before and after is left alone; one whose
/// count changed has every copy deleted and every new copy inserted (deletes first). The
/// changes folder keys such a row by its values, so the deletes and inserts of one row cancel
/// out there, and the game ends with exactly the copies asked for.
pub fn diff_keyless(table: &str, before: &[Row], after: &[Row]) -> Vec<Item> {
    let key = |r: &Row| History::key_json(&History::key_of(&[], r));
    let count = |rows: &[Row]| {
        let mut n: HashMap<String, usize> = HashMap::new();
        for r in rows {
            *n.entry(key(r)).or_default() += 1;
        }
        n
    };
    let (old, new) = (count(before), count(after));
    let moved = |k: &String| old.get(k) != new.get(k);
    let mut items: Vec<Item> = before
        .iter()
        .filter(|r| moved(&key(r)))
        .map(|r| Item { table: table.into(), before: Some(r.clone()), after: None })
        .collect();
    items.extend(
        after
            .iter()
            .filter(|r| moved(&key(r)))
            .map(|r| Item { table: table.into(), before: None, after: Some(r.clone()) }),
    );
    items
}

/// The items that turn record `before` into `after`, every part.
pub fn diff_record(
    h: &mut History,
    conn: &mut Conn,
    before: &Record,
    after: &Record,
) -> Result<Vec<Item>, HistoryError> {
    let mut tables: Vec<&str> = before.parts.iter().map(|p| p.table.as_str()).collect();
    for p in &after.parts {
        if !tables.contains(&p.table.as_str()) {
            tables.push(&p.table);
        }
    }
    let mut items = Vec::new();
    for t in tables {
        let pk = h.key_columns(conn, t)?;
        items.extend(diff(t, &pk, before.rows(t), after.rows(t)));
    }
    Ok(items)
}

/// Read a record: for each (table, column, value), the rows of `world.table` where column =
/// value, with the tables' new-row templates and integer ranges. Missing tables are skipped.
pub fn load(
    conn: &mut Conn,
    world: &str,
    specs: &[(&str, &str, Value)],
) -> Result<Record, HistoryError> {
    let mut rec = Record::default();
    for (table, column, value) in specs {
        if !crate::records::sql::has_column(conn, world, table, column)? {
            continue;
        }
        let rows = read_rows(
            conn,
            &format!(
                "SELECT * FROM {}.{} WHERE {} = ?",
                q(world),
                q(table),
                q(column)
            ),
            vec![value.clone()],
        )?;
        rec.rows_mut(table).extend(rows);
        if !rec.defaults.contains_key(*table) {
            rec.defaults
                .insert(table.to_string(), crate::records::sql::default_row(conn, world, table)?);
            for (c, range) in int_ranges(conn, world, table)? {
                rec.limits.insert((table.to_string(), c), range);
            }
        }
    }
    Ok(rec)
}

type Ranges = Vec<(String, (i64, i64))>;

/// Each integer column's range, from its type.
fn int_ranges(
    conn: &mut Conn,
    world: &str,
    table: &str,
) -> Result<Ranges, HistoryError> {
    use mysql::prelude::Queryable;
    let cols: Vec<(String, String, String)> = conn.exec(
        "SELECT `COLUMN_NAME`, `DATA_TYPE`, `COLUMN_TYPE` FROM information_schema.`COLUMNS` \
         WHERE `TABLE_SCHEMA` = ? AND `TABLE_NAME` = ?",
        (world, table),
    )?;
    Ok(cols
        .into_iter()
        .filter_map(|(c, data, full)| {
            let unsigned = full.contains("unsigned");
            let bits = match data.as_str() {
                "tinyint" => 8,
                "smallint" => 16,
                "mediumint" => 24,
                "int" => 32,
                "bigint" => 63,
                _ => return None,
            };
            let range = if unsigned {
                (0, (1i64 << bits.min(63)) - 1)
            } else {
                (-(1i64 << (bits - 1)), (1i64 << (bits - 1)) - 1)
            };
            Some((c, range))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, quest: i64, x: f32) -> Row {
        vec![
            ("id".into(), Value::Int(id)),
            ("quest".into(), Value::Int(quest)),
            ("x".into(), Value::Float(x)),
        ]
    }

    #[test]
    fn diff_finds_inserts_updates_and_deletes() {
        let pk = vec!["id".to_string(), "quest".to_string()];
        let before = vec![row(1, 5, 0.0), row(2, 5, 0.0), row(3, 5, 0.0)];
        let after = vec![row(1, 5, 0.0), row(2, 5, 1.5), row(4, 5, 0.0)];
        let items = diff("t", &pk, &before, &after);
        assert_eq!(items.len(), 3);
        assert!(matches!(&items[0], Item { before: Some(b), after: None, .. } if int(b, "id") == 3));
        assert!(matches!(&items[1], Item { before: Some(_), after: Some(a), .. } if float(a, "x") == 1.5));
        assert!(matches!(&items[2], Item { before: None, after: Some(a), .. } if int(a, "id") == 4));
        assert!(diff("t", &pk, &before, &before).is_empty());
        // Without a key, a changed row is a delete and an insert.
        assert_eq!(diff("t", &[], &before, &after).len(), 4);
    }

    #[test]
    fn rows_without_a_key_are_counted() {
        let (a, b) = (row(1, 5, 0.0), row(2, 5, 0.0));
        // The same row twice, unchanged: nothing.
        assert!(diff("t", &[], &[a.clone(), a.clone(), b.clone()], &[a.clone(), b.clone(), a.clone()]).is_empty());
        // One copy of two removed: both go, one comes back (the folder's lines cancel out).
        let items = diff("t", &[], &[a.clone(), a.clone(), b.clone()], &[a.clone(), b.clone()]);
        let deletes = items.iter().filter(|i| i.after.is_none()).count();
        let inserts = items.iter().filter(|i| i.before.is_none()).count();
        assert_eq!((deletes, inserts), (2, 1));
        assert!(items.iter().all(|i| i.before.as_ref().or(i.after.as_ref()) == Some(&a)));
        // Deletes come before inserts.
        assert!(items[0].after.is_none() && items[2].before.is_none());
    }

    #[test]
    fn setters_keep_the_type() {
        let mut r = vec![
            ("a".into(), Value::Int(1)),
            ("b".into(), Value::Float(1.0)),
            ("c".into(), Value::NULL),
            ("d".into(), Value::UInt(1)),
        ];
        set_int(&mut r, "a", 7);
        set_float(&mut r, "b", 2.5);
        set_text(&mut r, "c", "");
        set_int(&mut r, "d", -3);
        assert_eq!(r[0].1, Value::Int(7));
        assert_eq!(r[1].1, Value::Float(2.5));
        assert_eq!(r[2].1, Value::NULL);
        assert_eq!(r[3].1, Value::UInt(0));
        set_text(&mut r, "c", "hi");
        assert_eq!(text(&r, "c"), "hi");
    }
}
