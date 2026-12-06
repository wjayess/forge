//! The history: every change forge makes to the sandbox, with exactly what it replaced, so any
//! change can be undone (and redone) later, in any order, and a crash mid-change is finished or
//! rolled back on the next start.
//!
//! It lives in its own database (`[sandbox] meta_db`, InnoDB), apart from the sandbox, so
//! rebuilding the sandbox never loses it. An entry is a list of items:
//! - a **row**: a table, the whole row before and the whole row after (none before = an insert,
//!   none after = a delete). Values are stored with their MySQL types (a FLOAT's exact bits), so
//!   undo writes back exactly what was there.
//! - a **file**: a path in the sandbox folder and the hash of its contents before and after, the
//!   contents themselves in the [`crate::store`].
//!
//! Most VMaNGOS tables are MyISAM, which can't roll a half-done write back, so the entry is written
//! *before* the data is touched: `applying` (or `undoing`/`redoing`) while the writes happen, then
//! `applied` (or `undone`). An entry found still in a transitional state on the next connect is
//! finished, item by item, from what each item's row or file is now.
//!
//! Undo and redo only write an item that is still the way the entry left it. When a later change
//! touched the same row or file, nothing is written and [`HistoryError::Conflict`] names the
//! entries in the way.
//!
//! Every write goes to a database whose name starts with `forge_` ([`assert_forge_db`]). The one
//! exception is Publish ([`crate::publish`]): a second history, [`History::for_publish`], with its
//! own tables (`publish_entry`, `publish_item`), writes to the real world database it was made
//! for and nowhere else. Its "applied" entries are published, its "undone" ones unpublished.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use mysql::prelude::Queryable;
use mysql::{Conn, Params, Value};
use serde_json::{json, Value as J};

use crate::store::{self, Store};

/// A row as read: every column's name and value, in table order.
pub type Row = Vec<(String, Value)>;

/// One thing an entry changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Row {
        table: String,
        before: Option<Row>,
        after: Option<Row>,
    },
    File {
        /// Relative to the sandbox folder, `/`-separated.
        path: String,
        before: Option<String>,
        after: Option<String>,
    },
}

/// An entry, for the History window.
#[derive(Clone, Debug)]
pub struct EntrySummary {
    pub id: u64,
    pub created: String,
    pub label: String,
    pub state: String,
    pub note: Option<String>,
    /// Per table or file: (target, inserts, updates, deletes).
    pub targets: Vec<(String, u64, u64, u64)>,
}

#[derive(Debug)]
pub enum HistoryError {
    /// Later changes touched the same rows or files: the entries in the way, newest first, and
    /// how many items were affected.
    Conflict {
        blockers: Vec<(u64, String)>,
        items: usize,
    },
    Other(String),
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HistoryError::Conflict { blockers, items } if blockers.is_empty() => write!(
                f,
                "{items} row(s) or file(s) changed outside forge since; nothing was written"
            ),
            HistoryError::Conflict { blockers, items } => write!(
                f,
                "{items} row(s) or file(s) were changed again by {} later change(s); nothing \
                 was written",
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

/// forge only ever writes to databases named `forge_…`.
pub fn assert_forge_db(name: &str) -> HResult<()> {
    let ok = name.starts_with("forge_")
        && name.len() > 6
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(())
    } else {
        Err(HistoryError::Other(format!(
            "refusing to write to database `{name}`: forge only writes to databases named forge_…"
        )))
    }
}

/// Publish's tests stand a `forge_test_…` database in for the real one (forge's user can't make
/// any other); outside tests no `forge_…` database is ever a publish target.
fn test_real(name: &str) -> bool {
    cfg!(test) && name.starts_with("forge_test_")
}

/// A table or column name, quoted. Names come from the schema itself, never from typed input.
pub fn q(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

// ---------------------------------------------------------------------------------------------
// Values as JSON, exactly.

/// A value as JSON, keeping its MySQL type: floats as their bits, bytes as text when they are
/// UTF-8, else hex.
pub fn cell_to_json(v: &Value) -> J {
    match v {
        Value::NULL => J::Null,
        Value::Int(i) => json!({ "i": i }),
        Value::UInt(u) => json!({ "u": u }),
        Value::Float(f) => json!({ "f": f.to_bits() }),
        Value::Double(d) => json!({ "d": d.to_bits() }),
        Value::Bytes(b) => match std::str::from_utf8(b) {
            Ok(s) => json!({ "s": s }),
            Err(_) => json!({ "x": hex_encode(b) }),
        },
        Value::Date(y, mo, d, h, mi, s, us) => json!({ "date": [y, mo, d, h, mi, s, us] }),
        Value::Time(neg, d, h, mi, s, us) => json!({ "time": [neg, d, h, mi, s, us] }),
    }
}

pub fn json_to_cell(j: &J) -> HResult<Value> {
    let bad = || HistoryError::Other(format!("unreadable stored value {j}"));
    if j.is_null() {
        return Ok(Value::NULL);
    }
    let obj = j.as_object().ok_or_else(bad)?;
    let (tag, v) = obj.iter().next().ok_or_else(bad)?;
    let n = |v: &J| v.as_u64().ok_or_else(bad);
    Ok(match tag.as_str() {
        "i" => Value::Int(v.as_i64().ok_or_else(bad)?),
        "u" => Value::UInt(n(v)?),
        "f" => Value::Float(f32::from_bits(n(v)? as u32)),
        "d" => Value::Double(f64::from_bits(n(v)?)),
        "s" => Value::Bytes(v.as_str().ok_or_else(bad)?.as_bytes().to_vec()),
        "x" => Value::Bytes(hex_decode(v.as_str().ok_or_else(bad)?).ok_or_else(bad)?),
        "date" => {
            let a = v.as_array().filter(|a| a.len() == 7).ok_or_else(bad)?;
            let g = |i: usize| a[i].as_u64().ok_or_else(bad);
            Value::Date(
                g(0)? as u16,
                g(1)? as u8,
                g(2)? as u8,
                g(3)? as u8,
                g(4)? as u8,
                g(5)? as u8,
                g(6)? as u32,
            )
        }
        "time" => {
            let a = v.as_array().filter(|a| a.len() == 6).ok_or_else(bad)?;
            let g = |i: usize| a[i].as_u64().ok_or_else(bad);
            Value::Time(
                a[0].as_bool().ok_or_else(bad)?,
                g(1)? as u32,
                g(2)? as u8,
                g(3)? as u8,
                g(4)? as u8,
                g(5)? as u32,
            )
        }
        _ => return Err(bad()),
    })
}

fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

pub fn row_to_json(row: &Row) -> String {
    let arr: Vec<J> = row
        .iter()
        .map(|(c, v)| json!([c, cell_to_json(v)]))
        .collect();
    J::Array(arr).to_string()
}

pub fn row_from_json(text: &str) -> HResult<Row> {
    let j: J = serde_json::from_str(text).map_err(|e| HistoryError::Other(e.to_string()))?;
    let arr = j
        .as_array()
        .ok_or_else(|| HistoryError::Other("stored row is not a list".into()))?;
    arr.iter()
        .map(|pair| {
            let name = pair
                .get(0)
                .and_then(J::as_str)
                .ok_or_else(|| HistoryError::Other("stored row has no column name".into()))?;
            let v = json_to_cell(pair.get(1).unwrap_or(&J::Null))?;
            Ok((name.to_string(), v))
        })
        .collect()
}

/// Rows equal column by column, whatever their column order.
pub(crate) fn same_row(a: &Row, b: &Row) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let m: HashMap<&str, &Value> = a.iter().map(|(c, v)| (c.as_str(), v)).collect();
    b.iter().all(|(c, v)| m.get(c.as_str()) == Some(&v))
}

/// Read rows with the binary protocol, so values come back typed (a FLOAT as an f32, not text).
pub fn read_rows(conn: &mut Conn, query: &str, params: Vec<Value>) -> HResult<Vec<Row>> {
    let params = if params.is_empty() {
        Params::Empty
    } else {
        Params::Positional(params)
    };
    let rows: Vec<mysql::Row> = conn.exec(query, params)?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let names: Vec<String> = r
                .columns_ref()
                .iter()
                .map(|c| c.name_str().into_owned())
                .collect();
            names.into_iter().zip(r.unwrap()).collect()
        })
        .collect())
}

// ---------------------------------------------------------------------------------------------
// The history.

/// Which way an entry is being written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dir {
    /// before → after: applying or redoing.
    Forward,
    /// after → before: undoing.
    Back,
}

/// Where an item stands now, relative to the write in hand.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stand {
    AtOrigin,
    AtTarget,
    Neither,
}

/// Which database a history may write.
#[derive(Clone, Debug)]
enum Guard {
    /// The sandbox: only `forge_…` databases.
    Sandbox,
    /// Publish: exactly the real world database named here, never a `forge_…` one.
    Publish(String),
}

