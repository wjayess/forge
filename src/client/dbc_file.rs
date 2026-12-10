//! A client table as its bytes: a row is read, put or taken out without reading the others,
//! and the file goes back exactly as it was but for the rows changed. This is how forge
//! changes every client table ([`crate::changes::history`] puts a change's rows here), and
//! how it reads one row of a table too large to read whole each time (Spell.dbc: 22,000 rows
//! of 173 fields).
//!
//! The layout is plain WDBC: a 20-byte header (`WDBC`, records, fields, record size, string
//! block size), the records (4 bytes a field), then the strings (offset 0 = "").

use std::collections::HashMap;

use anyhow::{bail, Result};
use mysql::Value;

use super::dbc_table::{blank_row, id_of, Kind, Schema};
use crate::changes::history::Row;

const HEADER: usize = 20;
/// A field's bytes.
const FIELD: usize = 4;

/// A whole DBC, kept as the file has it.
#[derive(Clone, Debug)]
pub struct DbcFile {
    /// Column names (the schema's, `fieldN` past it).
    columns: Vec<(String, Kind)>,
    /// The records, [`FIELD`] bytes a field.
    records: Vec<u8>,
    /// The string block as read; a new string goes at its end, so a field the schema doesn't
    /// know (a raw offset) still points at its text.
    strings: Vec<u8>,
    /// Where each string of the block starts, read when the first new string is put.
    known: Option<HashMap<Vec<u8>, u32>>,
}

impl DbcFile {
    pub fn parse(schema: &Schema, bytes: &[u8]) -> Result<Self> {
        if bytes.len() < HEADER || &bytes[0..4] != b"WDBC" {
            bail!("{} is not a WDBC file", schema.file);
        }
        let word = |i: usize| u32::from_le_bytes(bytes[i..i + FIELD].try_into().unwrap()) as usize;
        let (records, fields, record_size, string_size) = (word(4), word(8), word(12), word(16));
        let strings_at = HEADER + records * record_size;
        if record_size != fields * FIELD || bytes.len() < strings_at + string_size {
            bail!("{} is truncated or has an odd record size", schema.file);
        }
        let columns = (0..fields)
            .map(|f| match schema.fields.get(f) {
                Some((name, kind)) => (name.to_string(), *kind),
                None => (format!("field{f}"), Kind::UInt),
            })
            .collect();
        Ok(Self {
            columns,
            records: bytes[HEADER..strings_at].to_vec(),
            strings: bytes[strings_at..strings_at + string_size].to_vec(),
            known: None,
        })
    }

    pub fn columns(&self) -> &[(String, Kind)] {
        &self.columns
    }

    pub fn strings(&self) -> &[u8] {
        &self.strings
    }

    /// A record's bytes.
    fn width(&self) -> usize {
        self.columns.len() * FIELD
    }

    /// How many records it holds.
    pub fn len(&self) -> usize {
        match self.width() {
            0 => 0,
            width => self.records.len() / width,
        }
    }

    /// Field `f` of record `r`, as stored.
    fn word(&self, r: usize, f: usize) -> u32 {
        let at = r * self.width() + f * FIELD;
        u32::from_le_bytes(self.records[at..at + FIELD].try_into().unwrap())
    }

    /// The text at an offset of the string block.
    fn text(&self, offset: u32) -> &[u8] {
        let rest = self.strings.get(offset as usize..).unwrap_or(&[]);
        &rest[..rest.iter().position(|&b| b == 0).unwrap_or(rest.len())]
    }

    /// Which record has this id (field 0).
    fn position(&self, id: u32) -> Option<usize> {
        (0..self.len()).find(|&r| self.word(r, 0) == id)
    }

    fn row_at(&self, r: usize) -> Row {
        self.columns
            .iter()
            .enumerate()
            .map(|(f, (name, kind))| {
                let raw = self.word(r, f);
                let value = match kind {
                    Kind::UInt => Value::UInt(u64::from(raw)),
                    Kind::Int => Value::Int(i64::from(raw as i32)),
                    Kind::Float => Value::Float(f32::from_bits(raw)),
                    Kind::Str => Value::Bytes(self.text(raw).to_vec()),
                };
                (name.clone(), value)
            })
            .collect()
    }

