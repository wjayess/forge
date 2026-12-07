//! How a change to a client table reaches the game, and how forge reads one as the game has it
//! now (the tables and their fields are [`crate::client::schemas`]'s).
//!
//! Both sides read these tables: the client (and benilla) only from its archives, VMaNGOS
//! from `<DataDir>/<build>/dbc/`.
//!
//! To forge a client table is rows like any other (`dbc:Faction`, keyed by its first field): a
//! change is kept in the changes folder as the row's changed fields, and [`Client::write`] puts the whole table where both sides read it:
//! - the server's copy, `<DataDir>/<build>/dbc/<file>` (when the server's data folder is known);
//! - the client's: forge's patch archive `Data/patch-F.MPQ`, rebuilt with every table it
//!   already held plus the changed ones (later in the chain than Blizzard's patches, so it wins).
//!
//! Both are made from the changes folder, so neither needs keeping: lose them and forge writes them
//! again from the rows.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::client::dbc_table::{DbcTable, Schema};
use crate::client::schemas::table_name;
use crate::changes::history::{Item, Row};
use crate::changes::store;

/// The server's dbc folder under its data folder (`<DataDir>/<build>/dbc`), when there is
/// one: `5875` (1.12.1) first, else the first build folder.
fn server_dbc(server_data: &Path) -> Option<PathBuf> {
    let has = |b: &str| server_data.join(b).join("dbc").is_dir();
    if has("5875") {
        return Some(server_data.join("5875").join("dbc"));
    }
    let mut builds: Vec<String> = std::fs::read_dir(server_data)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.chars().all(|c| c.is_ascii_digit()) && has(n))
        .collect();
    builds.sort();
    builds.first().map(|b| server_data.join(b).join("dbc"))
}

/// The client's tables as the game has them now, and the one way forge changes them: a table
/// is written whole into forge's own patch archive (`patch-F.MPQ`, after `patch-2` in the
/// chain, so it wins) and into the server's copy of it. Both are made from the rows
/// ([`crate::changes::history`]): lose them and the folder's files make them again.
#[derive(Clone, Debug)]
pub struct Client {
    /// The client's `Data` folder.
    data: PathBuf,
    /// The server's `dbc` folder, when its data folder is known and has one.
    server_dbc: Option<PathBuf>,
    /// Tests: the folder holds none of the game's own archives, so forge's patch is read
    /// alone and a table it lacks is an empty one.
    #[cfg(test)]
    alone: bool,
}

impl Client {
    pub fn new(client_data: &Path, server_data: Option<&Path>) -> Self {
        Self {
            data: client_data.to_path_buf(),
            server_dbc: server_data.and_then(server_dbc),
            #[cfg(test)]
            alone: false,
        }
    }

    #[cfg(test)]
    pub fn patch_alone(client_data: &Path, server_data: Option<&Path>) -> Self {
        Self { alone: true, ..Self::new(client_data, server_data) }
    }

    /// The client's archives, forge's patch included.
    pub fn chain(&self) -> Result<benilla_formats::Chain> {
        benilla_formats::Chain::open(&self.data).with_context(|| format!("opening {}", self.data.display()))
    }

    /// forge's patch archive.
    pub fn patch(&self) -> PathBuf {
        self.data.join(crate::client::mpq_write::PATCH_NAME)
    }

    /// A table as the game has it now.
    pub fn read(&self, schema: &Schema) -> Result<DbcTable> {
        #[cfg(test)]
        if self.alone {
            let empty = DbcTable { columns: schema.fields.iter().map(|(n, k)| (n.to_string(), *k)).collect(), rows: Vec::new(), strings: Vec::new() };
            return Ok(match benilla_formats::Chain::open(&self.patch()) {
                Ok(mut patch) => read(&mut patch, schema).unwrap_or(empty),
                Err(_) => empty,
            });
        }
        read(&mut self.chain()?, schema)
    }