/// The history, as the database thread holds it.
pub struct History {
    meta: String,
    world: String,
    /// Where file items' paths start: the sandbox folder (or Publish's SQL folder).
    root: PathBuf,
    store: Store,
    /// Table → its primary key columns (empty: no primary key; every column is the key).
    keys: HashMap<String, Vec<String>>,
    /// The entry and item tables in `meta`.
    entries: &'static str,
    items: &'static str,
    guard: Guard,
    /// How many entries it keeps ([`KEEP`]; tests use fewer).
    keep: usize,
    /// Publish: file paths starting with one of these prefixes (`client/Data`, `server/data`)
    /// live in that real folder instead of under `root` ([`History::with_real_folders`]).
    folders: Vec<(String, PathBuf)>,
}

/// How many entries each history keeps (Jacob's rule). Past that, the oldest sandbox change is
/// folded into the base (the hidden "earlier changes" Rebuild and Publish still use, which can't
/// be undone), and the oldest publish is let go, its rows' "last seen on the real server" kept in
/// `publish_seen` for the conflict check. An unpublished entry is let go at once.
pub const KEEP: usize = 20;

/// The base entry's state and label.
const BASE: &str = "base";
const BASE_LABEL: &str = "Earlier changes";

/// Keys per chunked statement.
const CHUNK: usize = 400;

impl History {
    /// `meta` and `world` are database names (both `forge_…`); `root` is the sandbox folder.
    pub fn new(meta: &str, world: &str, root: &Path) -> HResult<Self> {
        assert_forge_db(meta)?;
        assert_forge_db(world)?;
        Ok(Self {
            meta: meta.to_string(),
            world: world.to_string(),
            root: root.to_path_buf(),
            store: Store::new(root.join("store")),
            keys: HashMap::new(),
            entries: "change_entry",
            items: "change_item",
            guard: Guard::Sandbox,
            keep: KEEP,
            folders: Vec::new(),
        })
    }

    /// Publish's history: entries in `meta`'s `publish_*` tables, rows written to `real_world`
    /// (the real world database, and only it), files under `sql_root` (the SQL folder), file
    /// versions in the sandbox's store at `store_root`.
    pub fn for_publish(
        meta: &str,
        real_world: &str,
        sql_root: &Path,
        store_root: &Path,
    ) -> HResult<Self> {
        assert_forge_db(meta)?;
        let plain = !real_world.is_empty()
            && real_world
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !plain || (real_world.starts_with("forge_") && !test_real(real_world)) {
            return Err(HistoryError::Other(format!(
                "`{real_world}` isn't a real world database forge can publish to"
            )));
        }
        Ok(Self {
            meta: meta.to_string(),
            world: real_world.to_string(),
            root: sql_root.to_path_buf(),
            store: Store::new(store_root),
            keys: HashMap::new(),
            entries: "publish_entry",
            items: "publish_item",
            guard: Guard::Publish(real_world.to_string()),
            keep: KEEP,
            folders: Vec::new(),
        })
    }

    /// Publish: the real client `Data` and server data folders, so a published client table
    /// goes where the sandbox's copy came from. A file item's path is then the sandbox's own
    /// (`client/Data/patch-F.MPQ`, `server/data/5875/dbc/…`), the same key in both histories.
    pub fn with_real_folders(mut self, client_data: &Path, server_data: Option<&Path>) -> Self {
        self.folders = vec![("client/Data".to_string(), client_data.to_path_buf())];
        if let Some(server) = server_data {
            self.folders
                .push(("server/data".to_string(), server.to_path_buf()));
        }
        self
    }

    /// Keep `n` entries instead of [`KEEP`] (tests).
    #[cfg(test)]
    pub(crate) fn keeping(mut self, n: usize) -> Self {
        self.keep = n;
        self
    }

    /// The entry table, quoted.
    fn et(&self) -> String {
        format!("{}.{}", q(&self.meta), q(self.entries))
    }

    /// The item table, quoted.
    fn it(&self) -> String {
        format!("{}.{}", q(&self.meta), q(self.items))
    }

