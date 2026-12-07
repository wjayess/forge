//! Changes: every edit forge makes goes through here, to the folder's files and to the game.
//!
//! The changes folder ([`crate::changes::content`]) is the truth: small text files saying what each
//! changed row was and what it is now. forge edits the world database directly, and the
//! client tables through its patch ([`crate::client::tables::Client`]); both are only ever made
//! to match the files. A change ([`History::record`]) is written to the files first, then to
//! the game, so one a crash cut short is finished by the next [`History::sync`].
//!
//! - **Undo and redo** are this session's: the changes made since forge connected, in memory.
//!   One is only taken back when its rows are still as it left them; when a later change
//!   touched them, nothing is written and [`HistoryError::Conflict`] names the changes in the
//!   way. Lasting history is whatever keeps the changes folder (git, run by hand).
//! - **[`History::sync`]** reads the folder again and makes the game match it, row by row,
//!   with [`crate::changes::content::step`]'s three-way check: a row is written only from a state forge
//!   knows. One that is something else was changed outside forge: it is left alone and listed
//!   ([`Clash`]) until the user says which side wins ([`History::settle`]).
//! - **What was applied here** is kept in a file beside forge.toml ([`crate::changes::applied`]), per
//!   world database: it is how a record that left the folder (an older commit checked out, a
//!   pull) is found and put back as it was.
//!
//! Values keep their MySQL types in memory (a FLOAT's exact bits), so what is put back is
//! exactly what was there. forge writes the world database it was connected to and nothing
//! else: it has no tables or database of its own.

mod outside;
mod read;
mod restore;
mod rows;
mod sync;
mod tables;
mod undo;
mod write;

#[cfg(test)]
mod db_tests;

pub use rows::*;
pub use tables::Tables;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use mysql::prelude::Queryable;
use mysql::{Conn, Params, Value};
use serde_json::{json, Value as J};

use crate::changes::applied::{Applied, Line};
use crate::changes::content::{self, Change, Col, Content, Goal, Id, Kind, LogOp, Logged, Shape, Step};
use crate::client::schemas;
use crate::client::tables::Client;
use crate::changes::snapshot::Outside;

/// A row as read: every column's name and value, in table order.
pub type Row = Vec<(String, Value)>;
/// What names one row: its key columns and their values.
pub type Key = Vec<(String, Value)>;
/// One row an item moves, at one key: (table, key, the row before, the row after).
type Move = (String, Key, Option<Row>, Option<Row>);
/// A row of the changes folder set outright: its id, its key, and (its file's change, forge's
/// applied note), each `None` when there is none.
type FolderSet = (Id, Key, (Option<Change>, Option<Change>));

/// One row a change writes: the whole row before and after (none before = an insert, none
/// after = a delete). `table` is a world database table, or `dbc:<Name>` for a client table.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub table: String,
    pub before: Option<Row>,
    pub after: Option<Row>,
}

/// A change made this session.
#[derive(Clone, Debug)]
pub struct EntrySummary {
    pub id: u64,
    pub label: String,
    /// Made (and not undone since).
    pub applied: bool,
}

#[derive(Debug)]
pub enum HistoryError {
    /// Later changes touched the same rows: the changes in the way, newest first, and how many
    /// rows were affected.
    Conflict {
        blockers: Vec<(u64, String)>,
        items: usize,
    },
    Other(String),
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HistoryError::Conflict { blockers, items } if blockers.is_empty() => {
                write!(f, "{items} row(s) changed outside forge since; nothing was written")
            }
            HistoryError::Conflict { blockers, items } => write!(
                f,
                "{items} row(s) were changed again by {} later change(s); nothing was written",
                blockers.len()
            ),
            HistoryError::Other(e) => f.write_str(e),
        }
    }
}

impl From<mysql::Error> for HistoryError {
    fn from(e: mysql::Error) -> Self {
        HistoryError::Other(e.to_string())
    }
}

impl From<std::io::Error> for HistoryError {
    fn from(e: std::io::Error) -> Self {
        HistoryError::Other(e.to_string())
    }
}

type HResult<T> = Result<T, HistoryError>;

fn other(e: impl std::fmt::Display) -> HistoryError {
    HistoryError::Other(format!("{e:#}"))
}