    /// The row with this id.
    pub fn find(&self, id: u32) -> Option<Row> {
        self.position(id).map(|r| self.row_at(r))
    }

    /// Every row, in file order.
    pub fn rows(&self) -> impl Iterator<Item = Row> + '_ {
        (0..self.len()).map(|r| self.row_at(r))
    }

    /// A row of zeros (empty strings) with this id.
    pub fn blank(&self, id: u32) -> Row {
        blank_row(&self.columns, id)
    }

    /// One past the highest id.
    pub fn next_id(&self) -> u32 {
        (0..self.len()).map(|r| self.word(r, 0)).max().unwrap_or(0) + 1
    }

    /// Where `text` is in the string block, put at its end when it isn't there yet.
    fn offset_of(&mut self, text: &[u8]) -> u32 {
        let strings = &self.strings;
        let known = self.known.get_or_insert_with(|| {
            let mut known = HashMap::new();
            let mut start = 0;
            for (i, &b) in strings.iter().enumerate() {
                if b == 0 {
                    if i > start {
                        known.entry(strings[start..i].to_vec()).or_insert(start as u32);
                    }
                    start = i + 1;
                }
            }
            known
        });
        if let Some(&at) = known.get(text) {
            return at;
        }
        if self.strings.is_empty() {
            // Offset 0 is the empty string.
            self.strings.push(0);
        }
        let at = self.strings.len() as u32;
        self.strings.extend_from_slice(text);
        self.strings.push(0);
        known.insert(text.to_vec(), at);
        at
    }

    /// Put `row` in place of the one with its id, or add it (after the ids below its own, so
    /// ids stay in order when the file's are). A text the old row already had keeps its place
    /// in the string block, so a row put back unchanged leaves the file as it was.
    pub fn put(&mut self, row: &Row) {
        let id = id_of(row);
        let old = self.position(id);
        let mut record = Vec::with_capacity(self.width());
        for f in 0..self.columns.len() {
            let (name, kind) = self.columns[f].clone();
            let value = row.get(f).filter(|(c, _)| *c == name).or_else(|| row.iter().find(|(c, _)| *c == name)).map(|(_, v)| v);
            let raw: u32 = match (kind, value) {
                (Kind::Str, Some(Value::Bytes(text))) if !text.is_empty() => match old.map(|r| self.word(r, f)) {
                    Some(offset) if self.text(offset) == text.as_slice() => offset,
                    _ => self.offset_of(text),
                },
                (Kind::Str, _) => 0,
                (Kind::Float, Some(Value::Float(x))) => x.to_bits(),
                (Kind::Float, Some(Value::Double(x))) => (*x as f32).to_bits(),
                (_, Some(Value::Int(i))) => *i as i32 as u32,
                (_, Some(Value::UInt(u))) => *u as u32,
                (_, Some(Value::Float(x))) => *x as i64 as u32,
                (_, Some(Value::Double(x))) => *x as i64 as u32,
                _ => 0,
            };
            record.extend_from_slice(&raw.to_le_bytes());
        }
        let width = self.width();
        match old {
            Some(r) => self.records[r * width..(r + 1) * width].copy_from_slice(&record),
            None => {
                let at = (0..self.len()).find(|&r| self.word(r, 0) > id).unwrap_or(self.len()) * width;
                self.records.splice(at..at, record);
            }
        }
    }

    /// Take the row with this id out.
    pub fn remove(&mut self, id: u32) {
        if let Some(r) = self.position(id) {
            let width = self.width();
            self.records.drain(r * width..(r + 1) * width);
        }
    }

    /// The file's bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let strings: &[u8] = if self.strings.is_empty() { &[0] } else { &self.strings };
        let mut out = Vec::with_capacity(HEADER + self.records.len() + strings.len());
        out.extend_from_slice(b"WDBC");
        for count in [self.len(), self.columns.len(), self.width(), strings.len()] {
            out.extend_from_slice(&(count as u32).to_le_bytes());
        }
        out.extend_from_slice(&self.records);
        out.extend_from_slice(strings);
        out
    }
}