    /// Whether this history may write to its world database (checked before every write).
    fn check_write(&self) -> HResult<()> {
        match &self.guard {
            Guard::Sandbox => assert_forge_db(&self.world),
            Guard::Publish(real)
                if *real == self.world && (!real.starts_with("forge_") || test_real(real)) =>
            {
                Ok(())
            }
            Guard::Publish(_) => Err(HistoryError::Other(format!(
                "refusing to publish to `{}`",
                self.world
            ))),
        }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn world(&self) -> &str {
        &self.world
    }

    /// Create the history database and tables if they aren't there.
    pub fn ensure_schema(conn: &mut Conn, meta: &str) -> HResult<()> {
        assert_forge_db(meta)?;
        let m = q(meta);
        conn.query_drop(format!(
            "CREATE DATABASE IF NOT EXISTS {m} CHARACTER SET utf8mb4"
        ))?;
        conn.query_drop(format!(
            "CREATE TABLE IF NOT EXISTS {m}.`change_entry` (
                `id` BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
                `created` DATETIME(6) NOT NULL,
                `changed` DATETIME(6) NOT NULL,
                `label` VARCHAR(255) NOT NULL,
                `state` VARCHAR(16) NOT NULL,
                `note` TEXT NULL,
                KEY `state_changed` (`state`, `changed`)
            ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"
        ))?;
        conn.query_drop(format!(
            "CREATE TABLE IF NOT EXISTS {m}.`change_item` (
                `entry_id` BIGINT UNSIGNED NOT NULL,
                `seq` INT UNSIGNED NOT NULL,
                `kind` VARCHAR(4) NOT NULL,
                `target` VARCHAR(255) NOT NULL,
                `row_key` VARCHAR(1024) NOT NULL,
                `before_val` LONGTEXT NULL,
                `after_val` LONGTEXT NULL,
                PRIMARY KEY (`entry_id`, `seq`),
                KEY `target_key` (`target`(100), `row_key`(200))
            ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"
        ))?;
        // Publish's history: the same shapes ([`History::for_publish`]).
        for (entries, items) in [("publish_entry", "publish_item")] {
            conn.query_drop(format!(
                "CREATE TABLE IF NOT EXISTS {m}.`{entries}` (
                    `id` BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
                    `created` DATETIME(6) NOT NULL,
                    `changed` DATETIME(6) NOT NULL,
                    `label` VARCHAR(255) NOT NULL,
                    `state` VARCHAR(16) NOT NULL,
                    `note` TEXT NULL,
                    KEY `state_changed` (`state`, `changed`)
                ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"
            ))?;
            conn.query_drop(format!(
                "CREATE TABLE IF NOT EXISTS {m}.`{items}` (
                    `entry_id` BIGINT UNSIGNED NOT NULL,
                    `seq` INT UNSIGNED NOT NULL,
                    `kind` VARCHAR(4) NOT NULL,
                    `target` VARCHAR(255) NOT NULL,
                    `row_key` VARCHAR(1024) NOT NULL,
                    `before_val` LONGTEXT NULL,
                    `after_val` LONGTEXT NULL,
                    PRIMARY KEY (`entry_id`, `seq`),
                    KEY `target_key` (`target`(100), `row_key`(200))
                ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"
            ))?;
        }
        // What forge last saw on the real server for rows of publishes it let go ([`KEEP`]).
        conn.query_drop(format!(
            "CREATE TABLE IF NOT EXISTS {m}.`publish_seen` (
                `key_hash` CHAR(64) NOT NULL PRIMARY KEY,
                `target` VARCHAR(255) NOT NULL,
                `row_key` VARCHAR(1024) NOT NULL,
                `seen` LONGTEXT NULL,
                `changed` DATETIME(6) NOT NULL
            ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"
        ))?;
        // Names forge gives shared lists ("Riverpaw Gnoll drops"); VMaNGOS has none.
        conn.query_drop(format!(
            "CREATE TABLE IF NOT EXISTS {m}.`list_names` (
                `kind` VARCHAR(32) NOT NULL,
                `id` INT UNSIGNED NOT NULL,
                `name` VARCHAR(255) NOT NULL,
                PRIMARY KEY (`kind`, `id`)
            ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"
        ))?;
        conn.query_drop(format!(
            "CREATE TABLE IF NOT EXISTS {m}.`sandbox_info` (
                `id` TINYINT UNSIGNED NOT NULL PRIMARY KEY,
                `source_db` VARCHAR(64) NOT NULL,
                `world_db` VARCHAR(64) NOT NULL,
                `state` VARCHAR(16) NOT NULL,
                `built` DATETIME NULL,
                `note` TEXT NULL
            ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4"
        ))?;
        Ok(())
    }

    /// A table's primary key columns, read once.
    pub(crate) fn key_columns(&mut self, conn: &mut Conn, table: &str) -> HResult<Vec<String>> {
        if let Some(k) = self.keys.get(table) {
            return Ok(k.clone());
        }
        let mut cols: Vec<String> = conn.exec(
            "SELECT `COLUMN_NAME` FROM information_schema.`KEY_COLUMN_USAGE` \
             WHERE `TABLE_SCHEMA` = ? AND `TABLE_NAME` = ? AND `CONSTRAINT_NAME` = 'PRIMARY' \
             ORDER BY `ORDINAL_POSITION`",
            (&self.world, table),
        )?;
        if cols.is_empty() {
            cols = Self::unique_key(conn, &self.world, table)?;
        }
        self.keys.insert(table.to_string(), cols.clone());
        Ok(cols)
    }

    /// A table without a primary key: its first unique key whose columns are all NOT NULL (such
    /// a key tells rows apart as a primary key would; `npc_trainer`'s entry + spell + build).
    /// Empty when there's none.
    fn unique_key(conn: &mut Conn, world: &str, table: &str) -> HResult<Vec<String>> {
        let rows: Vec<(String, String, String)> = conn.exec(
            "SELECT `INDEX_NAME`, `COLUMN_NAME`, `NULLABLE` FROM information_schema.`STATISTICS` \
             WHERE `TABLE_SCHEMA` = ? AND `TABLE_NAME` = ? AND `NON_UNIQUE` = 0 \
             ORDER BY `INDEX_NAME`, `SEQ_IN_INDEX`",
            (world, table),
        )?;
        let mut keys: Vec<(String, Vec<String>, bool)> = Vec::new();
        for (index, col, nullable) in rows {
            match keys.last_mut() {
                Some((i, cols, ok)) if *i == index => {
                    cols.push(col);
                    *ok &= nullable.is_empty();
                }
                _ => keys.push((index, vec![col], nullable.is_empty())),
            }
        }
        Ok(keys
            .into_iter()
            .find(|(_, _, ok)| *ok)
            .map(|(_, cols, _)| cols)
            .unwrap_or_default())
    }

    /// A row's key: its primary key values, or every value when the table has none.
    pub(crate) fn key_of(pk: &[String], row: &Row) -> Vec<(String, Value)> {
        if pk.is_empty() {
            return row.clone();
        }
        pk.iter()
            .map(|c| {
                let v = row
                    .iter()
                    .find(|(n, _)| n == c)
                    .map(|(_, v)| v.clone())
                    .unwrap_or(Value::NULL);
                (c.clone(), v)
            })
            .collect()
    }

    pub(crate) fn key_json(key: &[(String, Value)]) -> String {
        J::Array(key.iter().map(|(_, v)| cell_to_json(v)).collect()).to_string()
    }

    /// An item's `row_key` column: its row's key (or its path), for finding later changes to it.
    fn item_key(&mut self, conn: &mut Conn, item: &Item) -> HResult<(String, String, String)> {
        Ok(match item {
            Item::Row {
                table,
                before,
                after,
            } => {
                let pk = self.key_columns(conn, table)?;
                let row = before
                    .as_ref()
                    .or(after.as_ref())
                    .ok_or_else(|| HistoryError::Other("a row change with neither side".into()))?;
                (
                    "row".into(),
                    table.clone(),
                    Self::key_json(&Self::key_of(&pk, row)),
                )
            }
            Item::File { path, .. } => ("file".into(), path.clone(), path.clone()),
        })
    }

    /// Whether a file path goes to one of the real folders ([`Self::with_real_folders`]).
    pub fn maps_file(&self, rel: &str) -> bool {
        self.folders
            .iter()
            .any(|(prefix, _)| rel.strip_prefix(prefix.as_str()).is_some_and(|r| r.starts_with('/')))
    }

    pub(crate) fn file_path(&self, rel: &str) -> PathBuf {
        for (prefix, dir) in &self.folders {
            if let Some(rest) = rel.strip_prefix(prefix.as_str()).and_then(|r| r.strip_prefix('/')) {
                return rest.split('/').fold(dir.clone(), |p, part| p.join(part));
            }
        }
        rel.split('/')
            .fold(self.root.clone(), |p, part| p.join(part))
    }

    // -- reading the current state ------------------------------------------------------------

    /// The current rows at these keys, by key json.
    pub(crate) fn current_rows(
        &mut self,
        conn: &mut Conn,
        table: &str,
        keys: &[Vec<(String, Value)>],
    ) -> HResult<HashMap<String, Row>> {
        let pk = self.key_columns(conn, table)?;
        let t = format!("{}.{}", q(&self.world), q(table));
        let mut out = HashMap::new();
        if pk.is_empty() {
            // No primary key: one lookup per row, matching every column (null-safe).
            for key in keys {
                let cond: Vec<String> =
                    key.iter().map(|(c, _)| format!("{} <=> ?", q(c))).collect();
                let params = key.iter().map(|(_, v)| v.clone()).collect();
                let rows = read_rows(
                    conn,
                    &format!("SELECT * FROM {t} WHERE {} LIMIT 1", cond.join(" AND ")),
                    params,
                )?;
                if let Some(r) = rows.into_iter().next() {
                    out.insert(Self::key_json(&Self::key_of(&pk, &r)), r);
                }
            }
            return Ok(out);
        }
        let cols = pk.iter().map(|c| q(c)).collect::<Vec<_>>().join(", ");
        let one = format!("({})", vec!["?"; pk.len()].join(", "));
        let mut seen = HashSet::new();
        let unique: Vec<&Vec<(String, Value)>> = keys
            .iter()
            .filter(|k| seen.insert(Self::key_json(k)))
            .collect();
        for chunk in unique.chunks(CHUNK) {
            let list = vec![one.as_str(); chunk.len()].join(", ");
            let params: Vec<Value> = chunk
                .iter()
                .flat_map(|k| k.iter().map(|(_, v)| v.clone()))
                .collect();
            let rows = read_rows(
                conn,
                &format!("SELECT * FROM {t} WHERE ({cols}) IN ({list})"),
                params,
            )?;
            for r in rows {
                out.insert(Self::key_json(&Self::key_of(&pk, &r)), r);
            }
        }
        Ok(out)
    }

    /// Where each item stands, for writing it in `dir`.
    fn stands(&mut self, conn: &mut Conn, items: &[Item], dir: Dir) -> HResult<Vec<Stand>> {
        // Batch the row lookups per table.
        let mut wanted: HashMap<String, Vec<Vec<(String, Value)>>> = HashMap::new();
        for item in items {
            if let Item::Row {
                table,
                before,
                after,
            } = item
            {
                let pk = self.key_columns(conn, table)?;
                for row in [before, after].into_iter().flatten() {
                    wanted
                        .entry(table.clone())
                        .or_default()
                        .push(Self::key_of(&pk, row));
                }
            }
        }
        let mut current: HashMap<String, HashMap<String, Row>> = HashMap::new();
        for (table, keys) in &wanted {
            let rows = self.current_rows(conn, table, keys)?;
            current.insert(table.clone(), rows);
        }

        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let stand = match item {
                Item::Row {
                    table,
                    before,
                    after,
                } => {
                    let pk = self.key_columns(conn, table)?;
                    let (origin, target) = match dir {
                        Dir::Forward => (before, after),
                        Dir::Back => (after, before),
                    };
                    let now = current.get(table);
                    let at = |row: &Row| {
                        now.and_then(|m| m.get(&Self::key_json(&Self::key_of(&pk, row))))
                    };
                    // Is the table in the state `want`, as far as `want` and `other` cover?
                    let holds = |want: &Option<Row>, other: &Option<Row>| -> bool {
                        let want_ok = match want {
                            Some(w) => at(w).is_some_and(|cur| same_row(cur, w)),
                            None => true,
                        };
                        // The other side's key must be empty, unless the two share a key.
                        let other_ok = match (other, want) {
                            (Some(o), Some(w)) if Self::key_of(&pk, o) == Self::key_of(&pk, w) => {
                                true
                            }
                            (Some(o), _) => at(o).is_none(),
                            (None, _) => true,
                        };
                        want_ok && other_ok
                    };
                    if holds(origin, target) {
                        Stand::AtOrigin
                    } else if holds(target, origin) {
                        Stand::AtTarget
                    } else {
                        Stand::Neither
                    }
                }
                Item::File {
                    path,
                    before,
                    after,
                } => {
                    let (origin, target) = match dir {
                        Dir::Forward => (before, after),
                        Dir::Back => (after, before),
                    };
                    let now = store::hash_file(&self.file_path(path))?;
                    if &now == origin {
                        Stand::AtOrigin
                    } else if &now == target {
                        Stand::AtTarget
                    } else {
                        Stand::Neither
                    }
                }
            };
            out.push(stand);
        }
        Ok(out)
    }

    // -- writing ------------------------------------------------------------------------------

    /// Write `items` (all at their origin) to their target side.
    fn write(&mut self, conn: &mut Conn, items: &[&Item], dir: Dir) -> HResult<()> {
        self.check_write()?;
        // Deletes and inserts batch per table; updates and files go one by one.
        let mut deletes: HashMap<String, Vec<Row>> = HashMap::new();
        let mut inserts: HashMap<String, Vec<Row>> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for item in items {
            match item {
                Item::Row {
                    table,
                    before,
                    after,
                } => {
                    let (origin, target) = match dir {
                        Dir::Forward => (before, after),
                        Dir::Back => (after, before),
                    };
                    if !order.contains(table) {
                        order.push(table.clone());
                    }
                    match (origin, target) {
                        (Some(o), None) => {
                            deletes.entry(table.clone()).or_default().push(o.clone())
                        }
                        (None, Some(t)) => {
                            inserts.entry(table.clone()).or_default().push(t.clone())
                        }
                        (Some(o), Some(t)) => self.update_row(conn, table, o, t)?,
                        (None, None) => {}
                    }
                }
                Item::File {
                    path,
                    before,
                    after,
                } => {
                    let target = match dir {
                        Dir::Forward => after,
                        Dir::Back => before,
                    };
                    let file = self.file_path(path);
                    match target {
                        Some(hash) => store::replace_file(&file, &self.store.get(hash)?)?,
                        None => store::remove_file(&file)?,
                    }
                }
            }
        }
        for table in &order {
            if let Some(rows) = deletes.get(table) {
                self.delete_rows(conn, table, rows)?;
            }
            if let Some(rows) = inserts.get(table) {
                self.insert_rows(conn, table, rows)?;
            }
        }
        Ok(())
    }

