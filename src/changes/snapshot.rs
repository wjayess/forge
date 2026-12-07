//! The snapshot: one compressed copy of the world database's rows as they are *without*
//! forge's changes, in a file beside `forge.toml` ([`file_name`], one per database). It is how
//! forge finds what was changed outside it (SQL run by hand, a GM command, a VMaNGOS update):
//! a row forge doesn't track that is no longer what the snapshot has.
//!
//! - [`take`] reads every table and writes the file's bytes. A row forge changed goes in as it
//!   was before forge (so it matches again once the change is restored); one forge added is
//!   left out; one forge removed goes in.
//! - [`check`] compares the database with the file. Each table's `CHECKSUM TABLE` is kept, so
//!   a table nobody touched since isn't read at all; the others are compared row by row, by
//!   key. A row forge changed is compared as it would be without forge's change, so a
//!   column forge didn't touch that was changed outside it is found too (the columns forge
//!   changed are [`crate::changes::history`]'s own check, a clash). Rows forge added or removed are
//!   skipped: that check covers the whole of those.
//!
//! Client tables (`dbc:…`) are not in it: forge writes those whole, from the changes folder.
//!
//! The file: [`MAGIC`], the database it is of, when it was taken, its row and table counts,
//! then a block per table (name, columns, checksum, row count, the rows deflated). Values
//! keep their MySQL types, as everywhere in forge.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::Path;

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::content::{self, Change, Kind, Shape};
use crate::changes::history::{q, same_cell, same_row, Row, Tables};

const MAGIC: &[u8; 16] = b"forge snapshot 1";

/// How many rows changed outside forge are kept to show (the rest are only counted).
pub const LIMIT: usize = 500;

/// Tables the server writes by itself while it runs (`ObjectMgr::SaveVariable`): never forge's
/// to track, so not in the snapshot.
const SERVER_OWN: &[&str] = &["variables"];

const CUT: &str = "the snapshot file is cut short";

/// The snapshot file's name for a database ("127.0.0.1:3306/mangos"), beside `forge.toml`.
pub fn file_name(tag: &str) -> String {
    let plain: String = tag.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '-' }).collect();
    format!("forge-snapshot-{plain}.bin")
}

/// A row forge tracks: its table, key and what forge made of it.
#[derive(Clone, Debug)]
pub struct Tracked {
    pub table: String,
    pub key: Vec<(String, Value)>,
    pub change: Change,
}

/// What a snapshot file holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info {
    /// When it was taken, in seconds since 1970.
    pub taken: u64,
    pub rows: u64,
    pub tables: u32,
}

/// A row that is not what the snapshot has.
#[derive(Clone, Debug, PartialEq)]
pub struct Outside {
    pub table: String,
    pub key: Vec<(String, Value)>,
    /// The snapshot's row (`None`: it has none, the row was added).
    pub was: Option<Row>,
    /// The database's row when it was checked (`None`: deleted); for a row forge changed, as
    /// it would be without forge's change.
    pub now: Option<Row>,
    /// A row forge changed: only columns forge didn't change differ.
    pub mine: bool,
}

/// What a [`check`] found.
#[derive(Clone, Debug, Default)]
pub struct Checked {
    /// The first [`LIMIT`] rows.
    pub rows: Vec<Outside>,
    /// How many there are in all.
    pub total: usize,
    /// Tables that couldn't be compared, each with why.
    pub notes: Vec<String>,
    pub info: Info,
    /// Changes-folder files whose rows are all kept, past [`LIMIT`] too.
    pub always: HashSet<String>,
}

impl Checked {
    fn push(&mut self, row: Outside) {
        self.total += 1;
        if self.rows.len() < LIMIT || (!self.always.is_empty() && self.always.contains(&content::Id::of(&row.table, &row.key).file())) {
            self.rows.push(row);
        }
    }
}