/// A database name that needs no quoting tricks.
fn plain(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A table or column name, quoted. Names come from the schema itself, never from typed input.
pub fn q(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// Which way a change is being written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dir {
    /// before → after: making it, or making it again.
    Forward,
    /// after → before: taking it back.
    Back,
}

/// Where a row stands now, relative to the write in hand.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stand {
    AtOrigin,
    AtTarget,
    Neither,
}

/// A change made this session.
struct Done {
    id: u64,
    label: String,
    items: Vec<Item>,
    undone: bool,
    /// Counts up each time it is made or made again: the highest applied one is what Undo takes.
    turn: u64,
    /// Whether its files take its label (not when it undoes something done outside forge).
    names_files: bool,
    /// Rows of the changes folder (and the applied note) it sets outright: a Keep or Discard,
    /// whose effect on the folder isn't a write's.
    folder: Vec<FolderRow>,
    /// The rows changed outside forge it answered (`true`: a VMaNGOS update's): listed again
    /// when it is undone.
    answered: Vec<(Outside, bool)>,
    /// What it did to the changes folder's list of changes: done again on Redo, taken back
    /// on Undo.
    log: Vec<LogOp>,
}

/// What a write does to the changes folder's list of changes.
enum Log<'a> {
    /// Nothing (a Discard: the folder ends as it was).
    Quiet,
    /// It is a change of its own, with this label.
    New(&'a str),
    /// It takes back changes: these steps out or trimmed ([`content::RestorePlan`]).
    Restore(&'a [LogOp]),
    /// Exactly these, as before (Undo, Redo).
    Again(&'a [LogOp]),
}

/// One row of the changes folder as a Keep or Discard found it and left it: (the file's
/// change, the applied note's) each time.
#[derive(Clone)]
struct FolderRow {
    id: Id,
    key: Vec<(String, Value)>,
    before: (Option<Change>, Option<Change>),
    after: (Option<Change>, Option<Change>),
}

/// A row that is neither what the changes folder says nor anything forge made it: changed outside
/// forge, and left alone until the user says which side wins.
#[derive(Clone, Debug)]
pub struct Clash {
    /// Names it for [`History::settle`].
    pub token: String,
    /// "creature_template 448 / 0".
    pub what: String,
    pub why: String,
    id: Id,
    key: Vec<(String, Value)>,
}

/// What a [`History::sync`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Synced {
    /// Rows written to match the changes folder.
    pub written: usize,
    /// Rows left alone ([`Clash`]).
    pub clashes: usize,
    /// The tables written to.
    pub tables: BTreeSet<String>,
}

/// How many session changes are kept for Undo.
pub const KEEP: usize = 100;

/// Keys per chunked statement.
const CHUNK: usize = 400;

/// A tracked row as the applied file and the sync see it.
pub type Tracked = (Id, Key, Option<Change>);

/// The changes, as the database thread holds them.
pub struct History {
    world: String,
    /// What forge last made of each row here.
    applied: Applied,
    /// The changes folder.
    root: PathBuf,
    /// The client's files, for the client tables (`dbc:…`).
    client: Option<Client>,
    tables: Option<Tables>,
    content: Option<Content>,
    done: Vec<Done>,
    next_id: u64,
    turns: u64,
    /// The changes undone since the last new one, in order: what Redo takes.
    redo: Vec<u64>,
    clashes: Vec<Clash>,
    /// Counts the times the game was written to ([`Self::stamp`]).
    writes: u64,
    /// Rows changed outside forge an undo or redo put back on the list or took off it
    /// ([`Self::take_answered`]).
    relisted: Vec<(Outside, bool)>,
    unlisted: Vec<Outside>,
}

/// One move per row: several moves of the same row in one change (a row without a key whose
/// copies were deleted and put back, see [`crate::records::record::diff_keyless`]) become one,
/// from where the first started to where the last ended. A row that ends as it started is
/// dropped, so the changes folder lists nothing for it.
fn fold(moves: Vec<Move>) -> Vec<Move> {
    let mut out: Vec<Move> = Vec::new();
    for (table, key, from, to) in moves {
        match out.iter_mut().find(|m| m.0 == table && m.1 == key) {
            Some(m) => m.3 = to,
            None => out.push((table, key, from, to)),
        }
    }
    out.retain(|(_, _, from, to)| match (from, to) {
        (None, None) => false,
        (Some(f), Some(t)) => !same_row(f, t),
        _ => true,
    });
    out
}

/// A new change's id (unique: the time to the nanosecond) and its time in seconds.
fn new_step_id() -> (String, u64) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (format!("{}", now.as_nanos()), now.as_secs())
}