    fn delete_rows(&mut self, conn: &mut Conn, table: &str, rows: &[Row]) -> HResult<()> {
        self.check_write()?;
        let pk = self.key_columns(conn, table)?;
        let t = format!("{}.{}", q(&self.world), q(table));
        if pk.is_empty() {
            for row in rows {
                let cond: Vec<String> =
                    row.iter().map(|(c, _)| format!("{} <=> ?", q(c))).collect();
                let params: Vec<Value> = row.iter().map(|(_, v)| v.clone()).collect();
                conn.exec_drop(
                    format!("DELETE FROM {t} WHERE {} LIMIT 1", cond.join(" AND ")),
                    Params::Positional(params),
                )?;
            }
            return Ok(());
        }
        let cols = pk.iter().map(|c| q(c)).collect::<Vec<_>>().join(", ");
        let one = format!("({})", vec!["?"; pk.len()].join(", "));
        for chunk in rows.chunks(CHUNK) {
            let list = vec![one.as_str(); chunk.len()].join(", ");
            let params: Vec<Value> = chunk
                .iter()
                .flat_map(|r| Self::key_of(&pk, r).into_iter().map(|(_, v)| v))
                .collect();
            conn.exec_drop(
                format!("DELETE FROM {t} WHERE ({cols}) IN ({list})"),
                Params::Positional(params),
            )?;
        }
        Ok(())
    }

    fn insert_rows(&mut self, conn: &mut Conn, table: &str, rows: &[Row]) -> HResult<()> {
        self.check_write()?;
        let t = format!("{}.{}", q(&self.world), q(table));
        // Rows are grouped by column list (normally all the same).
        let mut groups: Vec<(Vec<String>, Vec<&Row>)> = Vec::new();
        for row in rows {
            let cols: Vec<String> = row.iter().map(|(c, _)| c.clone()).collect();
            match groups.iter_mut().find(|(c, _)| *c == cols) {
                Some((_, list)) => list.push(row),
                None => groups.push((cols, vec![row])),
            }
        }
        for (cols, list) in groups {
            let names = cols.iter().map(|c| q(c)).collect::<Vec<_>>().join(", ");
            let one = format!("({})", vec!["?"; cols.len()].join(", "));
            // Keep under the prepared statement's 65,535 placeholders.
            let per = (60_000 / cols.len().max(1)).clamp(1, CHUNK);
            for chunk in list.chunks(per) {
                let values = vec![one.as_str(); chunk.len()].join(", ");
                let params: Vec<Value> = chunk
                    .iter()
                    .flat_map(|r| r.iter().map(|(_, v)| v.clone()))
                    .collect();
                conn.exec_drop(
                    format!("INSERT INTO {t} ({names}) VALUES {values}"),
                    Params::Positional(params),
                )?;
            }
        }
        Ok(())
    }

    fn update_row(&mut self, conn: &mut Conn, table: &str, from: &Row, to: &Row) -> HResult<()> {
        self.check_write()?;
        let pk = self.key_columns(conn, table)?;
        let t = format!("{}.{}", q(&self.world), q(table));
        let set: Vec<String> = to.iter().map(|(c, _)| format!("{} = ?", q(c))).collect();
        let key = Self::key_of(&pk, from);
        let cond: Vec<String> = key.iter().map(|(c, _)| format!("{} <=> ?", q(c))).collect();
        let params: Vec<Value> = to
            .iter()
            .map(|(_, v)| v.clone())
            .chain(key.iter().map(|(_, v)| v.clone()))
            .collect();
        conn.exec_drop(
            format!(
                "UPDATE {t} SET {} WHERE {} LIMIT 1",
                set.join(", "),
                cond.join(" AND ")
            ),
            Params::Positional(params),
        )?;
        Ok(())
    }

    // -- entries ------------------------------------------------------------------------------

    fn set_state(&self, conn: &mut Conn, id: u64, state: &str) -> HResult<()> {
        conn.exec_drop(
            format!(
                "UPDATE {} SET `state` = ?, `changed` = NOW(6) WHERE `id` = ?",
                self.et()
            ),
            (state, id),
        )?;
        Ok(())
    }

    fn set_note(&self, conn: &mut Conn, id: u64, note: &str) -> HResult<()> {
        conn.exec_drop(
            format!("UPDATE {} SET `note` = ? WHERE `id` = ?", self.et()),
            (note, id),
        )?;
        Ok(())
    }

    /// Record a new change and make it: the entry first (`applying`), then the writes, then
    /// `applied`. Every item must be at its "before" side (the edit just read it).
    pub fn record(
        &mut self,
        conn: &mut Conn,
        label: &str,
        note: Option<&str>,
        items: &[Item],
    ) -> HResult<u64> {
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
        conn.exec_drop(
            format!(
                "INSERT INTO {} (`created`, `changed`, `label`, `state`, `note`) \
                 VALUES (NOW(6), NOW(6), ?, 'applying', ?)",
                self.et()
            ),
            (label, note),
        )?;
        let id = conn.last_insert_id();
        self.insert_items(conn, id, items)?;
        let refs: Vec<&Item> = items.iter().collect();
        self.write(conn, &refs, Dir::Forward)?;
        self.set_state(conn, id, "applied")?;
        self.tidy(conn);
        Ok(id)
    }

    fn insert_items(&mut self, conn: &mut Conn, id: u64, items: &[Item]) -> HResult<()> {
        let mut rows: Vec<Value> = Vec::new();
        let mut count = 0;
        let sql_for = |n: usize, items: &str| {
            format!(
                "INSERT INTO {} \
                 (`entry_id`, `seq`, `kind`, `target`, `row_key`, `before_val`, `after_val`) \
                 VALUES {}",
                items,
                vec!["(?, ?, ?, ?, ?, ?, ?)"; n].join(", ")
            )
        };
        for (seq, item) in items.iter().enumerate() {
            let (kind, target, key) = self.item_key(conn, item)?;
            let (before, after) = match item {
                Item::Row { before, after, .. } => (
                    before.as_ref().map(row_to_json),
                    after.as_ref().map(row_to_json),
                ),
                Item::File { before, after, .. } => (before.clone(), after.clone()),
            };
            rows.extend([
                Value::from(id),
                Value::from(seq as u64),
                Value::from(kind),
                Value::from(target),
                Value::from(key),
                before.map_or(Value::NULL, Value::from),
                after.map_or(Value::NULL, Value::from),
            ]);
            count += 1;
            if count == 200 {
                conn.exec_drop(
                    sql_for(count, &self.it()),
                    Params::Positional(std::mem::take(&mut rows)),
                )?;
                count = 0;
            }
        }
        if count > 0 {
            conn.exec_drop(sql_for(count, &self.it()), Params::Positional(rows))?;
        }
        Ok(())
    }

    fn load_items(&self, conn: &mut Conn, id: u64) -> HResult<Vec<Item>> {
        let rows: Vec<(String, String, Option<String>, Option<String>)> = conn.exec(
            format!(
                "SELECT `kind`, `target`, `before_val`, `after_val` FROM {} \
                 WHERE `entry_id` = ? ORDER BY `seq`",
                self.it()
            ),
            (id,),
        )?;
        rows.into_iter()
            .map(|(kind, target, before, after)| {
                Ok(if kind == "file" {
                    Item::File {
                        path: target,
                        before,
                        after,
                    }
                } else {
                    Item::Row {
                        table: target,
                        before: before.as_deref().map(row_from_json).transpose()?,
                        after: after.as_deref().map(row_from_json).transpose()?,
                    }
                })
            })
            .collect()
    }

    pub fn entry_state(&self, conn: &mut Conn, id: u64) -> HResult<(String, String)> {
        let row: Option<(String, String)> = conn.exec_first(
            format!("SELECT `state`, `label` FROM {} WHERE `id` = ?", self.et()),
            (id,),
        )?;
        row.ok_or_else(|| HistoryError::Other(format!("no change #{id}")))
    }

