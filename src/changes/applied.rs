//! What forge last made of each row it changed, per world database: one file beside
//! `forge.toml` ([`FILE_NAME`]). It is how [`crate::changes::history`] tells a row forge wrote from one
//! changed outside forge, and how a record that left the changes folder (an older commit checked out)
//! is found and put back.
//!
//! The file belongs to this computer and this database, so it is not in the changes folder.
//! Losing it loses nothing that can't be asked again: rows that already match the folder are
//! fine, and one that doesn't is listed as changed outside forge.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value as J;

/// The file's name, beside `forge.toml`.
pub const FILE_NAME: &str = "forge-applied.json";

/// One row: its table (`dbc:<Name>` for a client table), its key and what forge made of it,
/// the last two as JSON text.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub table: String,
    pub key: String,
    pub state: String,
}

pub struct Applied {
    path: PathBuf,
    /// Which database these rows are in ("127.0.0.1:3306/mangos").
    world: String,
    /// Row (its key's hash) → what forge made of it. `None` until the file is read.
    rows: Option<BTreeMap<String, Line>>,
    /// The file's other databases, kept as they are.
    others: BTreeMap<String, J>,
}

fn bad(path: &Path, why: impl std::fmt::Display) -> String {
    format!(
        "{} can't be read ({why}). Remove it and connect again: forge then asks about any row that isn't what the changes folder says.",
        path.display()
    )
}

impl Applied {
    /// `path` is the file, `world` names the database the rows are in.
    pub fn new(path: &Path, world: &str) -> Self {
        Self { path: path.to_path_buf(), world: world.to_string(), rows: None, others: BTreeMap::new() }
    }

    /// A file of a test's own, in its temporary changes folder (where nothing reads it as a change).
    #[cfg(test)]
    pub fn beside(root: &Path) -> Self {
        Self::new(&root.join("applied.json"), "test")
    }

    #[cfg(test)]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read(&mut self) -> Result<(), String> {
        if self.rows.is_some() {
            return Ok(());
        }
        let mut rows = BTreeMap::new();
        let mut others = BTreeMap::new();
        if self.path.is_file() {
            let text = std::fs::read_to_string(&self.path).map_err(|e| bad(&self.path, e))?;
            let all: BTreeMap<String, J> = serde_json::from_str(&text).map_err(|e| bad(&self.path, e))?;
            for (world, lines) in all {
                if world != self.world {
                    others.insert(world, lines);
                    continue;
                }
                let J::Object(lines) = lines else { return Err(bad(&self.path, "not a list of rows")) };
                for (hash, line) in lines {
                    let table = line.get(0).and_then(J::as_str).ok_or_else(|| bad(&self.path, "a row has no table"))?;
                    let (Some(key), Some(state)) = (line.get(1), line.get(2)) else {
                        return Err(bad(&self.path, "a row is cut short"));
                    };
                    rows.insert(hash, Line { table: table.to_string(), key: key.to_string(), state: state.to_string() });
                }
            }
        }
        self.rows = Some(rows);
        self.others = others;
        Ok(())
    }

    /// Every row forge changed in this database.
    pub fn rows(&mut self) -> Result<&BTreeMap<String, Line>, String> {
        self.read()?;
        Ok(self.rows.as_ref().expect("just read"))
    }

    /// Note what forge made of some rows (`keep`) and forget others (`gone`), by key hash.
    pub fn put(&mut self, keep: Vec<(String, Line)>, gone: &[String]) -> Result<(), String> {
        self.read()?;
        let rows = self.rows.as_mut().expect("just read");
        let mut changed = false;
        for hash in gone {
            changed |= rows.remove(hash).is_some();
        }
        for (hash, line) in keep {
            if rows.get(&hash) != Some(&line) {
                rows.insert(hash, line);
                changed = true;
            }
        }
        if changed {
            self.save()?;
        }
        Ok(())
    }

    /// The file, a row a line. Keys and states are JSON already, so they go in as they are.
    fn save(&self) -> Result<(), String> {
        let rows = self.rows.as_ref().expect("read before it is saved");
        let mut worlds: BTreeMap<&str, String> = BTreeMap::new();
        for (world, lines) in &self.others {
            worlds.insert(world, lines.to_string());
        }
        if !rows.is_empty() {
            let lines: Vec<String> = rows
                .iter()
                .map(|(hash, l)| format!("{}: [{}, {}, {}]", J::from(hash.as_str()), J::from(l.table.as_str()), l.key, l.state))
                .collect();
            worlds.insert(&self.world, format!("{{\n{}\n}}", lines.join(",\n")));
        }
        let body: Vec<String> = worlds.iter().map(|(world, lines)| format!("{}: {lines}", J::from(*world))).collect();
        let text = format!("{{\n{}\n}}\n", body.join(",\n"));
        crate::changes::store::replace_file(&self.path, text.as_bytes()).map_err(|e| format!("{}: {e}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(table: &str, state: &str) -> Line {
        Line { table: table.into(), key: r#"[["entry",{"u":448}]]"#.into(), state: state.into() }
    }

    #[test]
    fn what_was_applied_is_kept_per_database() {
        let dir = crate::testing::temp_dir("applied");
        let path = dir.join(FILE_NAME);
        let mut a = Applied::new(&path, "127.0.0.1:3306/mangos");
        assert!(a.rows().unwrap().is_empty());
        assert!(!path.exists(), "nothing is written until there is something to keep");
        a.put(vec![("h1".into(), line("creature_template", r#"{"new":[]}"#)), ("h2".into(), line("dbc:Lock", r#"{"deleted":[]}"#))], &[]).unwrap();

        // Another database's rows live in the same file and are left alone.
        let mut b = Applied::new(&path, "127.0.0.1:3306/other");
        b.put(vec![("h1".into(), line("creature", r#"{"new":[]}"#))], &[]).unwrap();
        let mut a = Applied::new(&path, "127.0.0.1:3306/mangos");
        assert_eq!(a.rows().unwrap().len(), 2);
        assert_eq!(a.rows().unwrap()["h2"], line("dbc:Lock", r#"{"deleted":[]}"#));
        a.put(vec![], &["h1".into(), "h2".into()]).unwrap();
        assert!(Applied::new(&path, "127.0.0.1:3306/mangos").rows().unwrap().is_empty());
        assert_eq!(Applied::new(&path, "127.0.0.1:3306/other").rows().unwrap().len(), 1);

        // A file that isn't what forge wrote is said, never taken for "nothing applied".
        std::fs::write(&path, "{ not json").unwrap();
        assert!(Applied::new(&path, "127.0.0.1:3306/mangos").rows().is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