pub(crate) fn key_text(table: &str, key: &[(String, Value)]) -> String {
    let parts: Vec<String> = key
        .iter()
        .take(4)
        .map(|(_, v)| match v {
            Value::Int(i) => i.to_string(),
            Value::UInt(u) => u.to_string(),
            Value::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
            Value::Float(f) => f.to_string(),
            Value::Double(d) => d.to_string(),
            _ => "…".into(),
        })
        .collect();
    format!("{} {}", table.strip_prefix("dbc:").unwrap_or(table), parts.join(" / "))
}

fn rows_json(row: &Row) -> J {
    J::Array(row.iter().map(|(c, v)| json!([c, cell_to_json(v)])).collect())
}

fn row_of(j: &J) -> HResult<Row> {
    row_from_json(&j.to_string())
}

fn change_json(c: &Change) -> String {
    match c {
        Change::New(r) => json!({ "new": rows_json(r) }),
        Change::Deleted(r) => json!({ "deleted": rows_json(r) }),
        Change::Changed(cols) => json!({
            "changed": cols.iter().map(|c| json!([c.name, cell_to_json(&c.was), cell_to_json(&c.set)])).collect::<Vec<_>>()
        }),
    }
    .to_string()
}

fn change_from_json(text: &str) -> HResult<Change> {
    let j: J = serde_json::from_str(text).map_err(other)?;
    if let Some(r) = j.get("new") {
        return Ok(Change::New(row_of(r)?));
    }
    if let Some(r) = j.get("deleted") {
        return Ok(Change::Deleted(row_of(r)?));
    }
    let bad = || HistoryError::Other("an applied change can't be read".into());
    let cols = j.get("changed").and_then(J::as_array).ok_or_else(bad)?;
    cols.iter()
        .map(|c| {
            Ok(Col {
                name: c.get(0).and_then(J::as_str).ok_or_else(bad)?.to_string(),
                was: json_to_cell(c.get(1).unwrap_or(&J::Null))?,
                set: json_to_cell(c.get(2).unwrap_or(&J::Null))?,
            })
        })
        .collect::<HResult<Vec<Col>>>()
        .map(Change::Changed)
}

impl History {
    /// `world` is the world database forge edits, `root` the changes folder, `applied` the
    /// note of what forge last wrote there.
    pub fn new(world: &str, root: &Path, applied: Applied) -> HResult<Self> {
        if !plain(world) {
            return Err(HistoryError::Other(format!("`{world}` isn't a world database forge can edit")));
        }
        Ok(Self {
            world: world.to_string(),
            applied,
            root: root.to_path_buf(),
            client: None,
            tables: None,
            content: None,
            done: Vec::new(),
            next_id: 1,
            turns: 0,
            redo: Vec::new(),
            clashes: Vec::new(),
            writes: 0,
            relisted: Vec::new(),
            unlisted: Vec::new(),
        })
    }

    /// The client's files, so client tables can be changed too.
    pub fn with_client(mut self, client: Client) -> Self {
        self.client = Some(client);
        self
    }

    pub fn world(&self) -> &str {
        &self.world
    }

    fn tables(&mut self, conn: &mut Conn) -> HResult<&Tables> {
        if self.tables.is_none() {
            self.tables = Some(Tables::read(conn, &self.world)?);
        }
        Ok(self.tables.as_ref().expect("just read"))
    }