    /// The other entries that changed the same rows or files as `items[i]` for each `i` in
    /// `which`, newest first.
    fn blockers(
        &mut self,
        conn: &mut Conn,
        id: u64,
        items: &[Item],
        which: &[usize],
    ) -> HResult<Vec<(u64, String)>> {
        let mut found: HashMap<u64, String> = HashMap::new();
        for &i in which.iter().take(200) {
            let (_, target, key) = self.item_key(conn, &items[i])?;
            let rows: Vec<(u64, String)> = conn.exec(
                format!(
                    "SELECT DISTINCT e.`id`, e.`label` FROM {it} i \
                     JOIN {et} e ON e.`id` = i.`entry_id` \
                     WHERE i.`target` = ? AND i.`row_key` = ? AND e.`id` > ? \
                       AND e.`state` = 'applied'",
                    it = self.it(),
                    et = self.et()
                ),
                (target, key, id),
            )?;
            found.extend(rows);
        }
        let mut out: Vec<(u64, String)> = found.into_iter().collect();
        out.sort_by(|a, b| b.0.cmp(&a.0));
        Ok(out)
    }

    /// Undo or redo one entry.
    fn turn(&mut self, conn: &mut Conn, id: u64, dir: Dir) -> HResult<String> {
        let (state, label) = self.entry_state(conn, id)?;
        let (from, during, to) = match dir {
            Dir::Back => ("applied", "undoing", "undone"),
            Dir::Forward => ("undone", "redoing", "applied"),
        };
        if state != from {
            return Err(HistoryError::Other(format!(
                "change #{id} is {state}, so it can't be {}",
                if dir == Dir::Back { "undone" } else { "redone" }
            )));
        }
        let items = self.load_items(conn, id)?;
        let stands = self.stands(conn, &items, dir)?;
        let off: Vec<usize> = stands
            .iter()
            .enumerate()
            .filter(|(_, s)| **s != Stand::AtOrigin)
            .map(|(i, _)| i)
            .collect();
        if !off.is_empty() {
            let blockers = self.blockers(conn, id, &items, &off)?;
            return Err(HistoryError::Conflict {
                blockers,
                items: off.len(),
            });
        }
        self.set_state(conn, id, during)?;
        let refs: Vec<&Item> = items.iter().collect();
        self.write(conn, &refs, dir)?;
        self.set_state(conn, id, to)?;
        self.tidy(conn);
        Ok(label)
    }

    /// The rows an entry changes: (table, key json) for each row item, in order.
    pub fn entry_rows(&self, conn: &mut Conn, id: u64) -> HResult<Vec<(String, String)>> {
        Ok(conn.exec(
            format!(
                "SELECT `target`, `row_key` FROM {} WHERE `entry_id` = ? AND `kind` = 'row' \
                 ORDER BY `seq`",
                self.it()
            ),
            (id,),
        )?)
    }

    /// The file paths an entry changed.
    pub fn entry_files(&self, conn: &mut Conn, id: u64) -> HResult<Vec<String>> {
        Ok(conn.exec(
            format!(
                "SELECT `target` FROM {} WHERE `entry_id` = ? AND `kind` = 'file' ORDER BY `seq`",
                self.it()
            ),
            (id,),
        )?)
    }

    pub fn undo(&mut self, conn: &mut Conn, id: u64) -> HResult<String> {
        self.turn(conn, id, Dir::Back)
    }

    pub fn redo(&mut self, conn: &mut Conn, id: u64) -> HResult<String> {
        self.turn(conn, id, Dir::Forward)
    }

    /// The change Ctrl+Z undoes: the applied one changed last.
    pub fn latest_applied(&self, conn: &mut Conn) -> HResult<Option<u64>> {
        Ok(conn.query_first(format!(
            "SELECT `id` FROM {} WHERE `state` = 'applied' \
             ORDER BY `changed` DESC, `id` DESC LIMIT 1",
            self.et()
        ))?)
    }

    /// The change Ctrl+Shift+Z redoes: the one undone last, as long as no new change was made
    /// since (a new change ends the redo run, as in any editor; History can still redo it).
    pub fn latest_redoable(&self, conn: &mut Conn) -> HResult<Option<u64>> {
        Ok(conn.query_first(format!(
            "SELECT `id` FROM {et} WHERE `state` = 'undone' \
               AND `changed` > (SELECT MAX(`created`) FROM {et}) \
             ORDER BY `changed` DESC, `id` DESC LIMIT 1",
            et = self.et()
        ))?)
    }

    /// Finish any change a crash or a lost connection left half done. Returns what was done, to
    /// tell the user.
    pub fn recover(&mut self, conn: &mut Conn) -> HResult<Vec<String>> {
        let pending: Vec<(u64, String, String)> = conn.query(format!(
            "SELECT `id`, `state`, `label` FROM {} \
             WHERE `state` IN ('applying', 'undoing', 'redoing') ORDER BY `id`",
            self.et()
        ))?;
        let mut said = Vec::new();
        for (id, state, label) in pending {
            let (dir, done) = match state.as_str() {
                "undoing" => (Dir::Back, "undone"),
                _ => (Dir::Forward, "applied"),
            };
            let items = self.load_items(conn, id)?;
            // A table without a primary key can't tell one copy of a row from another, so its
            // half-done state can't be read back safely: leave it for the user.
            let mut no_key = Vec::new();
            for item in &items {
                if let Item::Row { table, .. } = item {
                    if self.key_columns(conn, table)?.is_empty() && !no_key.contains(table) {
                        no_key.push(table.clone());
                    }
                }
            }
            if !no_key.is_empty() {
                self.set_state(conn, id, "broken")?;
                let note = format!(
                    "Interrupted, and couldn't be checked: {} has no primary key. Check it by hand.",
                    no_key.join(", ")
                );
                self.set_note(conn, id, &note)?;
                said.push(format!("#{id} {label}: {note}"));
                continue;
            }
            let stands = self.stands(conn, &items, dir)?;
            if stands.contains(&Stand::Neither) {
                self.set_state(conn, id, "broken")?;
                let note = "Interrupted, and some rows or files changed since, so it was left \
                            as it is. Check it by hand.";
                self.set_note(conn, id, note)?;
                said.push(format!("#{id} {label}: {note}"));
                continue;
            }
            let todo: Vec<&Item> = items
                .iter()
                .zip(&stands)
                .filter(|(_, s)| **s == Stand::AtOrigin)
                .map(|(i, _)| i)
                .collect();
            self.write(conn, &todo, dir)?;
            self.set_state(conn, id, done)?;
            said.push(format!(
                "#{id} {label} was interrupted; it has now been {done} ({} of {} items written).",
                todo.len(),
                items.len()
            ));
        }
        self.tidy(conn);
        Ok(said)
    }

    /// Start over: let go of every entry of the sandbox's history, the base too. Only for a
    /// rebuild from the real data (what the entries changed is still in the sandbox until
    /// then). Publish's history is another table and stays.
    pub fn forget(&mut self, conn: &mut Conn) -> HResult<()> {
        if !matches!(self.guard, Guard::Sandbox) {
            return Err(HistoryError::Other("only the sandbox's history can be cleared".into()));
        }
        conn.query_drop(format!("DELETE FROM {}", self.it()))?;
        conn.query_drop(format!("DELETE FROM {}", self.et()))?;
        Ok(())
    }

    /// After the sandbox is rebuilt from the real data: make every applied change again, in
    /// order. A change that no longer fits (the real data changed under it) is marked undone with
    /// a note, so it can be redone from History if it fits later. Returns how many were made and
    /// the labels of the skipped ones.
    pub fn replay(&mut self, conn: &mut Conn) -> HResult<(usize, Vec<String>)> {
        let entries: Vec<(u64, String, String)> = conn.query(format!(
            "SELECT `id`, `label`, `state` FROM {} WHERE `state` IN ('base', 'applied') \
             ORDER BY `id`",
            self.et()
        ))?;
        let mut made = 0;
        let mut skipped = Vec::new();
        for (id, label, state) in entries {
            if state == BASE {
                // The earlier changes, row by row: one that no longer fits is left out alone.
                let off = self.replay_base(conn, id)?;
                if off > 0 {
                    skipped.push(format!("{off} of the earlier changes"));
                }
                continue;
            }
            let items = self.load_items(conn, id)?;
            let stands = self.stands(conn, &items, Dir::Forward)?;
            if stands.iter().all(|s| *s == Stand::AtTarget) {
                made += 1;
                continue;
            }
            if stands.iter().any(|s| *s == Stand::Neither) || !stands.contains(&Stand::AtOrigin) {
                self.set_state(conn, id, "undone")?;
                self.set_note(
                    conn,
                    id,
                    "Skipped when the sandbox was rebuilt: the real data had changed under it. \
                     Redo it from History if it still fits.",
                )?;
                skipped.push(format!("#{id} {label}"));
                continue;
            }
            let todo: Vec<&Item> = items
                .iter()
                .zip(&stands)
                .filter(|(_, s)| **s == Stand::AtOrigin)
                .map(|(i, _)| i)
                .collect();
            if todo.iter().any(|i| !self.can_make(i)) {
                self.set_state(conn, id, "undone")?;
                self.set_note(
                    conn,
                    id,
                    "Skipped when the sandbox was rebuilt: the files it wrote weren't kept any \
                     more (the sandbox folder they were stored in is gone).",
                )?;
                skipped.push(format!("#{id} {label} (its files are gone)"));
                continue;
            }
            self.write(conn, &todo, Dir::Forward)?;
            made += 1;
        }
        Ok((made, skipped))
    }

