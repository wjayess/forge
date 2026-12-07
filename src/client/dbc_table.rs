//! Editable `.dbc` tables (WDBC) for the editors that change client data: a table is read whole,
//! its records become [`Row`]s (the same shape the database editors use, so the field widgets and
//! `records/record.rs` getters work on them), and [`DbcTable::to_bytes`] writes it back with a fresh
//! string block. A [`Schema`] names the fields and their kinds; a field the schema doesn't know
//! keeps its raw number.
//!
//! The record layout is plain WDBC: a 20-byte header (`WDBC`, records, fields, record size,
//! string block size), the records (4 bytes per field), then the strings (offset 0 = "").

use anyhow::{bail, Result};
use mysql::Value;

use crate::changes::history::Row;

/// What a field holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An unsigned number or an id.
    UInt,
    /// A signed number.
    Int,
    Float,
    /// An offset into the string block.
    Str,
}

/// A DBC's fields in order: (column name, kind).
pub struct Schema {
    /// The file's name in `DBFilesClient` (and in VMaNGOS' `dbc` folder).
    pub file: &'static str,
    pub fields: &'static [(&'static str, Kind)],
}

impl Schema {
    /// Its path inside the client's archives.
    pub fn archive_path(&self) -> String {
        format!("DBFilesClient\\{}", self.file)
    }
}

/// A whole DBC, editable.
#[derive(Clone, Debug, PartialEq)]
pub struct DbcTable {
    /// Column names (the schema's, `fieldN` past it).
    pub columns: Vec<(String, Kind)>,
    /// Records in file order.
    pub rows: Vec<Row>,
    /// The file's string block as read: written back first, so a field the schema doesn't know
    /// (a raw offset) still points at its text, and an untouched table writes back unchanged.
    pub strings: Vec<u8>,
}

impl DbcTable {
    pub fn parse(schema: &Schema, bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 20 || &bytes[0..4] != b"WDBC" {
            bail!("{} is not a WDBC file", schema.file);
        }
        let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let (records, fields, record_size, string_size) =
            (word(4) as usize, word(8) as usize, word(12) as usize, word(16) as usize);
        let strings_at = 20 + records * record_size;
        if record_size != fields * 4 || bytes.len() < strings_at + string_size {
            bail!("{} is truncated or has an odd record size", schema.file);
        }
        let columns: Vec<(String, Kind)> = (0..fields)
            .map(|f| match schema.fields.get(f) {
                Some((name, kind)) => (name.to_string(), *kind),
                None => (format!("field{f}"), Kind::UInt),
            })
            .collect();
        let strings = &bytes[strings_at..strings_at + string_size];
        let string_at = |off: u32| -> Vec<u8> {
            let rest = strings.get(off as usize..).unwrap_or(&[]);
            let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
            rest[..end].to_vec()
        };
        let mut rows = Vec::with_capacity(records);
        for r in 0..records {
            let at = 20 + r * record_size;
            let row: Row = columns
                .iter()
                .enumerate()
                .map(|(f, (name, kind))| {
                    let raw = word(at + f * 4);
                    let v = match kind {
                        Kind::UInt => Value::UInt(raw as u64),
                        Kind::Int => Value::Int(raw as i32 as i64),
                        Kind::Float => Value::Float(f32::from_bits(raw)),
                        Kind::Str => Value::Bytes(string_at(raw)),
                    };
                    (name.clone(), v)
                })
                .collect();
            rows.push(row);
        }
        Ok(Self {
            columns,
            rows,
            strings: strings.to_vec(),
        })
    }