    /// The folder as it is on disk. A file that can't be read stops everything: its rows are
    /// unknown, and applying without them would put them back.
    fn read_folder(&mut self, conn: &mut Conn) -> HResult<Content> {
        let root = self.root.clone();
        let (content, bad) = Content::open(&root, self.tables(conn)?)?;
        if bad.is_empty() {
            return Ok(content);
        }
        let more = if bad.len() > 3 { format!(" …and {} more", bad.len() - 3) } else { String::new() };
        Err(HistoryError::Other(format!(
            "The changes folder has {} file(s) forge can't read, so nothing was changed. Mend or remove: {}{more}",
            bad.len(),
            bad.iter().take(3).cloned().collect::<Vec<_>>().join("; ")
        )))
    }

    fn open(&mut self, conn: &mut Conn) -> HResult<()> {
        if self.content.is_none() {
            self.content = Some(self.read_folder(conn)?);
        }
        Ok(())
    }

    /// A table's key columns (empty: every column is the key).
    pub(crate) fn key_columns(&mut self, conn: &mut Conn, table: &str) -> HResult<Vec<String>> {
        Ok(self.tables(conn)?.key(table))
    }

    /// A row's key: its key columns' values, or every value when the table has no key.
    pub(crate) fn key_of(pk: &[String], row: &Row) -> Vec<(String, Value)> {
        if pk.is_empty() {
            return row.clone();
        }
        pk.iter()
            .map(|c| {
                let v = row.iter().find(|(n, _)| n == c).map(|(_, v)| v.clone()).unwrap_or(Value::NULL);
                (c.clone(), v)
            })
            .collect()
    }

    /// A key as text, to look rows up by. A number reads the same whether it came signed or
    /// unsigned (a row read from the database and one an editor made may differ in that).
    pub(crate) fn key_json(key: &[(String, Value)]) -> String {
        let cell = |v: &Value| match v {
            Value::UInt(u) if i64::try_from(*u).is_ok() => json!({ "i": u }),
            v => cell_to_json(v),
        };
        J::Array(key.iter().map(|(_, v)| cell(v)).collect()).to_string()
    }

    fn client(&self) -> HResult<&Client> {
        self.client
            .as_ref()
            .ok_or_else(|| HistoryError::Other("the client folder isn't known, so its tables can't be changed".into()))
    }

    // -- what was applied here ----------------------------------------------------------------

    pub(crate) fn key_hash(id: &Id, key: &[(String, Value)]) -> String {
        crate::changes::store::hash_bytes(format!("{}\u{0}{}", id.table, Self::key_json(key)).as_bytes())
    }

    /// Note what forge made of these rows (`None`: it no longer changes them).
    fn applied_put(&mut self, rows: &[Tracked]) -> HResult<()> {
        // The last word on a row wins.
        let mut last: BTreeMap<String, &Tracked> = BTreeMap::new();
        for r in rows {
            last.insert(Self::key_hash(&r.0, &r.1), r);
        }
        let mut keep = Vec::new();
        let mut gone = Vec::new();
        for (hash, (id, key, change)) in last {
            match change {
                Some(c) => keep.push((hash, Line { table: id.table.clone(), key: rows_json(key).to_string(), state: change_json(c) })),
                None => gone.push(hash),
            }
        }
        self.applied.put(keep, &gone).map_err(HistoryError::Other)
    }

    fn applied_all(&mut self) -> HResult<BTreeMap<Id, (Key, Change)>> {
        let mut out = BTreeMap::new();
        for line in self.applied.rows().map_err(HistoryError::Other)?.values() {
            let key = row_from_json(&line.key)?;
            out.insert(Id::of(&line.table, &key), (key, change_from_json(&line.state)?));
        }
        Ok(out)
    }

    // -- making changes -----------------------------------------------------------------------

    /// Each row an item moves, at one key: (table, key, from, to). A row whose key changes
    /// leaves one key and arrives at another.
    fn moves(&mut self, conn: &mut Conn, items: &[Item], dir: Dir) -> HResult<Vec<Move>> {
        let mut out = Vec::new();
        for item in items {
            let pk = self.key_columns(conn, &item.table)?;
            let (from, to) = match dir {
                Dir::Forward => (&item.before, &item.after),
                Dir::Back => (&item.after, &item.before),
            };
            match (from, to) {
                (Some(f), Some(t)) if Self::key_of(&pk, f) != Self::key_of(&pk, t) => {
                    out.push((item.table.clone(), Self::key_of(&pk, f), Some(f.clone()), None));
                    out.push((item.table.clone(), Self::key_of(&pk, t), None, Some(t.clone())));
                }
                (None, None) => {}
                _ => {
                    let key = Self::key_of(&pk, from.as_ref().or(to.as_ref()).expect("one side is there"));
                    out.push((item.table.clone(), key, from.clone(), to.clone()));
                }
            }
        }
        Ok(fold(out))
    }

