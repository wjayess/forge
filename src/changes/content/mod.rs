//! The folder's content: every change forge has made to the game, as small text files. They
//! are the only truth: the world database, forge's client patch and the server's copies of the
//! client tables are made to match them ([`crate::changes::history`]), and can be made again from them.
//!
//! One file per record, `<table>/<id>.toml` (a client table: `client/<Table>/<id>.toml`),
//! holding that id's rows. A row is one of three things ([`Change`]):
//!
//! ```toml
//! # Edit creature Hogger (448)
//!
//! [[row]]
//! table = "creature_template"
//! change = "changed"
//! key = { entry = 448, patch = 0 }
//! [row.columns]
//! faction = { was = 20, set = 85 }
//! ```
//!
//! - `changed`: per changed column, what it was before forge touched it and what it is now;
//! - `new`: a row forge added, every column (`[row.set]`);
//! - `deleted`: a row forge removed, as it was (`[row.was]`).
//!
//! `was` is what makes a change safe to apply and to take back: [`step`] writes a row only when
//! what is there now is something forge knows (what it was, or what forge last made it), and
//! says so when it is neither. A NULL has no spelling in TOML: a `changed` column leaves the
//! side out, a whole row lists its NULL columns in `null`.

mod check;
mod summary;
mod text;

pub use check::*;
pub use summary::*;
pub use text::*;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mysql::Value;

use crate::changes::history::{same_cell, same_row, History, Row};

/// One column forge changed in a row it didn't make.
#[derive(Clone, Debug, PartialEq)]
pub struct Col {
    pub name: String,
    pub was: Value,
    pub set: Value,
}

/// What forge did to one row.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// A row forge added: every column.
    New(Row),
    /// A row forge changed: only the columns that differ.
    Changed(Vec<Col>),
    /// A row forge removed: the whole row as it was.
    Deleted(Row),
}

/// One part of a row's key, ordered as a person would (numbers by size).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Atom {
    Num(i128),
    Text(String),
}

impl Atom {
    fn of(v: &Value) -> Self {
        match v {
            Value::Int(i) => Atom::Num(i128::from(*i)),
            Value::UInt(u) => Atom::Num(i128::from(*u)),
            Value::Bytes(b) => match std::str::from_utf8(b) {
                Ok(s) => Atom::Text(s.to_string()),
                Err(_) => Atom::Text(hex(b)),
            },
            Value::Float(f) => Atom::Text(format!("{f:?}")),
            Value::Double(d) => Atom::Text(format!("{d:?}")),
            Value::NULL => Atom::Text("\u{0}null".into()),
            other => Atom::Text(format!("{other:?}")),
        }
    }
}

/// Which row: its table (`dbc:<Name>` for a client table) and key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id {
    pub table: String,
    pub key: Vec<Atom>,
}

impl Id {
    pub fn of(table: &str, key: &[(String, Value)]) -> Self {
        Self { table: table.to_string(), key: key.iter().map(|(_, v)| Atom::of(v)).collect() }
    }

    /// The file this row is kept in, relative to the changes folder, `/`-separated.
    pub fn file(&self) -> String {
        let dir = match self.table.strip_prefix("dbc:") {
            Some(t) => format!("client/{t}"),
            None => self.table.clone(),
        };
        let name = match self.key.first() {
            Some(Atom::Num(n)) => n.to_string(),
            Some(Atom::Text(s)) => safe_name(s),
            None => "_".into(),
        };
        format!("{dir}/{name}.toml")
    }
}

/// A file name for any text: what is plain stays, the rest gets a short hash so two different
/// texts never share a file.
fn safe_name(s: &str) -> String {
    let plain: String =
        s.chars().take(48).map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if plain == s && !plain.is_empty() {
        plain
    } else {
        format!("{plain}-{}", &crate::changes::store::hash_bytes(s.as_bytes())[..8])
    }
}

/// One change as it was made to one row: a line of the Changes window (with its other rows,
/// by `id`). A row keeps its steps in the order they were made.
#[derive(Clone, Debug, PartialEq)]
pub struct Logged {
    /// Names the change: every row it wrote has a step with this id.
    pub id: String,
    /// When it was made (seconds since 1970).
    pub time: u64,
    /// "Edit creature Hogger (448)".
    pub label: String,
    /// What it did to this row: the columns it changed, or the row it added or removed.
    pub change: Change,
}