    /// Put these tables in the game: the patch rebuilt with them (and whatever it already
    /// held), and each one's server copy.
    pub fn write(&self, changed: &[(&Schema, &DbcTable)]) -> Result<()> {
        if changed.is_empty() {
            return Ok(());
        }
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        // What the patch holds now, kept (a table changed before stays changed).
        let patch = self.patch();
        if patch.is_file() {
            let mut old = benilla_formats::Chain::open(&patch).with_context(|| format!("reading {}", patch.display()))?;
            if let Ok(list) = old.read_file("(listfile)") {
                for name in String::from_utf8_lossy(&list).lines() {
                    let name = name.trim();
                    if name.is_empty() {
                        continue;
                    }
                    if let Ok(bytes) = old.read_file(name) {
                        files.push((name.to_string(), bytes));
                    }
                }
            }
        }
        for (schema, table) in changed {
            let bytes = table.to_bytes();
            let name = schema.archive_path();
            files.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
            if let Some(dir) = &self.server_dbc {
                let path = dir.join(schema.file);
                store::replace_file(&path, &bytes).with_context(|| format!("writing {}", path.display()))?;
            }
            files.push((name, bytes));
        }
        store::replace_file(&patch, &crate::client::mpq_write::archive(&files)).with_context(|| {
            format!("writing {} (is the game running? It holds the client's archives open)", patch.display())
        })
    }
}

/// A table as these archives have it.
pub fn read(chain: &mut benilla_formats::Chain, schema: &Schema) -> Result<DbcTable> {
    let bytes = chain.read_file(&schema.archive_path()).with_context(|| format!("reading {}", schema.file))?;
    DbcTable::parse(schema, &bytes)
}

/// The items that put `rows` into a client table as it stands (`table`): a row it has is
/// changed, one it lacks is added. Nothing is taken out this way.
pub fn put_items(schema: &Schema, table: &DbcTable, rows: &[Row]) -> Vec<Item> {
    let name = table_name(schema);
    rows.iter()
        .filter_map(|row| {
            let before = table.find(crate::client::dbc_table::id_of(row)).cloned();
            if before.as_ref().is_some_and(|b| crate::changes::history::same_row(b, row)) {
                return None;
            }
            Some(Item { table: name.clone(), before, after: Some(row.clone()) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::schemas::{DISPLAY_EXTRA, DISPLAY_INFO};

    fn blank(schema: &Schema) -> DbcTable {
        DbcTable { columns: schema.fields.iter().map(|(n, k)| (n.to_string(), *k)).collect(), rows: Vec::new(), strings: Vec::new() }
    }

    /// A change becomes a server copy and a patch holding it; a second change keeps the first.
    #[test]
    fn a_change_writes_the_server_copy_and_the_patch() {
        let root = crate::testing::temp_dir("display-dbc");
        let data = root.join("client").join("Data");
        let server = root.join("server");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(server.join("5875").join("dbc")).unwrap();
        let client = Client::new(&data, Some(&server));

        let mut info = blank(&DISPLAY_INFO);
        info.put(info.blank(1));
        client.write(&[(&DISPLAY_INFO, &info)]).unwrap();
        assert_eq!(std::fs::read(server.join("5875").join("dbc").join("CreatureDisplayInfo.dbc")).unwrap(), info.to_bytes());

        let mut extra = blank(&DISPLAY_EXTRA);
        extra.put(extra.blank(7));
        client.write(&[(&DISPLAY_EXTRA, &extra)]).unwrap();
        // (The folder has none of the game's own archives, so the patch is read alone.)
        let mut patch = benilla_formats::Chain::open(&client.patch()).unwrap();
        assert_eq!(read(&mut patch, &DISPLAY_INFO).unwrap().rows, info.rows, "the first change is kept");
        assert_eq!(read(&mut patch, &DISPLAY_EXTRA).unwrap().rows, extra.rows);
        std::fs::remove_dir_all(&root).ok();
    }
}