    /// Write items already checked to be at their origin: the folder's files first (so a
    /// write cut short is finished by the next [`Self::sync`]), then the game, then the note
    /// of what was applied.
    /// Returns what it did to the list of changes.
    fn make(&mut self, conn: &mut Conn, label: Option<&str>, items: &[Item], dir: Dir, log: Log) -> HResult<Vec<LogOp>> {
        self.open(conn)?;
        let moves = self.moves(conn, items, dir)?;
        let content = self.content.as_mut().expect("opened");
        let mut files = BTreeSet::new();
        let mut touched: Vec<Tracked> = Vec::new();
        let mut ops: Vec<LogOp> = Vec::new();
        let (step_id, time) = new_step_id();
        if let Log::Restore(plan) = log {
            ops = plan.to_vec();
        }
        for (table, key, from, to) in moves {
            let id = Id::of(&table, &key);
            let old = content.get(&id).map(|e| e.change.clone());
            let new = content::merge(old.as_ref(), from.as_ref(), to.as_ref());
            if let Log::New(label) = log {
                let change = match (&from, &to) {
                    (None, Some(t)) => Some(Change::New(t.clone())),
                    (Some(f), None) => Some(Change::Deleted(f.clone())),
                    (Some(f), Some(t)) => {
                        // A value set back to what it was before an earlier change cancels
                        // out with it: neither is listed for it any more.
                        let (undone, left) = content::cancel_back(&id, content.log(&id), content::diff_cols(f, t));
                        ops.extend(undone);
                        content::changed(left)
                    }
                    (None, None) => None,
                };
                if let Some(change) = change {
                    ops.push(LogOp::Add(id.clone(), key.clone(), Logged { id: step_id.clone(), time, label: label.to_string(), change }));
                }
            }
            files.insert(content.put(id.clone(), key.clone(), new.clone()));
            touched.push((id, key, new));
        }
        match log {
            Log::Again(again) => {
                if dir == Dir::Forward {
                    for op in again {
                        files.insert(content.apply(op, true));
                    }
                } else {
                    for op in again.iter().rev() {
                        files.insert(content.apply(op, false));
                    }
                }
                ops = again.to_vec();
            }
            _ => {
                for op in &ops {
                    files.insert(content.apply(op, true));
                }
                // A row back as it was has no file, and none of its changes stay listed.
                for (id, _, new) in &touched {
                    if new.is_none() {
                        for (at, step) in content.log(id).to_vec().into_iter().enumerate().rev() {
                            let op = LogOp::Remove(id.clone(), at, step);
                            content.apply(&op, true);
                            ops.push(op);
                        }
                    }
                }
            }
        }
        content.save(&files, label)?;
        let refs: Vec<&Item> = items.iter().collect();
        self.write(conn, &refs, dir)?;
        self.applied_put(&touched)?;
        Ok(ops)
    }

    /// Make a new change. Every item must be at its "before" side (the edit just read it).
    pub fn record(&mut self, conn: &mut Conn, label: &str, items: &[Item]) -> HResult<u64> {
        self.record_as(conn, label, true, Log::New(label), items)
    }

    /// [`Self::record`]; `names_files`: whether the files it touches take its label; `log`:
    /// what it is in the list of changes.
    fn record_as(&mut self, conn: &mut Conn, label: &str, names_files: bool, log: Log, items: &[Item]) -> HResult<u64> {
        if items.is_empty() {
            return Err(HistoryError::Other("nothing to change".into()));
        }
        let stands = self.stands(conn, items, Dir::Forward)?;
        let off = stands.iter().filter(|s| **s != Stand::AtOrigin).count();
        if off > 0 {
            return Err(HistoryError::Other(format!(
                "{off} row(s) changed while the edit was being prepared; nothing was written"
            )));
        }
        let ops = self.make(conn, names_files.then_some(label), items, Dir::Forward, log)?;
        let id = self.push_done(label, items, names_files);
        if let Some(d) = self.done.last_mut() {
            d.log = ops;
        }
        Ok(id)
    }