    /// Whether an item can be made forward again: a file needs its new contents in the store.
    fn can_make(&self, item: &Item) -> bool {
        match item {
            Item::File { after: Some(hash), .. } => self.store.has(hash),
            _ => true,
        }
    }

    /// Make the base's rows again after a rebuild, each on its own. Rows it only keeps for
    /// Publish (changed, then put back) are skipped. Returns how many no longer fit.
    fn replay_base(&mut self, conn: &mut Conn, id: u64) -> HResult<usize> {
        let items: Vec<Item> = self
            .load_items(conn, id)?
            .into_iter()
            .filter(|i| match i {
                Item::Row { before, after, .. } => match (before, after) {
                    (Some(b), Some(a)) => !same_row(b, a),
                    (None, None) => false,
                    _ => true,
                },
                Item::File { before, after, .. } => before != after,
            })
            .collect();
        let stands = self.stands(conn, &items, Dir::Forward)?;
        // A file whose stored contents are gone can't be made again: left out alone, as a
        // row that no longer fits is.
        let (todo, lost): (Vec<&Item>, Vec<&Item>) = items
            .iter()
            .zip(&stands)
            .filter(|(_, s)| **s == Stand::AtOrigin)
            .map(|(i, _)| i)
            .partition(|i| self.can_make(i));
        self.write(conn, &todo, Dir::Forward)?;
        Ok(stands.iter().filter(|s| **s == Stand::Neither).count() + lost.len())
    }

    /// Keep the history to [`KEEP`] entries, after each change (failing quietly: the change
    /// itself is made, and the next one tries again).
    fn tidy(&mut self, conn: &mut Conn) {
        let done = match self.guard {
            Guard::Sandbox => self.fold_old(conn),
            Guard::Publish(_) => self.let_go_old(conn),
        };
        if let Err(e) = done {
            let _ = conn.query_drop("ROLLBACK");
            eprintln!("forge: trimming the history: {e}");
        }
    }

    /// Whether an entry is half written (then nothing is trimmed: recovery needs them all).
    fn busy(&self, conn: &mut Conn) -> HResult<bool> {
        let any: Option<u64> = conn.query_first(format!(
            "SELECT `id` FROM {} WHERE `state` IN ('applying', 'undoing', 'redoing') LIMIT 1",
            self.et()
        ))?;
        Ok(any.is_some())
    }

    /// Sandbox: fold the entries past the newest [`KEEP`] into the base, oldest first. A
    /// broken entry stays for the user.
    fn fold_old(&mut self, conn: &mut Conn) -> HResult<()> {
        if self.busy(conn)? {
            return Ok(());
        }
        let all: Vec<(u64, String)> = conn.query(format!(
            "SELECT `id`, `state` FROM {} WHERE `state` IN ('applied', 'undone') \
             ORDER BY `id` DESC",
            self.et()
        ))?;
        let old: Vec<(u64, String)> = all.into_iter().skip(self.keep).rev().collect();
        if old.is_empty() {
            return Ok(());
        }
        let mut base: Option<u64> = conn.query_first(format!(
            "SELECT `id` FROM {} WHERE `state` = '{BASE}' ORDER BY `id` LIMIT 1",
            self.et()
        ))?;
        for (id, state) in old {
            conn.query_drop("START TRANSACTION")?;
            self.fold(conn, &mut base, id, state == "applied")?;
            conn.query_drop("COMMIT")?;
        }
        Ok(())
    }

    /// Fold one entry into the base. Per row the base keeps the first "before" (what the
    /// sandbox was cloned with) and the "after" of the last applied change (an undone one
    /// changes nothing, but its row stays in, so Publish still compares it).
    fn fold(&mut self, conn: &mut Conn, base: &mut Option<u64>, id: u64, applied: bool) -> HResult<()> {
        let (et, it) = (self.et(), self.it());
        let Some(b) = *base else {
            // The first: it becomes the base (oldest, so it stays first in every replay).
            if !applied {
                conn.exec_drop(
                    format!("UPDATE {it} SET `after_val` = `before_val` WHERE `entry_id` = ?"),
                    (id,),
                )?;
            }
            conn.exec_drop(
                format!(
                    "UPDATE {et} SET `state` = '{BASE}', `label` = ?, `note` = NULL \
                     WHERE `id` = ?"
                ),
                (BASE_LABEL, id),
            )?;
            *base = Some(id);
            return Ok(());
        };
        type ItemRow = (String, String, String, Option<String>, Option<String>);
        let items: Vec<ItemRow> = conn.exec(
            format!(
                "SELECT `kind`, `target`, `row_key`, `before_val`, `after_val` FROM {it} \
                 WHERE `entry_id` = ? ORDER BY `seq`"
            ),
            (id,),
        )?;
        // The base's items for the same rows and files: (target, key) → seq.
        let mut have: HashMap<(String, String), u64> = HashMap::new();
        let mut by_target: HashMap<&str, Vec<&str>> = HashMap::new();
        for (_, target, key, _, _) in &items {
            by_target.entry(target).or_default().push(key);
        }
        for (target, keys) in by_target {
            for chunk in keys.chunks(CHUNK) {
                let mut params: Vec<Value> = vec![Value::from(b), Value::from(target)];
                params.extend(chunk.iter().map(|k| Value::from(*k)));
                let found: Vec<(String, u64)> = conn.exec(
                    format!(
                        "SELECT `row_key`, `seq` FROM {it} WHERE `entry_id` = ? AND `target` = ? \
                         AND `row_key` IN ({})",
                        vec!["?"; chunk.len()].join(", ")
                    ),
                    Params::Positional(params),
                )?;
                for (k, seq) in found {
                    have.insert((target.to_string(), k), seq);
                }
            }
        }
        let mut next: u64 = conn
            .exec_first(
                format!("SELECT COALESCE(MAX(`seq`) + 1, 0) FROM {it} WHERE `entry_id` = ?"),
                (b,),
            )?
            .unwrap_or(0);
        // New rows go in; rows the base has take this entry's "after" if it's applied.
        let mut rows: Vec<Value> = Vec::new();
        let mut count = 0;
        let sql = |n: usize| {
            format!(
                "INSERT INTO {it} \
                 (`entry_id`, `seq`, `kind`, `target`, `row_key`, `before_val`, `after_val`) \
                 VALUES {} ON DUPLICATE KEY UPDATE `after_val` = VALUES(`after_val`)",
                vec!["(?, ?, ?, ?, ?, ?, ?)"; n].join(", ")
            )
        };
        for (kind, target, key, before, after) in items {
            let (seq, before, after) = match have.get(&(target.clone(), key.clone())) {
                Some(_) if !applied => continue,
                Some(seq) => (*seq, None, after),
                None => {
                    let seq = next;
                    next += 1;
                    have.insert((target.clone(), key.clone()), seq);
                    let after = if applied { after } else { before.clone() };
                    (seq, before, after)
                }
            };
            rows.extend([
                Value::from(b),
                Value::from(seq),
                Value::from(kind),
                Value::from(target),
                Value::from(key),
                before.map_or(Value::NULL, Value::from),
                after.map_or(Value::NULL, Value::from),
            ]);
            count += 1;
            if count == 200 {
                conn.exec_drop(sql(count), Params::Positional(std::mem::take(&mut rows)))?;
                count = 0;
            }
        }
        if count > 0 {
            conn.exec_drop(sql(count), Params::Positional(rows))?;
        }
        conn.exec_drop(format!("DELETE FROM {it} WHERE `entry_id` = ?"), (id,))?;
        conn.exec_drop(format!("DELETE FROM {et} WHERE `id` = ?"), (id,))?;
        Ok(())
    }

    /// Publish: let go of unpublished entries and of the publishes past the newest [`KEEP`],
    /// keeping what each of their rows was last seen as on the real server.
    fn let_go_old(&mut self, conn: &mut Conn) -> HResult<()> {
        if self.busy(conn)? {
            return Ok(());
        }
        let all: Vec<(u64, String)> = conn.query(format!(
            "SELECT `id`, `state` FROM {} WHERE `state` IN ('applied', 'undone') \
             ORDER BY `id` DESC",
            self.et()
        ))?;
        let mut kept = 0;
        let mut gone = Vec::new();
        for (id, state) in all {
            if state == "applied" && kept < self.keep {
                kept += 1;
            } else {
                gone.push(id);
            }
        }
        let (et, it, m) = (self.et(), self.it(), q(&self.meta));
        for id in gone {
            conn.query_drop("START TRANSACTION")?;
            conn.exec_drop(
                format!(
                    "INSERT INTO {m}.`publish_seen` (`key_hash`, `target`, `row_key`, `seen`, `changed`) \
                     SELECT SHA2(CONCAT(i.`target`, CHAR(0), i.`row_key`), 256), i.`target`, \
                            i.`row_key`, IF(e.`state` = 'applied', i.`after_val`, i.`before_val`), \
                            e.`changed` \
                     FROM {it} i JOIN {et} e ON e.`id` = i.`entry_id` \
                     WHERE i.`entry_id` = ? AND (i.`kind` = 'row' OR i.`target` LIKE 'client/Data/%' \
                            OR i.`target` LIKE 'server/data/%') ORDER BY i.`seq` \
                     ON DUPLICATE KEY UPDATE \
                       `seen` = IF(VALUES(`changed`) >= {m}.`publish_seen`.`changed`, \
                                   VALUES(`seen`), {m}.`publish_seen`.`seen`), \
                       `changed` = GREATEST({m}.`publish_seen`.`changed`, VALUES(`changed`))"
                ),
                (id,),
            )?;
            conn.exec_drop(format!("DELETE FROM {it} WHERE `entry_id` = ?"), (id,))?;
            conn.exec_drop(format!("DELETE FROM {et} WHERE `id` = ?"), (id,))?;
            conn.query_drop("COMMIT")?;
        }
        Ok(())
    }