    /// The file's bytes: records in order, strings shared when equal, "" at offset 0.
    pub fn to_bytes(&self) -> Vec<u8> {
        let fields = self.columns.len();
        let mut strings: Vec<u8> = if self.strings.first() == Some(&0) {
            self.strings.clone()
        } else {
            vec![0]
        };
        // Every string the old block holds, by its start, so equal text reuses it.
        let mut seen: std::collections::HashMap<Vec<u8>, u32> = Default::default();
        let mut start = 0;
        for (i, &b) in strings.iter().enumerate() {
            if b == 0 {
                if i > start {
                    seen.entry(strings[start..i].to_vec()).or_insert(start as u32);
                }
                start = i + 1;
            }
        }
        let mut records = Vec::with_capacity(self.rows.len() * fields * 4);
        for row in &self.rows {
            for (f, (name, kind)) in self.columns.iter().enumerate() {
                let v = row
                    .get(f)
                    .filter(|(c, _)| c == name)
                    .or_else(|| row.iter().find(|(c, _)| c == name))
                    .map(|(_, v)| v);
                let raw: u32 = match (kind, v) {
                    (Kind::Str, Some(Value::Bytes(b))) if !b.is_empty() => {
                        *seen.entry(b.clone()).or_insert_with(|| {
                            let at = strings.len() as u32;
                            strings.extend_from_slice(b);
                            strings.push(0);
                            at
                        })
                    }
                    (Kind::Str, _) => 0,
                    (Kind::Float, Some(Value::Float(x))) => x.to_bits(),
                    (Kind::Float, Some(Value::Double(x))) => (*x as f32).to_bits(),
                    (_, Some(Value::Int(i))) => *i as i32 as u32,
                    (_, Some(Value::UInt(u))) => *u as u32,
                    (_, Some(Value::Float(x))) => *x as i64 as u32,
                    (_, Some(Value::Double(x))) => *x as i64 as u32,
                    _ => 0,
                };
                records.extend_from_slice(&raw.to_le_bytes());
            }
        }
        let mut out = Vec::with_capacity(20 + records.len() + strings.len());
        out.extend_from_slice(b"WDBC");
        for w in [
            self.rows.len() as u32,
            fields as u32,
            (fields * 4) as u32,
            strings.len() as u32,
        ] {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out.extend_from_slice(&records);
        out.extend_from_slice(&strings);
        out
    }

    /// The row with this id (field 0).
    pub fn find(&self, id: u32) -> Option<&Row> {
        self.rows.iter().find(|r| id_of(r) == id)
    }

    /// Put `row` in place of the one with its id, or add it at the end (ids stay in order when
    /// it's past the last one, as every new id is).
    pub fn put(&mut self, row: Row) {
        let id = id_of(&row);
        match self.rows.iter_mut().find(|r| id_of(r) == id) {
            Some(old) => *old = row,
            None => {
                let at = self
                    .rows
                    .iter()
                    .position(|r| id_of(r) > id)
                    .unwrap_or(self.rows.len());
                self.rows.insert(at, row);
            }
        }
    }

    /// Take the row with this id out.
    pub fn remove(&mut self, id: u32) {
        self.rows.retain(|r| id_of(r) != id);
    }

    /// One past the highest id.
    pub fn next_id(&self) -> u32 {
        self.rows.iter().map(id_of).max().unwrap_or(0) + 1
    }

    /// A row of zeros (empty strings) with this id.
    pub fn blank(&self, id: u32) -> Row {
        self.columns
            .iter()
            .enumerate()
            .map(|(f, (name, kind))| {
                let v = match kind {
                    _ if f == 0 => Value::UInt(id as u64),
                    Kind::UInt => Value::UInt(0),
                    Kind::Int => Value::Int(0),
                    Kind::Float => Value::Float(0.0),
                    Kind::Str => Value::Bytes(Vec::new()),
                };
                (name.clone(), v)
            })
            .collect()
    }
}

/// A row's id (field 0).
pub fn id_of(row: &Row) -> u32 {
    match row.first().map(|(_, v)| v) {
        Some(Value::UInt(u)) => *u as u32,
        Some(Value::Int(i)) => *i as u32,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST: Schema = Schema {
        file: "Test.dbc",
        fields: &[
            ("ID", Kind::UInt),
            ("Name", Kind::Str),
            ("Scale", Kind::Float),
            ("Size", Kind::Int),
        ],
    };

    fn sample() -> DbcTable {
        let mut t = DbcTable {
            columns: TEST.fields.iter().map(|(n, k)| (n.to_string(), *k)).collect(),
            rows: Vec::new(),
            strings: Vec::new(),
        };
        for (id, name) in [(1u32, "Hogger"), (5, ""), (3, "Hogger")] {
            let mut r = t.blank(id);
            r[1].1 = Value::Bytes(name.as_bytes().to_vec());
            r[2].1 = Value::Float(1.5);
            r[3].1 = Value::Int(-1);
            t.put(r);
        }
        t
    }

    #[test]
    fn a_table_reads_back_what_it_wrote() {
        let t = sample();
        assert_eq!(
            t.rows.iter().map(id_of).collect::<Vec<_>>(),
            [1, 3, 5],
            "new ids go in order"
        );
        let bytes = t.to_bytes();
        // "" + "Hogger" once: the equal strings share one offset.
        assert_eq!(u32::from_le_bytes(bytes[16..20].try_into().unwrap()), 8);
        let back = DbcTable::parse(&TEST, &bytes).unwrap();
        assert_eq!(back.rows, t.rows);
        assert_eq!(back.to_bytes(), bytes, "read and written back unchanged");
        assert_eq!(back.next_id(), 6);
    }

    #[test]
    fn unknown_fields_keep_their_numbers() {
        let mut bytes = sample().to_bytes();
        // Read with a schema that knows only the id: the rest come back as raw numbers.
        let short = Schema {
            file: "Test.dbc",
            fields: &[("ID", Kind::UInt)],
        };
        let t = DbcTable::parse(&short, &bytes).unwrap();
        assert_eq!(t.columns[3].0, "field3");
        // Strings are raw offsets there; the old string block goes back with them.
        assert_eq!(t.to_bytes(), bytes);
        bytes.truncate(10);
        assert!(DbcTable::parse(&TEST, &bytes).is_err());
    }

    /// The real tables forge edits have the fields their schemas say and round-trip byte for
    /// byte (`FORGE_TEST_DATA`).
    #[test]
    fn the_real_edited_tables_round_trip() {
        let Some(mut chain) = crate::client::dbc::tests::chain() else { return };
        for schema in [&crate::client::schemas::DISPLAY_INFO, &crate::client::schemas::DISPLAY_EXTRA, &crate::client::schemas::FACTION, &crate::client::schemas::FACTION_TEMPLATE] {
            let bytes = chain.read_file(&schema.archive_path()).unwrap();
            let t = DbcTable::parse(schema, &bytes).unwrap();
            assert_eq!(t.columns.len(), schema.fields.len(), "{} has the schema's fields", schema.file);
            assert!(t.to_bytes() == bytes, "{} writes back byte for byte", schema.file);
        }
    }
}