    /// Put a change just made on the Undo list.
    fn push_done(&mut self, label: &str, items: &[Item], names_files: bool) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.turns += 1;
        self.done.push(Done {
            id,
            label: label.to_string(),
            items: items.to_vec(),
            undone: false,
            turn: self.turns,
            names_files,
            folder: Vec::new(),
            answered: Vec::new(),
            log: Vec::new(),
        });
        // A new change ends the redo run, as in any editor.
        self.redo.clear();
        if self.done.len() > KEEP {
            let extra = self.done.len() - KEEP;
            self.done.drain(..extra);
        }
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip_exactly() {
        let values = vec![
            Value::NULL,
            Value::Int(-42),
            Value::UInt(u64::MAX),
            Value::Float(0.1f32),
            Value::Float(-8949.95f32),
            Value::Double(std::f64::consts::PI),
            Value::Bytes(b"Hogger".to_vec()),
            Value::Bytes(vec![0xff, 0x00, 0x80]),
            Value::Date(2026, 12, 2, 13, 45, 7, 123_456),
            Value::Time(true, 1, 2, 3, 4, 5),
        ];
        for v in values {
            let back = json_to_cell(&cell_to_json(&v)).unwrap();
            assert_eq!(back, v, "{v:?}");
        }
    }

    #[test]
    fn moves_of_one_row_fold_into_one() {
        let row = |x: i64| -> Row { vec![("id".into(), Value::Int(1)), ("x".into(), Value::Int(x))] };
        let key = |r: &Row| History::key_of(&[], r);
        let t = String::from("t");
        // A row deleted twice and put back once: nothing for the folder.
        let a = row(5);
        let gone = (t.clone(), key(&a), Some(a.clone()), None);
        let back = (t.clone(), key(&a), None, Some(a.clone()));
        assert!(fold(vec![gone.clone(), gone.clone(), back]).is_empty());
        // Other rows are kept, in order.
        let b = row(6);
        let added = (t.clone(), key(&b), None, Some(b.clone()));
        assert_eq!(fold(vec![added.clone(), gone.clone()]), vec![added, gone]);
    }

    #[test]
    fn rows_round_trip() {
        let row: Row = vec![
            ("guid".into(), Value::UInt(79_001)),
            ("position_x".into(), Value::Float(-8913.23)),
            ("name".into(), Value::Bytes("Ma'ruk Wyrmscale".as_bytes().to_vec())),
        ];
        assert_eq!(row_from_json(&row_to_json(&row)).unwrap(), row);
    }

    #[test]
    fn a_world_database_has_a_plain_name() {
        let root = std::env::temp_dir().join("forge-test-plain-name");
        assert!(History::new("mangos", &root, Applied::beside(&root)).is_ok());
        assert!(History::new("man`gos", &root, Applied::beside(&root)).is_err());
        assert!(History::new("", &root, Applied::beside(&root)).is_err());
    }

    #[test]
    fn a_number_is_the_same_however_it_was_read() {
        assert!(same_cell(&Value::Int(7), &Value::UInt(7)));
        assert!(!same_cell(&Value::Int(-1), &Value::UInt(u64::MAX)));
        assert!(same_cell(&Value::Float(0.1), &Value::Double(f64::from(0.1f32))));
        assert!(!same_cell(&Value::Float(0.1), &Value::Float(0.2)));
        assert!(!same_cell(&Value::Int(1), &Value::Bytes(b"1".to_vec())));
    }

    #[test]
    fn an_applied_change_reads_back() {
        let row: Row = vec![("id".into(), Value::Int(1)), ("x".into(), Value::Float(0.1))];
        for c in [
            Change::New(row.clone()),
            Change::Deleted(row),
            Change::Changed(vec![Col { name: "x".into(), was: Value::NULL, set: Value::Float(-0.5) }]),
        ] {
            assert_eq!(change_from_json(&change_json(&c)).unwrap(), c);
        }
    }
}
