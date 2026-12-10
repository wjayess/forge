//! A client `.dbc` table (WDBC) read whole, for the editors that list or search one: its
//! records become [`Row`]s (the same shape the database editors use, so the field widgets and
//! `records/record.rs` getters work on them). A [`Schema`] names the fields and their kinds; a
//! field the schema doesn't know keeps its raw number.
//!
//! A table is never changed here: a change's rows go into [`super::dbc_file::DbcFile`], the
//! table as its bytes, which also reads one row without the rest.

use anyhow::Result;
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

/// A whole DBC, as rows.
#[derive(Clone, Debug, PartialEq)]
pub struct DbcTable {
    /// Column names (the schema's, `fieldN` past it).
    pub columns: Vec<(String, Kind)>,
    /// Records in file order.
    pub rows: Vec<Row>,
    /// The file's string block as read.
    pub strings: Vec<u8>,
}

impl DbcTable {
    pub fn parse(schema: &Schema, bytes: &[u8]) -> Result<Self> {
        let file = super::dbc_file::DbcFile::parse(schema, bytes)?;
        Ok(Self { columns: file.columns().to_vec(), rows: file.rows().collect(), strings: file.strings().to_vec() })
    }

    /// The row with this id (field 0).
    pub fn find(&self, id: u32) -> Option<&Row> {
        self.rows.iter().find(|r| id_of(r) == id)
    }

    /// One past the highest id.
    pub fn next_id(&self) -> u32 {
        self.rows.iter().map(id_of).max().unwrap_or(0) + 1
    }

    /// A row of zeros (empty strings) with this id.
    pub fn blank(&self, id: u32) -> Row {
        blank_row(&self.columns, id)
    }
}

/// A row of zeros (empty strings) with this id, for a table of these columns.
pub fn blank_row(columns: &[(String, Kind)], id: u32) -> Row {
    columns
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

/// A row's id (field 0).
pub fn id_of(row: &Row) -> u32 {
    match row.first().map(|(_, v)| v) {
        Some(Value::UInt(u)) => *u as u32,
        Some(Value::Int(i)) => *i as u32,
        _ => 0,
    }
}