#[cfg(test)]
impl DbcFile {
    /// Tests: a file of the schema's fields with no rows.
    pub fn empty(schema: &Schema) -> Self {
        Self { columns: schema.fields.iter().map(|(n, k)| (n.to_string(), *k)).collect(), records: Vec::new(), strings: Vec::new(), known: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::dbc_table::DbcTable;

    const TEST: Schema = Schema {
        file: "Test.dbc",
        fields: &[("ID", Kind::UInt), ("Name", Kind::Str), ("Scale", Kind::Float), ("Size", Kind::Int)],
    };

    fn row(id: u32, name: &str) -> Row {
        vec![
            ("ID".into(), Value::UInt(u64::from(id))),
            ("Name".into(), Value::Bytes(name.as_bytes().to_vec())),
            ("Scale".into(), Value::Float(1.5)),
            ("Size".into(), Value::Int(-1)),
        ]
    }

    fn sample() -> DbcFile {
        let mut file = DbcFile::empty(&TEST);
        for (id, name) in [(1, "Hogger"), (5, ""), (3, "Hogger")] {
            file.put(&row(id, name));
        }
        file
    }

    #[test]
    fn a_file_reads_back_what_it_wrote() {
        let file = sample();
        assert_eq!(file.rows().map(|r| id_of(&r)).collect::<Vec<_>>(), [1, 3, 5], "new ids go in order");
        let bytes = file.to_bytes();
        // "" + "Hogger" once: the equal strings share one offset.
        assert_eq!(u32::from_le_bytes(bytes[16..20].try_into().unwrap()), 8);
        let back = DbcFile::parse(&TEST, &bytes).unwrap();
        assert_eq!(back.find(3), Some(row(3, "Hogger")));
        assert_eq!(back.to_bytes(), bytes, "read and written back unchanged");
        assert_eq!(back.next_id(), 6);
        assert_eq!(DbcTable::parse(&TEST, &bytes).unwrap().rows, back.rows().collect::<Vec<_>>(), "read whole, the same rows");
    }

    #[test]
    fn a_row_is_changed_and_taken_out_alone() {
        let mut file = sample();
        let before = file.to_bytes();
        file.put(&row(3, "Hogger"));
        assert_eq!(file.to_bytes(), before, "a row put back unchanged leaves the file as it was");
        file.put(&row(3, "Gruff"));
        assert_eq!(file.find(3), Some(row(3, "Gruff")));
        assert_eq!(file.find(1), Some(row(1, "Hogger")), "the others stay");
        file.remove(1);
        assert_eq!(file.rows().map(|r| id_of(&r)).collect::<Vec<_>>(), [3, 5]);
        assert_eq!(DbcFile::parse(&TEST, &file.to_bytes()).unwrap().find(3), Some(row(3, "Gruff")));
    }

    #[test]
    fn unknown_fields_keep_their_numbers() {
        let mut bytes = sample().to_bytes();
        // Read with a schema that knows only the id: the rest come back as raw numbers.
        let short = Schema { file: "Test.dbc", fields: &[("ID", Kind::UInt)] };
        let mut file = DbcFile::parse(&short, &bytes).unwrap();
        assert_eq!(file.columns()[3].0, "field3");
        // Strings are raw offsets there; the old string block goes back with them.
        let first = file.find(1).unwrap();
        file.put(&first);
        assert_eq!(file.to_bytes(), bytes);
        bytes.truncate(10);
        assert!(DbcFile::parse(&TEST, &bytes).is_err());
    }

    /// The real tables forge edits have the fields their schemas say, and every row put back
    /// as read leaves the file byte for byte as it was (`FORGE_TEST_DATA`).
    #[test]
    fn the_real_edited_tables_round_trip() {
        let Some(mut chain) = crate::client::dbc::tests::chain() else { return };
        for schema in crate::client::schemas::EDITABLE {
            let bytes = chain.read_file(&schema.archive_path()).unwrap();
            let mut file = DbcFile::parse(schema, &bytes).unwrap();
            assert_eq!(file.columns().len(), schema.fields.len(), "{} has the schema's fields", schema.file);
            for row in file.rows().collect::<Vec<_>>() {
                file.put(&row);
            }
            assert!(file.to_bytes() == bytes, "{} writes back byte for byte", schema.file);
        }
    }
}