impl Outside {
    /// "added", "changed" or "deleted".
    pub fn how(&self) -> &'static str {
        match (&self.was, &self.now) {
            (None, _) => "added",
            (_, None) => "deleted",
            _ => "changed",
        }
    }

    /// A changed row's columns: "faction 14 → 35, rank 0 → 1 and 2 more".
    pub fn detail(&self) -> String {
        let (Some(was), Some(now)) = (&self.was, &self.now) else { return String::new() };
        let cols: Vec<String> = now
            .iter()
            .filter_map(|(name, set)| {
                let old = was.iter().find(|(c, _)| c == name).map(|(_, v)| v)?;
                (!same_cell(old, set)).then(|| format!("{name} {} → {}", content::shown_text(old), content::shown_text(set)))
            })
            .collect();
        let more = cols.len().saturating_sub(3);
        let mut text = cols.into_iter().take(3).collect::<Vec<_>>().join(", ");
        if more > 0 {
            text.push_str(&format!(" and {more} more"));
        }
        text
    }
}

// ---------------------------------------------------------------------------------------------
// Values as bytes.

fn put(out: &mut Vec<u8>, v: &Value) {
    match v {
        Value::NULL => out.push(0),
        Value::Int(i) => {
            out.push(1);
            out.extend_from_slice(&i.to_le_bytes());
        }
        // MySQL hands every whole number that fits back signed, unsigned columns too: one
        // typed unsigned (a changes-folder file's key) is stored the same, or it never matches.
        Value::UInt(u) if i64::try_from(*u).is_ok() => {
            out.push(1);
            out.extend_from_slice(&(*u as i64).to_le_bytes());
        }
        Value::UInt(u) => {
            out.push(2);
            out.extend_from_slice(&u.to_le_bytes());
        }
        Value::Float(f) => {
            out.push(3);
            out.extend_from_slice(&f.to_bits().to_le_bytes());
        }
        Value::Double(d) => {
            out.push(4);
            out.extend_from_slice(&d.to_bits().to_le_bytes());
        }
        Value::Bytes(b) => {
            out.push(5);
            out.extend_from_slice(&(b.len() as u32).to_le_bytes());
            out.extend_from_slice(b);
        }
        Value::Date(y, mo, d, h, mi, s, us) => {
            out.push(6);
            out.extend_from_slice(&y.to_le_bytes());
            out.extend_from_slice(&[*mo, *d, *h, *mi, *s]);
            out.extend_from_slice(&us.to_le_bytes());
        }
        Value::Time(neg, d, h, mi, s, us) => {
            out.push(7);
            out.push(u8::from(*neg));
            out.extend_from_slice(&d.to_le_bytes());
            out.extend_from_slice(&[*h, *mi, *s]);
            out.extend_from_slice(&us.to_le_bytes());
        }
    }
}

/// Bytes being read.
struct In<'a>(&'a [u8]);

impl<'a> In<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.0.len() < n {
            return Err(CUT.into());
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().expect("two bytes")))
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("four bytes")))
    }

    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("eight bytes")))
    }

    fn text(&mut self) -> Result<String, String> {
        let n = self.u32()? as usize;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }

    fn value(&mut self) -> Result<Value, String> {
        Ok(match self.u8()? {
            0 => Value::NULL,
            1 => Value::Int(self.u64()? as i64),
            2 => Value::UInt(self.u64()?),
            3 => Value::Float(f32::from_bits(self.u32()?)),
            4 => Value::Double(f64::from_bits(self.u64()?)),
            5 => {
                let n = self.u32()? as usize;
                Value::Bytes(self.take(n)?.to_vec())
            }
            6 => {
                let y = self.u16()?;
                let b = self.take(5)?;
                Value::Date(y, b[0], b[1], b[2], b[3], b[4], self.u32()?)
            }
            7 => {
                let neg = self.u8()? != 0;
                let d = self.u32()?;
                let b = self.take(3)?;
                Value::Time(neg, d, b[0], b[1], b[2], self.u32()?)
            }
            _ => return Err("the snapshot file holds something forge can't read".into()),
        })
    }

    /// Step over one value.
    fn pass(&mut self) -> Result<(), String> {
        let n = match self.u8()? {
            0 => 0,
            1 | 2 | 4 => 8,
            3 => 4,
            5 => self.u32()? as usize,
            6 => 11,
            7 => 12,
            _ => return Err("the snapshot file holds something forge can't read".into()),
        };
        self.take(n).map(|_| ())
    }
}