    /// The newest entries, for the History window (the base isn't one).
    pub fn list(&self, conn: &mut Conn, limit: usize) -> HResult<Vec<EntrySummary>> {
        let (et, it) = (self.et(), self.it());
        let rows: Vec<(u64, String, String, String, Option<String>)> = conn.query(format!(
            "SELECT `id`, DATE_FORMAT(`created`, '%Y-%m-%d %H:%i:%s'), `label`, `state`, `note` \
             FROM {et} WHERE `state` <> '{BASE}' ORDER BY `id` DESC LIMIT {limit}"
        ))?;
        let Some(min) = rows.iter().map(|r| r.0).min() else {
            return Ok(Vec::new());
        };
        let counts: Vec<(u64, String, u64, u64, u64)> = conn.exec(
            format!(
                "SELECT `entry_id`, `target`, \
                        CAST(SUM(`before_val` IS NULL) AS UNSIGNED), \
                        CAST(SUM(`before_val` IS NOT NULL AND `after_val` IS NOT NULL) AS UNSIGNED), \
                        CAST(SUM(`after_val` IS NULL) AS UNSIGNED) \
                 FROM {it} WHERE `entry_id` >= ? \
                   AND `entry_id` NOT IN (SELECT `id` FROM {et} WHERE `state` = '{BASE}') \
                 GROUP BY `entry_id`, `target` ORDER BY `entry_id`, `target`"
            ),
            (min,),
        )?;
        let mut by_entry: HashMap<u64, Vec<(String, u64, u64, u64)>> = HashMap::new();
        for (id, target, ins, upd, del) in counts {
            by_entry
                .entry(id)
                .or_default()
                .push((target, ins, upd, del));
        }
        Ok(rows
            .into_iter()
            .map(|(id, created, label, state, note)| EntrySummary {
                id,
                created,
                label,
                state,
                note,
                targets: by_entry.remove(&id).unwrap_or_default(),
            })
            .collect())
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
    fn rows_round_trip() {
        let row: Row = vec![
            ("guid".into(), Value::UInt(79_001)),
            ("position_x".into(), Value::Float(-8913.23)),
            (
                "name".into(),
                Value::Bytes("Ma'ruk Wyrmscale".as_bytes().to_vec()),
            ),
        ];
        assert_eq!(row_from_json(&row_to_json(&row)).unwrap(), row);
    }

    #[test]
    fn only_forge_databases_are_written() {
        assert!(assert_forge_db("forge_world").is_ok());
        assert!(assert_forge_db("mangos").is_err());
        assert!(assert_forge_db("forge_").is_err());
        assert!(assert_forge_db("forge_x`; DROP").is_err());
    }
}

/// Tests against a real MySQL/MariaDB, run only when `FORGE_TEST_DB` is set to forge's login, as
/// `user:password@host:port` (e.g. `forge:forge@127.0.0.1:3306`). They create and drop their own
/// `forge_test_…` databases.
#[cfg(test)]
pub(crate) mod db_tests {
    use super::*;
    use mysql::OptsBuilder;

    pub(crate) fn connect() -> Option<Conn> {
        let spec = std::env::var("FORGE_TEST_DB").ok()?;
        let (login, addr) = spec.split_once('@')?;
        let (user, pass) = login.split_once(':').unwrap_or((login, ""));
        let (host, port) = addr.split_once(':').unwrap_or((addr, "3306"));
        let opts = OptsBuilder::new()
            .ip_or_hostname(Some(host))
            .tcp_port(port.parse().ok()?)
            .user(Some(user))
            .pass(Some(pass));
        Some(Conn::new(opts).expect("FORGE_TEST_DB is set but the connection failed"))
    }