/// What a write did to the changes folder's list of changes, so Undo and Redo can do it again
/// or take it back exactly.
#[derive(Clone, Debug, PartialEq)]
pub enum LogOp {
    /// A step added at the end of a row's list.
    Add(Id, Vec<(String, Value)>, Logged),
    /// A step taken out of a row's list, from this place.
    Remove(Id, usize, Logged),
    /// A step changed in place (a later change losing columns an older one's Restore takes
    /// back): as it was, as it is now.
    Put(Id, Logged, Logged),
}

/// What restoring some changes makes of one row ([`Content::restore_plan`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Goal {
    /// It goes (the change added it).
    Gone,
    /// It is back, as this (the change removed it).
    Back(Row),
    /// These columns go back to these values; `base`: the row as it was before a later change
    /// removed it (that removal is taken back too), for when it isn't there now.
    Cols { cols: Vec<(String, Value)>, base: Option<Row> },
}

/// One row a restore writes.
#[derive(Clone, Debug)]
pub struct RowPlan {
    pub id: Id,
    pub key: Vec<(String, Value)>,
    pub goal: Goal,
    /// What the folder says of the row now (for the "changed outside forge since" check).
    pub expect: Change,
}

/// A later change a restore takes something from: all of it (`whole`), or these columns.
#[derive(Clone, Debug, PartialEq)]
pub struct Affected {
    pub id: String,
    pub label: String,
    pub time: u64,
    pub whole: bool,
    pub cols: Vec<String>,
}

/// What restoring some changes does: the rows it writes, the steps it takes out or trims, and
/// the later changes that lose something.
#[derive(Clone, Debug, Default)]
pub struct RestorePlan {
    pub rows: Vec<RowPlan>,
    pub ops: Vec<LogOp>,
    pub affected: Vec<Affected>,
}

/// A tracked row.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: Id,
    /// The key's columns and values, for finding the row.
    pub key: Vec<(String, Value)>,
    pub change: Change,
}

/// What a column holds, for reading a value back as the database gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Int,
    UInt,
    Float,
    Double,
    Text,
    /// A column the tables no longer have.
    Unknown,
}

/// What the tables look like: needed to read a file's plain numbers back as typed values.
pub trait Shape {
    /// A table's key columns (empty: every column is the key).
    fn key(&self, table: &str) -> Vec<String>;
    /// A table's columns in its own order (a file lists them by name).
    fn columns(&self, table: &str) -> Vec<String>;
    fn kind(&self, table: &str, column: &str) -> Kind;
}

fn rel_path(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
}

/// Every `.toml` under `dir`, as `/`-separated paths relative to `root`. Folders whose name
/// starts with a dot (`.git`) are skipped.
fn toml_files(root: &Path, dir: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
    let mut list: Vec<_> = std::fs::read_dir(dir)?.flatten().collect();
    list.sort_by_key(|e| e.file_name());
    for e in list {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            toml_files(root, &path, out)?;
        } else if name.ends_with(".toml") {
            if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
            }
        }
    }
    Ok(())
}

/// The changes folder's rows, in memory.
pub struct Content {
    root: PathBuf,
    rows: BTreeMap<Id, Entry>,
    /// File → what last changed it.
    labels: BTreeMap<String, String>,
    /// Files found holding a row that belongs in another file (moved by hand): rewritten with
    /// the next save, so no row is kept twice.
    stray: BTreeSet<String>,
    /// Each row's changes as they were made, oldest first ([`Logged`]).
    logs: BTreeMap<Id, Vec<Logged>>,
}

impl Content {
    /// Nothing changed, in `root`.
    pub fn empty(root: &Path) -> Self {
        Self { root: root.to_path_buf(), rows: BTreeMap::new(), labels: BTreeMap::new(), stray: BTreeSet::new(), logs: BTreeMap::new() }
    }