fn put_text(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

/// A value typed as the database gives the column (a changes-folder file may hand a number
/// back signed where the column is unsigned).
fn normal(kind: Kind, v: &Value) -> Value {
    match (kind, v) {
        (Kind::UInt, Value::Int(i)) if *i >= 0 => Value::UInt(*i as u64),
        (Kind::Int, Value::UInt(u)) if i64::try_from(*u).is_ok() => Value::Int(*u as i64),
        (Kind::Float, Value::Double(d)) => Value::Float(*d as f32),
        (Kind::Double, Value::Float(f)) => Value::Double(f64::from(*f)),
        _ => v.clone(),
    }
}

/// A row's values as bytes, and where each starts (one more than there are values).
fn encode(values: &[Value], row: &mut Vec<u8>, starts: &mut Vec<usize>) {
    row.clear();
    starts.clear();
    for v in values {
        starts.push(row.len());
        put(row, v);
    }
    starts.push(row.len());
}

/// Where each value of a stored row starts.
fn spans(row: &[u8], starts: &mut Vec<usize>) -> Result<(), String> {
    starts.clear();
    let mut inp = In(row);
    while !inp.0.is_empty() {
        starts.push(row.len() - inp.0.len());
        inp.pass()?;
    }
    starts.push(row.len());
    Ok(())
}

fn values(row: &[u8]) -> Result<Vec<Value>, String> {
    let mut inp = In(row);
    let mut out = Vec::new();
    while !inp.0.is_empty() {
        out.push(inp.value()?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// A table.

/// One table: its columns in order, and which of them are its key (none: the whole row is).
pub struct Table {
    name: String,
    cols: Vec<(String, Kind)>,
    key: Vec<usize>,
}

impl Table {
    pub fn new(name: &str, cols: Vec<(String, Kind)>, key: &[String]) -> Self {
        let key = key.iter().filter_map(|k| cols.iter().position(|(c, _)| c == k)).collect();
        Self { name: name.to_string(), cols, key }
    }

    /// A row's values in the table's column order, typed as the database gives them.
    fn ordered(&self, row: &[(String, Value)]) -> Vec<Value> {
        self.cols
            .iter()
            .map(|(name, kind)| row.iter().find(|(c, _)| c == name).map_or(Value::NULL, |(_, v)| normal(*kind, v)))
            .collect()
    }

    fn named(&self, values: Vec<Value>) -> Row {
        self.cols.iter().map(|(c, _)| c.clone()).zip(values).collect()
    }

    /// A row's key as [`crate::changes::history::History::key_of`] gives it.
    fn key_row(&self, row: &Row) -> Vec<(String, Value)> {
        if self.key.is_empty() {
            return row.clone();
        }
        self.key.iter().filter_map(|&i| row.get(i).cloned()).collect()
    }

    /// The key's bytes of an encoded row.
    fn key_bytes(&self, row: &[u8], starts: &[usize], key: &mut Vec<u8>) {
        key.clear();
        if self.key.is_empty() {
            key.extend_from_slice(row);
            return;
        }
        for &i in &self.key {
            key.extend_from_slice(&row[starts[i]..starts[i + 1]]);
        }
    }

    /// The same bytes for a tracked row's key.
    fn tracked_key(&self, key: &[(String, Value)]) -> Vec<u8> {
        let mut out = Vec::new();
        if self.key.is_empty() {
            for v in self.ordered(key) {
                put(&mut out, &v);
            }
            return out;
        }
        for &i in &self.key {
            let (name, kind) = &self.cols[i];
            let v = key.iter().find(|(c, _)| c == name).map_or(Value::NULL, |(_, v)| normal(*kind, v));
            put(&mut out, &v);
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Writing a table's block.

struct Writer<'a> {
    t: &'a Table,
    /// The rows of this table forge tracks, by key bytes.
    mine: HashMap<Vec<u8>, &'a Change>,
    enc: DeflateEncoder<Vec<u8>>,
    rows: u64,
    row: Vec<u8>,
    starts: Vec<usize>,
    key: Vec<u8>,
}

impl<'a> Writer<'a> {
    fn new(t: &'a Table, tracked: &[&'a Tracked]) -> Self {
        Self {
            t,
            mine: tracked.iter().map(|r| (t.tracked_key(&r.key), &r.change)).collect(),
            enc: DeflateEncoder::new(Vec::new(), Compression::default()),
            rows: 0,
            row: Vec::new(),
            starts: Vec::new(),
            key: Vec::new(),
        }
    }

    fn store(&mut self) -> Result<(), String> {
        self.enc.write_all(&(self.row.len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;
        self.enc.write_all(&self.row).map_err(|e| e.to_string())?;
        self.rows += 1;
        Ok(())
    }

    /// One row of the database, as it is now.
    fn row(&mut self, values: Vec<Value>) -> Result<(), String> {
        encode(&values, &mut self.row, &mut self.starts);
        if !self.mine.is_empty() {
            self.t.key_bytes(&self.row, &self.starts, &mut self.key);
            if let Some(change) = self.mine.remove(&self.key) {
                // The row as it was before forge; one forge added isn't there without forge.
                let actual = self.t.named(values);
                match content::forced(None, Some(change), Some(&actual)) {
                    Ok(Some(was)) => encode(&self.t.ordered(&was), &mut self.row, &mut self.starts),
                    _ => return Ok(()),
                }
            }
        }
        self.store()
    }

    /// The block, added to `out`. Returns its row count.
    fn finish(mut self, sum: Option<u64>, out: &mut Vec<u8>) -> Result<u64, String> {
        // Rows forge removed are there without forge.
        let gone: Vec<&Change> = self.mine.drain().map(|(_, c)| c).collect();
        for change in gone {
            if let Change::Deleted(was) = change {
                encode(&self.t.ordered(was), &mut self.row, &mut self.starts);
                self.store()?;
            }
        }
        let data = self.enc.finish().map_err(|e| e.to_string())?;
        put_text(out, &self.t.name);
        out.extend_from_slice(&(self.t.cols.len() as u32).to_le_bytes());
        for (c, _) in &self.t.cols {
            put_text(out, c);
        }
        out.push(u8::from(sum.is_some()));
        out.extend_from_slice(&sum.unwrap_or(0).to_le_bytes());
        out.extend_from_slice(&self.rows.to_le_bytes());
        out.extend_from_slice(&(data.len() as u64).to_le_bytes());
        out.extend_from_slice(&data);
        Ok(self.rows)
    }
}

fn file_bytes(tag: &str, info: Info, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 64 + tag.len());
    out.extend_from_slice(MAGIC);
    put_text(&mut out, tag);
    out.extend_from_slice(&info.taken.to_le_bytes());
    out.extend_from_slice(&info.rows.to_le_bytes());
    out.extend_from_slice(&info.tables.to_le_bytes());
    out.extend_from_slice(body);
    out
}

// ---------------------------------------------------------------------------------------------
// Reading the file.

struct Block<'a> {
    cols: Vec<String>,
    sum: Option<u64>,
    /// The rows, deflated: each its length, then its values.
    data: &'a [u8],
}

fn head(inp: &mut In, tag: &str) -> Result<Info, String> {
    if inp.take(MAGIC.len()).ok() != Some(MAGIC.as_slice()) {
        return Err("the snapshot file isn't one this forge wrote".into());
    }
    let of = inp.text()?;
    if of != tag {
        return Err(format!("the snapshot file is of another database ({of})"));
    }
    Ok(Info { taken: inp.u64()?, rows: inp.u64()?, tables: inp.u32()? })
}

fn parse<'a>(file: &'a [u8], tag: &str) -> Result<(Info, HashMap<String, Block<'a>>), String> {
    let mut inp = In(file);
    let info = head(&mut inp, tag)?;
    let mut blocks = HashMap::new();
    while !inp.0.is_empty() {
        let name = inp.text()?;
        let n = inp.u32()? as usize;
        let cols = (0..n).map(|_| inp.text()).collect::<Result<Vec<_>, _>>()?;
        let has = inp.u8()? != 0;
        let sum = inp.u64()?;
        let _rows = inp.u64()?;
        let len = inp.u64()? as usize;
        blocks.insert(name, Block { cols, sum: has.then_some(sum), data: inp.take(len)? });
    }
    Ok((info, blocks))
}

/// What the snapshot file at `path` holds (`None`: there is none yet).
pub fn info(path: &Path, tag: &str) -> Result<Option<Info>, String> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mut start = Vec::new();
    file.take(4096).read_to_end(&mut start).map_err(|e| format!("{}: {e}", path.display()))?;
    head(&mut In(&start), tag).map(Some)
}

// ---------------------------------------------------------------------------------------------
// Comparing a table.

struct Comparer<'a> {
    t: &'a Table,
    /// The snapshot's rows, inflated.
    raw: Vec<u8>,
    /// Key bytes → where the row is in `raw`, its length, and how many of it there are (a
    /// table without a key may hold the same row twice).
    snap: HashMap<Vec<u8>, (usize, usize, u32)>,
    /// The rows forge tracks, by key bytes.
    mine: HashMap<Vec<u8>, &'a Change>,
    row: Vec<u8>,
    starts: Vec<usize>,
    key: Vec<u8>,
}

impl<'a> Comparer<'a> {
    fn new(t: &'a Table, block: &Block, tracked: &[&'a Tracked]) -> Result<Self, String> {
        let mut raw = Vec::new();
        DeflateDecoder::new(block.data).read_to_end(&mut raw).map_err(|_| CUT.to_string())?;
        let mut snap: HashMap<Vec<u8>, (usize, usize, u32)> = HashMap::new();
        let (mut starts, mut key) = (Vec::new(), Vec::new());
        let mut at = 0;
        while at < raw.len() {
            let len = In(&raw[at..]).u32()? as usize;
            let row = raw.get(at + 4..at + 4 + len).ok_or(CUT)?;
            spans(row, &mut starts)?;
            if starts.len() != t.cols.len() + 1 {
                return Err(CUT.into());
            }
            t.key_bytes(row, &starts, &mut key);
            snap.entry(key.clone()).or_insert((at + 4, len, 0)).2 += 1;
            at += 4 + len;
        }
        let mine = tracked.iter().map(|r| (t.tracked_key(&r.key), &r.change)).collect();
        Ok(Self { t, raw, snap, mine, row: Vec::new(), starts, key })
    }

    fn stored(&self, at: usize, len: usize) -> Result<Row, String> {
        Ok(self.t.named(values(&self.raw[at..at + len])?))
    }

    /// One row of the database, as it is now.
    fn row(&mut self, mut values: Vec<Value>, out: &mut Checked) -> Result<(), String> {
        encode(&values, &mut self.row, &mut self.starts);
        self.t.key_bytes(&self.row, &self.starts, &mut self.key);
        let mut mine = false;
        if let Some(&change) = self.mine.get(&self.key) {
            // A row forge added or removed is the clash check's alone; one it changed is
            // compared as it would be without forge's change.
            let Change::Changed(_) = change else { return Ok(()) };
            let actual = self.t.named(values);
            let Ok(Some(was)) = content::forced(None, Some(change), Some(&actual)) else { return Ok(()) };
            values = self.t.ordered(&was);
            encode(&values, &mut self.row, &mut self.starts);
            mine = true;
        }
        let Some(&(at, len, count)) = self.snap.get(&self.key) else {
            if mine {
                return Ok(());
            }
            let now = self.t.named(values);
            out.push(Outside { table: self.t.name.clone(), key: self.t.key_row(&now), was: None, now: Some(now), mine });
            return Ok(());
        };
        if count > 1 {
            self.snap.get_mut(&self.key).expect("just found").2 -= 1;
        } else {
            self.snap.remove(&self.key);
        }
        if self.raw[at..at + len] == self.row[..] {
            return Ok(());
        }
        let was = self.stored(at, len)?;
        let now = self.t.named(values);
        if !same_row(&was, &now) {
            out.push(Outside { table: self.t.name.clone(), key: self.t.key_row(&now), was: Some(was), now: Some(now), mine });
        }
        Ok(())
    }

    /// What the snapshot has and the database no longer does.
    fn finish(mut self, out: &mut Checked) -> Result<(), String> {
        for key in self.mine.keys() {
            self.snap.remove(key);
        }
        let mut left: Vec<(usize, usize, u32)> = self.snap.values().copied().collect();
        left.sort_unstable();
        for (at, len, count) in left {
            let was = self.stored(at, len)?;
            for _ in 0..count {
                out.push(Outside { table: self.t.name.clone(), key: self.t.key_row(&was), was: Some(was.clone()), now: None, mine: false });
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// The database.

fn err(e: mysql::Error) -> String {
    e.to_string()
}

/// The world database's own tables, in name order.
fn tables(conn: &mut Conn, world: &str, shape: &Tables) -> Result<Vec<Table>, String> {
    let names: Vec<String> = conn
        .exec(
            "SELECT `TABLE_NAME` FROM information_schema.`TABLES` \
             WHERE `TABLE_SCHEMA` = ? AND `TABLE_TYPE` = 'BASE TABLE' ORDER BY `TABLE_NAME`",
            (world,),
        )
        .map_err(err)?;
    Ok(names
        .iter()
        .filter(|n| !SERVER_OWN.contains(&n.as_str()))
        .map(|n| Table::new(n, shape.kinds(n), &shape.key(n)))
        .filter(|t| !t.cols.is_empty())
        .collect())
}

/// The server's own checksum of a table's rows (`None`: it gave none).
fn checksum(conn: &mut Conn, world: &str, table: &str) -> Option<u64> {
    let row: Option<(String, Option<u64>)> = conn.query_first(format!("CHECKSUM TABLE {}.{}", q(world), q(table))).ok()?;
    row?.1
}

/// Every row of a table, one at a time (never the whole table in memory).
fn each_row(conn: &mut Conn, world: &str, t: &Table, mut f: impl FnMut(Vec<Value>) -> Result<(), String>) -> Result<(), String> {
    let cols = t.cols.iter().map(|(c, _)| q(c)).collect::<Vec<_>>().join(", ");
    let sql = format!("SELECT {cols} FROM {}.{}", q(world), q(&t.name));
    let result = conn.exec_iter(sql.as_str(), ()).map_err(err)?;
    for row in result {
        f(row.map_err(err)?.unwrap())?;
    }
    Ok(())
}

fn by_table(tracked: &[Tracked]) -> HashMap<&str, Vec<&Tracked>> {
    let mut by: HashMap<&str, Vec<&Tracked>> = HashMap::new();
    for r in tracked {
        by.entry(r.table.as_str()).or_default().push(r);
    }
    by
}

/// Read the world database and make a snapshot file's bytes: every row as it is, with the
/// rows forge tracks (`tracked`) as they were before forge.
pub fn take(conn: &mut Conn, world: &str, tag: &str, shape: &Tables, tracked: &[Tracked]) -> Result<(Vec<u8>, Info), String> {
    let by = by_table(tracked);
    let list = tables(conn, world, shape)?;
    let mut body = Vec::new();
    let mut rows = 0;
    for t in &list {
        // Before its rows: a write in between then only costs the next check a second look.
        let sum = checksum(conn, world, &t.name);
        let mut w = Writer::new(t, by.get(t.name.as_str()).map_or(&[][..], |v| v.as_slice()));
        each_row(conn, world, t, |values| w.row(values))?;
        rows += w.finish(sum, &mut body)?;
    }
    let taken = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let info = Info { taken, rows, tables: list.len() as u32 };
    Ok((file_bytes(tag, info, &body), info))
}

/// Compare the world database with a snapshot file's bytes: the rows that are no longer what
/// the snapshot has (a row forge changed, as it would be without forge's change; rows forge
/// added or removed are skipped). `always`: changes-folder files whose rows are all kept.
pub fn check(
    conn: &mut Conn,
    world: &str,
    tag: &str,
    file: &[u8],
    shape: &Tables,
    tracked: &[Tracked],
    always: HashSet<String>,
) -> Result<Checked, String> {
    let (info, mut blocks) = parse(file, tag)?;
    let by = by_table(tracked);
    let mut out = Checked { info, always, ..Default::default() };
    for t in &tables(conn, world, shape)? {
        let Some(block) = blocks.remove(&t.name) else {
            out.notes.push(format!("{} is a new table", t.name));
            continue;
        };
        // A table nobody wrote to since isn't read.
        let sum = checksum(conn, world, &t.name);
        if sum.is_some() && sum == block.sum {
            continue;
        }
        if !block.cols.iter().eq(t.cols.iter().map(|(c, _)| c)) {
            out.notes.push(format!("{}'s columns changed", t.name));
            continue;
        }
        let mut c = Comparer::new(t, &block, by.get(t.name.as_str()).map_or(&[][..], |v| v.as_slice()))?;
        each_row(conn, world, t, |values| c.row(values, &mut out))?;
        c.finish(&mut out)?;
    }
    let mut gone: Vec<&String> = blocks.keys().filter(|n| !SERVER_OWN.contains(&n.as_str())).collect();
    gone.sort();
    for name in gone {
        out.notes.push(format!("{name} is gone"));
    }
    Ok(out)
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