    fn setup(conn: &mut Conn, tag: &str) -> (String, String, PathBuf) {
        let world = format!("forge_test_{tag}_w");
        let meta = format!("forge_test_{tag}_m");
        for db in [&world, &meta] {
            conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db)))
                .unwrap();
        }
        conn.query_drop(format!("CREATE DATABASE {}", q(&world)))
            .unwrap();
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
        History::ensure_schema(conn, &meta).unwrap();
        let root = crate::store::tests::temp_dir(tag);
        (world, meta, root)
    }

    fn teardown(conn: &mut Conn, world: &str, meta: &str, root: &Path) {
        for db in [world, meta] {
            conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db)))
                .unwrap();
        }
        let _ = std::fs::remove_dir_all(root);
    }

    fn all(conn: &mut Conn, world: &str) -> Vec<Row> {
        read_rows(
            conn,
            &format!("SELECT * FROM {}.`creature` ORDER BY `guid`", q(world)),
            vec![],
        )
        .unwrap()
    }

    fn delete_items(conn: &mut Conn, world: &str, guids: &[u32]) -> Vec<Item> {
        let list = guids
            .iter()
            .map(|g| g.to_string())
            .collect::<Vec<_>>()
            .join(",");
        read_rows(
            conn,
            &format!(
                "SELECT * FROM {}.`creature` WHERE `guid` IN ({list})",
                q(world)
            ),
            vec![],
        )
        .unwrap()
        .into_iter()
        .map(|r| Item::Row {
            table: "creature".into(),
            before: Some(r),
            after: None,
        })
        .collect()
    }

    #[test]
    fn delete_undo_redo_restores_rows_exactly() {
        let Some(mut conn) = connect() else { return };
        let (world, meta, root) = setup(&mut conn, "undo");
        let original = all(&mut conn, &world);
        let mut h = History::new(&meta, &world, &root).unwrap();

        let items = delete_items(&mut conn, &world, &[1, 3]);
        let id = h.record(&mut conn, "delete two", None, &items).unwrap();
        assert_eq!(all(&mut conn, &world).len(), 1);

        h.undo(&mut conn, id).unwrap();
        assert_eq!(
            all(&mut conn, &world),
            original,
            "undo restores every value exactly"
        );

        h.redo(&mut conn, id).unwrap();
        assert_eq!(all(&mut conn, &world).len(), 1);
        assert_eq!(h.latest_applied(&mut conn).unwrap(), Some(id));
        teardown(&mut conn, &world, &meta, &root);
    }

    #[test]
    fn undo_refuses_when_a_later_change_touched_the_row() {
        let Some(mut conn) = connect() else { return };
        let (world, meta, root) = setup(&mut conn, "conflict");
        let mut h = History::new(&meta, &world, &root).unwrap();

        // Change 1 edits guid 2's comment; change 2 deletes guid 2.
        let before = read_rows(
            &mut conn,
            &format!("SELECT * FROM {}.`creature` WHERE `guid` = 2", q(&world)),
            vec![],
        )
        .unwrap()
        .remove(0);
        let mut after = before.clone();
        for (c, v) in after.iter_mut() {
            if c == "comment" {
                *v = Value::Bytes(b"edited".to_vec());
            }
        }
        let first = h
            .record(
                &mut conn,
                "edit",
                None,
                &[Item::Row {
                    table: "creature".into(),
                    before: Some(before),
                    after: Some(after),
                }],
            )
            .unwrap();
        let items = delete_items(&mut conn, &world, &[2]);
        let second = h.record(&mut conn, "delete", None, &items).unwrap();

        match h.undo(&mut conn, first) {
            Err(HistoryError::Conflict { blockers, .. }) => {
                assert_eq!(
                    blockers.iter().map(|b| b.0).collect::<Vec<_>>(),
                    vec![second]
                );
            }
            other => panic!("expected a conflict, got {other:?}"),
        }
        // Undoing the blocker first, then the edit, works.
        h.undo(&mut conn, second).unwrap();
        h.undo(&mut conn, first).unwrap();
        teardown(&mut conn, &world, &meta, &root);
    }

    #[test]
    fn an_interrupted_change_is_finished_on_recovery() {
        let Some(mut conn) = connect() else { return };
        let (world, meta, root) = setup(&mut conn, "recover");
        let mut h = History::new(&meta, &world, &root).unwrap();
        let items = delete_items(&mut conn, &world, &[1, 2, 3]);
        let id = h.record(&mut conn, "delete all", None, &items).unwrap();
        // Simulate a crash partway through an undo: one row back, state left at `undoing`.
        let refs: Vec<&Item> = items.iter().take(1).collect();
        h.write(&mut conn, &refs, Dir::Back).unwrap();
        h.set_state(&mut conn, id, "undoing").unwrap();

        let said = h.recover(&mut conn).unwrap();
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(all(&mut conn, &world).len(), 3);
        assert_eq!(h.entry_state(&mut conn, id).unwrap().0, "undone");
        teardown(&mut conn, &world, &meta, &root);
    }

    #[test]
    fn file_changes_undo_through_the_store() {
        let Some(mut conn) = connect() else { return };
        let (world, meta, root) = setup(&mut conn, "files");
        let mut h = History::new(&meta, &world, &root).unwrap();
        // A real file and its sandbox hard link.
        let real = root.join("real.dbc");
        std::fs::write(&real, b"original").unwrap();
        let link = root.join("server").join("data").join("real.dbc");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::fs::hard_link(&real, &link).unwrap();

        let before = h.store().put_file(&link).unwrap();
        let after = h.store().put(b"edited").ok();
        let id = h
            .record(
                &mut conn,
                "edit dbc",
                None,
                &[Item::File {
                    path: "server/data/real.dbc".into(),
                    before,
                    after,
                }],
            )
            .unwrap();
        assert_eq!(std::fs::read(&link).unwrap(), b"edited");
        assert_eq!(
            std::fs::read(&real).unwrap(),
            b"original",
            "the real file is untouched"
        );
        h.undo(&mut conn, id).unwrap();
        assert_eq!(std::fs::read(&link).unwrap(), b"original");
        teardown(&mut conn, &world, &meta, &root);
    }

    #[test]
    fn a_rebuild_without_the_store_skips_the_files_and_makes_the_rest() {
        let Some(mut conn) = connect() else { return };
        let (world, meta, root) = setup(&mut conn, "lost_store");
        let mut h = History::new(&meta, &world, &root).unwrap();
        let real = root.join("real.dbc");
        std::fs::write(&real, b"original").unwrap();
        let link = root.join("server").join("data").join("real.dbc");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::fs::hard_link(&real, &link).unwrap();
        let before = h.store().put_file(&link).unwrap();
        let after = h.store().put(b"edited").ok();
        let file = h
            .record(&mut conn, "edit dbc", None, &[Item::File { path: "server/data/real.dbc".into(), before, after }])
            .unwrap();
        let moved = set_x(&mut conn, &world, 1, 5.0);
        h.record(&mut conn, "move", None, &[moved]).unwrap();

        // The sandbox folder (its store too) is lost; a rebuild links the data afresh and
        // copies the world again.
        std::fs::remove_dir_all(root.join("store")).unwrap();
        std::fs::remove_file(&link).unwrap();
        std::fs::hard_link(&real, &link).unwrap();
        conn.query_drop(format!("UPDATE {}.`creature` SET `position_x` = -8913.23 WHERE `guid` = 1", q(&world))).unwrap();

        let (made, skipped) = h.replay(&mut conn).unwrap();
        assert_eq!(made, 1, "the row change is made again");
        assert_eq!(skipped.len(), 1, "{skipped:?}");
        assert_eq!(std::fs::read(&link).unwrap(), b"original");
        let state: String = conn
            .query_first(format!("SELECT `state` FROM {} WHERE `id` = {file}", h.et()))
            .unwrap()
            .unwrap();
        assert_eq!(state, "undone");
        let x: f32 = conn
            .query_first(format!("SELECT `position_x` FROM {}.`creature` WHERE `guid` = 1", q(&world)))
            .unwrap()
            .unwrap();
        assert_eq!(x, 5.0);
        teardown(&mut conn, &world, &meta, &root);
    }

    #[test]
    fn starting_over_leaves_nothing_to_make_again() {
        let Some(mut conn) = connect() else { return };
        let (world, meta, root) = setup(&mut conn, "start_over");
        let mut h = History::new(&meta, &world, &root).unwrap();
        let moved = set_x(&mut conn, &world, 1, 5.0);
        h.record(&mut conn, "move", None, &[moved]).unwrap();
        // A rebuild copies the real world again, then replays what the history holds.
        conn.query_drop(format!("UPDATE {}.`creature` SET `position_x` = -8913.23 WHERE `guid` = 1", q(&world))).unwrap();
        h.forget(&mut conn).unwrap();
        let (made, skipped) = h.replay(&mut conn).unwrap();
        assert_eq!((made, skipped.len()), (0, 0));
        let left: u64 = conn.query_first(format!("SELECT COUNT(*) FROM {}", h.et())).unwrap().unwrap();
        assert_eq!(left, 0);
        let x: f32 = conn
            .query_first(format!("SELECT `position_x` FROM {}.`creature` WHERE `guid` = 1", q(&world)))
            .unwrap()
            .unwrap();
        assert_eq!(x, -8913.23);
        // The next change is recorded as usual.
        let moved = set_x(&mut conn, &world, 1, 7.0);
        h.record(&mut conn, "move again", None, &[moved]).unwrap();
        teardown(&mut conn, &world, &meta, &root);
    }

    /// An item moving a creature's `position_x` to `x`.
    fn set_x(conn: &mut Conn, world: &str, guid: u32, x: f32) -> Item {
        let row = read_rows(
            conn,
            &format!("SELECT * FROM {}.`creature` WHERE `guid` = {guid}", q(world)),
            vec![],
        )
        .unwrap()
        .remove(0);
        let mut after = row.clone();
        for (c, v) in after.iter_mut() {
            if c == "position_x" {
                *v = Value::Float(x);
            }
        }
        Item::Row {
            table: "creature".into(),
            before: Some(row),
            after: Some(after),
        }
    }

    #[test]
    fn old_changes_fold_into_the_base_and_replay() {
        let Some(mut conn) = connect() else { return };
        let (world, meta, root) = setup(&mut conn, "fold");
        let w = q(&world);
        conn.query_drop(format!("CREATE TABLE {w}.`orig` LIKE {w}.`creature`"))
            .unwrap();
        conn.query_drop(format!("INSERT INTO {w}.`orig` SELECT * FROM {w}.`creature`"))
            .unwrap();
        let original = all(&mut conn, &world);
        let original_x1 = Some(row_to_json(&original[0]));
        let mut h = History::new(&meta, &world, &root).unwrap().keeping(2);

        let i = set_x(&mut conn, &world, 1, 1.0);
        let e1 = h.record(&mut conn, "one", None, &[i]).unwrap();
        let i = set_x(&mut conn, &world, 2, 2.0);
        let e2 = h.record(&mut conn, "two", None, &[i]).unwrap();
        h.undo(&mut conn, e2).unwrap();
        let i = set_x(&mut conn, &world, 1, 3.0);
        let e3 = h.record(&mut conn, "three", None, &[i]).unwrap();
        let items = delete_items(&mut conn, &world, &[3]);
        let e4 = h.record(&mut conn, "four", None, &items).unwrap();
        // Two kept; the first two folded (the undone one too), the base hidden.
        let ids: Vec<u64> = h.list(&mut conn, 50).unwrap().iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![e4, e3]);
        assert!(h.undo(&mut conn, e1).is_err(), "a folded change can't be undone");
        assert!(h.redo(&mut conn, e2).is_err());
        let i = set_x(&mut conn, &world, 1, 5.0);
        let e5 = h.record(&mut conn, "five", None, &[i]).unwrap();
        let ids: Vec<u64> = h.list(&mut conn, 50).unwrap().iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![e5, e4]);
        // The base: one row per key, first before and last applied after; guid 2 kept unchanged.
        let base: Vec<(String, Option<String>, Option<String>)> = conn
            .exec(
                format!(
                    "SELECT `row_key`, `before_val`, `after_val` FROM {}.`change_item` \
                     WHERE `entry_id` = ? ORDER BY `row_key`",
                    q(&meta)
                ),
                (e1,),
            )
            .unwrap();
        assert_eq!(base.len(), 2, "{base:?}");
        let x = |j: &Option<String>| {
            let r = row_from_json(j.as_deref().unwrap()).unwrap();
            r.into_iter().find(|(c, _)| c == "position_x").unwrap().1
        };
        assert_eq!(x(&base[0].2), Value::Float(3.0), "guid 1 ends at three's x");
        assert_eq!(x(&base[0].1), x(&original_x1), "guid 1 starts as cloned");
        assert_eq!(base[1].1, base[1].2, "the undone change leaves guid 2 as it was");

        // Rebuild: back to the clone, replay, and the same world comes out.
        let now = all(&mut conn, &world);
        assert_ne!(now, original);
        conn.query_drop(format!("DELETE FROM {w}.`creature`")).unwrap();
        conn.query_drop(format!("INSERT INTO {w}.`creature` SELECT * FROM {w}.`orig`"))
            .unwrap();
        let (made, skipped) = h.replay(&mut conn).unwrap();
        assert_eq!((made, skipped.len()), (2, 0), "{skipped:?}");
        assert_eq!(all(&mut conn, &world), now);
        // The kept ones still undo.
        h.undo(&mut conn, e5).unwrap();
        h.undo(&mut conn, e4).unwrap();
        assert_eq!(all(&mut conn, &world).len(), 3);
        teardown(&mut conn, &world, &meta, &root);
    }
}