    /// Read the folder (one that isn't there yet holds nothing). The second value: files that
    /// couldn't be read, each with why. Their rows are unknown, so nothing should be applied
    /// until they are mended.
    pub fn open(root: &Path, shape: &dyn Shape) -> std::io::Result<(Self, Vec<String>)> {
        let mut content = Self::empty(root);
        let mut bad = Vec::new();
        if !root.is_dir() {
            return Ok((content, bad));
        }
        let mut files = Vec::new();
        toml_files(root, root, &mut files)?;
        for file in files {
            let path = rel_path(root, &file);
            let text = std::fs::read_to_string(&path)?;
            match read_file(&text, shape) {
                Err(e) => bad.push(format!("{file}: {e}")),
                Ok((label, entries)) => {
                    // A file written before forge kept each change: its rows are one change,
                    // made when the file was last written.
                    let made = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs());
                    for (e, mut steps) in entries {
                        if e.id.file() != file {
                            content.stray.insert(file.clone());
                        }
                        if steps.is_empty() {
                            steps.push(Logged { id: format!("file:{file}"), time: made, label: label.clone(), change: e.change.clone() });
                        }
                        content.labels.entry(e.id.file()).or_insert_with(|| label.clone());
                        content.logs.insert(e.id.clone(), steps);
                        content.rows.insert(e.id.clone(), e);
                    }
                }
            }
        }
        Ok((content, bad))
    }

    pub fn get(&self, id: &Id) -> Option<&Entry> {
        self.rows.get(id)
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.rows.values()
    }

    /// Track `change` for a row (`None`: stop tracking it). Returns the file to save.
    pub fn put(&mut self, id: Id, key: Vec<(String, Value)>, change: Option<Change>) -> String {
        let file = id.file();
        match change {
            Some(change) => {
                self.rows.insert(id.clone(), Entry { id, key, change });
            }
            None => {
                self.rows.remove(&id);
            }
        }
        file
    }

    /// Whether `file` has a label (it holds changes already).
    pub fn labelled(&self, file: &str) -> bool {
        self.labels.get(file).is_some_and(|l| !l.is_empty())
    }

    /// The rows kept in `file`, in order.
    pub fn in_file(&self, file: &str) -> Vec<&Entry> {
        self.rows.values().filter(|e| e.id.file() == file).collect()
    }

    /// Write these files as the rows are now (a file with no rows left is removed), each under
    /// `label` (`None`: the label it had).
    pub fn save(&mut self, files: &BTreeSet<String>, label: Option<&str>) -> std::io::Result<()> {
        let mut todo: BTreeSet<String> = files.clone();
        todo.append(&mut self.stray);
        let mut gone = Vec::new();
        for file in todo {
            let path = rel_path(&self.root, &file);
            if let (Some(l), true) = (label, files.contains(&file)) {
                self.labels.insert(file.clone(), l.to_string());
            }
            let entries = self.in_file(&file);
            if entries.is_empty() {
                crate::changes::store::remove_file(&path)?;
                gone.push(file.clone());
                // Its folders go with their last file (`remove_dir` leaves one with anything
                // in it), up to the changes folder itself.
                let mut dir = path.parent();
                while let Some(d) = dir.filter(|d| *d != self.root && d.starts_with(&self.root)) {
                    if std::fs::remove_dir(d).is_err() {
                        break;
                    }
                    dir = d.parent();
                }
                continue;
            }
            let text = file_text(self.labels.get(&file).map_or("", |l| l.as_str()), &entries, &self.logs);
            crate::changes::store::replace_file(&path, text.as_bytes())?;
        }
        for file in gone {
            self.labels.remove(&file);
        }
        Ok(())
    }

    /// Forget a row's steps (it is no longer tracked).
    pub fn drop_log(&mut self, id: &Id) {
        self.logs.remove(id);
    }

    /// A row's steps, oldest first.
    pub fn log(&self, id: &Id) -> &[Logged] {
        self.logs.get(id).map_or(&[][..], |l| l.as_slice())
    }

    /// A tracked row's steps; one with none (kept before steps were) is one change, named by
    /// its file.
    fn steps(&self, e: &Entry) -> Vec<Logged> {
        match self.logs.get(&e.id) {
            Some(l) if !l.is_empty() => l.clone(),
            _ => {
                let file = e.id.file();
                vec![Logged { id: format!("file:{file}"), time: 0, label: self.labels.get(&file).cloned().unwrap_or_default(), change: e.change.clone() }]
            }
        }
    }

    /// Do `op` (or, `forward` false, take it back). Returns the file it touches.
    pub fn apply(&mut self, op: &LogOp, forward: bool) -> String {
        match (op, forward) {
            (LogOp::Add(id, _, step), true) => self.logs.entry(id.clone()).or_default().push(step.clone()),
            (LogOp::Add(id, _, step), false) | (LogOp::Remove(id, _, step), true) => {
                if let Some(steps) = self.logs.get_mut(id) {
                    if let Some(at) = steps.iter().rposition(|s| s.id == step.id) {
                        steps.remove(at);
                    }
                    if steps.is_empty() {
                        self.logs.remove(id);
                    }
                }
            }
            (LogOp::Remove(id, at, step), false) => {
                let steps = self.logs.entry(id.clone()).or_default();
                steps.insert((*at).min(steps.len()), step.clone());
            }
            (LogOp::Put(id, was, now), forward) => {
                let (from, to) = if forward { (was, now) } else { (now, was) };
                if let Some(s) = self.logs.get_mut(id).and_then(|l| l.iter_mut().find(|s| s.id == from.id)) {
                    *s = to.clone();
                }
            }
        }
        match op {
            LogOp::Add(id, ..) | LogOp::Remove(id, ..) | LogOp::Put(id, ..) => id.file(),
        }
    }

    /// What restoring the changes `ids` does. Each row they wrote goes back to how it was before
    /// the first of them: a column to what it was, a row they added goes, one they removed is
    /// back. Later changes lose what they did to the same columns (to the whole row, where
    /// either added or removed it); one left with nothing goes.
    pub fn restore_plan(&self, ids: &BTreeSet<String>) -> RestorePlan {
        let mut plan = RestorePlan::default();
        // How many rows each change wrote, and what each later one loses.
        let mut total: BTreeMap<String, usize> = BTreeMap::new();
        for e in self.rows.values() {
            for step in self.steps(e) {
                *total.entry(step.id).or_default() += 1;
            }
        }
        let mut lost: BTreeMap<String, (Logged, usize, BTreeSet<String>)> = BTreeMap::new();
        for e in self.rows.values() {
            let steps = self.steps(e);
            if !steps.iter().any(|s| ids.contains(&s.id)) {
                continue;
            }
            // `whole`: the row's goal when a change of `ids` added or removed it.
            let mut whole: Option<Goal> = None;
            let mut cols: BTreeMap<String, Value> = BTreeMap::new();
            let mut base: Option<Row> = None;
            let mut at = 0;
            for step in steps {
                let mut lose = |step: &Logged, gone: bool, names: Vec<String>| {
                    let l = lost.entry(step.id.clone()).or_insert_with(|| (step.clone(), 0, BTreeSet::new()));
                    l.1 += usize::from(gone);
                    l.2.extend(names);
                };
                if ids.contains(&step.id) {
                    if whole.is_none() {
                        match &step.change {
                            Change::New(_) if cols.is_empty() => whole = Some(Goal::Gone),
                            Change::Deleted(was) if cols.is_empty() => whole = Some(Goal::Back(was.clone())),
                            Change::Deleted(was) => base = Some(was.clone()),
                            Change::New(_) => {}
                            Change::Changed(cs) => {
                                for c in cs {
                                    cols.entry(c.name.clone()).or_insert_with(|| c.was.clone());
                                }
                            }
                        }
                    }
                    plan.ops.push(LogOp::Remove(e.id.clone(), at, step));
                    continue;
                }
                let names = |c: &Change| match c {
                    Change::Changed(cs) => cs.iter().map(|c| c.name.clone()).collect(),
                    _ => Vec::new(),
                };
                if whole.is_some() {
                    lose(&step, true, names(&step.change));
                    plan.ops.push(LogOp::Remove(e.id.clone(), at, step));
                    continue;
                }
                if cols.is_empty() {
                    at += 1;
                    continue;
                }
                match &step.change {
                    Change::Changed(cs) => {
                        let (gone, kept): (Vec<&Col>, Vec<&Col>) = cs.iter().partition(|c| cols.contains_key(&c.name));
                        if gone.is_empty() {
                            at += 1;
                        } else if kept.is_empty() {
                            lose(&step, true, names(&step.change));
                            plan.ops.push(LogOp::Remove(e.id.clone(), at, step));
                        } else {
                            lose(&step, false, gone.iter().map(|c| c.name.clone()).collect());
                            let now = Logged { change: Change::Changed(kept.into_iter().cloned().collect()), ..step.clone() };
                            plan.ops.push(LogOp::Put(e.id.clone(), step, now));
                            at += 1;
                        }
                    }
                    Change::Deleted(was) => {
                        base = Some(was.clone());
                        lose(&step, true, Vec::new());
                        plan.ops.push(LogOp::Remove(e.id.clone(), at, step));
                    }
                    Change::New(_) => {
                        lose(&step, true, Vec::new());
                        plan.ops.push(LogOp::Remove(e.id.clone(), at, step));
                    }
                }
            }
            let goal = whole.unwrap_or(Goal::Cols { cols: cols.into_iter().collect(), base });
            plan.rows.push(RowPlan { id: e.id.clone(), key: e.key.clone(), goal, expect: e.change.clone() });
        }
        let mut affected: Vec<Affected> = lost
            .into_iter()
            .map(|(id, (step, gone, cols))| Affected {
                whole: total.get(&id).is_some_and(|n| *n == gone),
                id,
                label: step.label,
                time: step.time,
                cols: cols.into_iter().collect(),
            })
            .collect();
        affected.sort_by(|a, b| a.time.cmp(&b.time).then_with(|| a.id.cmp(&b.id)));
        plan.affected = affected;
        plan
    }

    /// Every change still in the folder, newest first, for the Changes window: one per step id,
    /// with each row it wrote.
    pub fn changes(&self) -> Vec<ChangeSummary> {
        let mut by: BTreeMap<String, ChangeSummary> = BTreeMap::new();
        // Only rows the folder still tracks (one back as it was has no file).
        for e in self.rows.values() {
            for step in self.steps(e) {
                let s = by.entry(step.id.clone()).or_insert_with(|| ChangeSummary {
                    id: step.id.clone(),
                    label: step.label.clone(),
                    time: step.time,
                    rows: Vec::new(),
                    affected: Vec::new(),
                });
                let (how, cols) = match &step.change {
                    Change::New(_) => ("added", Vec::new()),
                    Change::Changed(cols) => {
                        ("changed", cols.iter().map(|c| (c.name.clone(), format!("{} {} → {}", c.name, shown_text(&c.was), shown_text(&c.set)))).collect())
                    }
                    Change::Deleted(_) => ("deleted", Vec::new()),
                };
                s.rows.push(RowSummary { head: crate::changes::history::key_text(&e.id.table, &e.key), how, cols });
            }
        }
        let mut out: Vec<ChangeSummary> = by.into_values().collect();
        for c in &mut out {
            if c.rows.len() == 1 {
                c.rows[0].head.clear();
            }
        }
        out.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| b.id.cmp(&a.id)));
        for c in &mut out {
            c.affected = self.restore_plan(&BTreeSet::from([c.id.clone()])).affected;
        }
        out
    }

    /// The changes by the thing each was made to ([`subject`]), the thing changed last first.
    pub fn records(&self) -> Vec<RecordSummary> {
        let mut out: Vec<RecordSummary> = Vec::new();
        let mut at: BTreeMap<String, usize> = BTreeMap::new();
        // Newest first, so a thing's title is its newest change's.
        for c in self.changes() {
            let (key, title) = subject(&c.label);
            let i = *at.entry(key.clone()).or_insert_with(|| {
                out.push(RecordSummary { key, title, time: c.time, changes: Vec::new(), affected: Vec::new() });
                out.len() - 1
            });
            out[i].changes.push(c);
        }
        for r in &mut out {
            let ids: BTreeSet<String> = r.changes.iter().map(|c| c.id.clone()).collect();
            r.affected = self.restore_plan(&ids).affected;
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests;
