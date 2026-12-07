//! The changes folder: where forge works. A folder of small text files holding every change
//! ([`crate::changes::content`]), and with it the client's and the server's data folders.
//!
//! forge edits the world database directly, logged in as the server does (mangosd.conf's
//! login, unless forge.toml names another). The changes folder is the truth; the database and
//! the client tables are made to match it ([`crate::changes::history`]). forge keeps nothing of its
//! own in the database server.

use std::path::{Path, PathBuf};

use mysql::prelude::Queryable;
use mysql::Conn;

use crate::startup::config::DatabaseConfig;
use crate::client::tables::Client;

/// Where the folder's parts are, worked out on the app side from forge.toml.
#[derive(Clone, Debug, bevy::prelude::Resource)]
pub struct ChangesFolder {
    /// The changes folder: the content files.
    pub root: PathBuf,
    /// The client's `Data` folder.
    pub client_data: PathBuf,
    /// The server's data folder (`DataDir`), if found.
    pub server_data: Option<PathBuf>,
    /// The note of what forge last wrote to each world database ([`crate::changes::applied`]): a
    /// file beside forge.toml.
    pub applied: PathBuf,
    /// The server's characters database (only ever counted from: what a delete would leave
    /// characters holding).
    pub characters_db: String,
}

impl ChangesFolder {
    /// The client's files, for reading and writing its tables.
    pub fn client(&self) -> Client {
        Client::new(&self.client_data, self.server_data.as_deref())
    }
}

/// `p` with symlinks resolved as far as it exists (`/tmp` → `/private/tmp` on a Mac), the rest
/// appended as written.
fn resolve(p: &Path) -> PathBuf {
    let mut tail = Vec::new();
    let mut cur = p.to_path_buf();
    loop {
        if let Ok(c) = std::fs::canonicalize(&cur) {
            return tail.iter().rev().fold(c, |acc: PathBuf, part| acc.join(part));
        }
        match (cur.file_name().map(|n| n.to_os_string()), cur.parent()) {
            (Some(name), Some(parent)) => {
                tail.push(name);
                cur = parent.to_path_buf();
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// Is `inner` the same as, or inside, `outer`?
fn within(inner: &Path, outer: &Path) -> bool {
    resolve(inner).starts_with(resolve(outer))
}

/// The changes folder must be a place of its own: not the client's or the server's data (or
/// inside them), and a folder. Nothing is made.
pub fn place_ok(folder: &ChangesFolder) -> Result<(), String> {
    let root = &folder.root;
    let mut real = vec![folder.client_data.clone()];
    real.extend(folder.server_data.clone());
    for r in &real {
        if within(root, r) {
            return Err(format!("It can't be inside {}. Pick a folder of its own.", r.display()));
        }
    }
    if root.is_file() {
        return Err(format!("{} is a file, not a folder.", root.display()));
    }
    Ok(())
}

/// The changes folder, right and there (made when it isn't).
pub fn check_root(folder: &ChangesFolder) -> Result<(), String> {
    place_ok(folder).map_err(|e| format!("The changes folder: {e}"))?;
    std::fs::create_dir_all(&folder.root).map_err(|e| format!("forge can't make the changes folder {}: {e}", folder.root.display()))
}

/// Log in to the database server.
pub fn login(cfg: &DatabaseConfig) -> Result<Conn, String> {
    let opts = mysql::OptsBuilder::new()
        .ip_or_hostname(Some(cfg.host.clone()))
        .tcp_port(cfg.port)
        .user(Some(cfg.user.clone()))
        .pass(Some(cfg.password.clone()))
        .tcp_connect_timeout(Some(std::time::Duration::from_secs(5)));
    Conn::new(opts).map_err(|e| {
        let from = if cfg.use_server_conf { "the server's mangosd.conf" } else { "forge's own settings" };
        format!("can't log in as `{}` at {}:{} (the login in {from}): {e}", cfg.user, cfg.host, cfg.port)
    })
}

/// Whether the login may change rows of `db` (INSERT, UPDATE and DELETE on it).
pub fn can_write(conn: &mut Conn, db: &str) -> bool {
    let need = ["INSERT", "UPDATE", "DELETE"];
    let schema: Vec<(String, String)> = conn
        .query("SELECT `TABLE_SCHEMA`, `PRIVILEGE_TYPE` FROM information_schema.`SCHEMA_PRIVILEGES`")
        .unwrap_or_default();
    let global: Vec<String> =
        conn.query("SELECT `PRIVILEGE_TYPE` FROM information_schema.`USER_PRIVILEGES`").unwrap_or_default();
    // A grant on `a\_b` names the database `a_b`.
    let has = |p: &str| {
        global.iter().any(|g| g == p) || schema.iter().any(|(s, g)| g == p && s.replace("\\_", "_").replace("\\%", "%") == db)
    };
    need.iter().all(|p| has(p))
}

/// Why the login can't be used to edit the world database, as a sentence.
pub fn cant_write(cfg: &DatabaseConfig) -> String {
    format!(
        "The MySQL user `{}` may read `{}` but not change it: it needs INSERT, UPDATE and DELETE there. \
         Use the server's own login, or another that has them.",
        cfg.user, cfg.world_db
    )
}

/// Can forge work here: the login, the world database it may edit and the changes folder's
/// place (it is made only when forge starts working in it). `Ok` = how many
/// records the changes folder holds, as a sentence; `Err` = the first thing in the way, as a sentence
/// for the start menu.
pub fn check(cfg: &DatabaseConfig, folder: &ChangesFolder) -> Result<String, String> {
    place_ok(folder).map_err(|e| format!("The changes folder: {e}"))?;
    let mut conn = login(cfg).map_err(|e| format!("The database isn't reachable: {e}"))?;
    let tables: Option<u64> = conn
        .exec_first("SELECT COUNT(*) FROM information_schema.`TABLES` WHERE `TABLE_SCHEMA` = ? AND `TABLE_NAME` = 'creature_template'", (&cfg.world_db,))
        .map_err(|e| format!("The database: {e}"))?;
    if tables.unwrap_or(0) == 0 {
        return Err(format!("The MySQL user `{}` can't see a world database named `{}`.", cfg.user, cfg.world_db));
    }
    if !can_write(&mut conn, &cfg.world_db) {
        return Err(cant_write(cfg));
    }
    let files = count_files(&folder.root);
    Ok(match files {
        0 => "No changes yet".to_string(),
        1 => "1 changed record".to_string(),
        n => format!("{n} changed records"),
    })
}

/// How many record files the changes folder holds.
pub fn count_files(root: &Path) -> usize {
    fn walk(dir: &Path) -> usize {
        let Ok(list) = std::fs::read_dir(dir) else { return 0 };
        list.flatten()
            .map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    0
                } else if e.path().is_dir() {
                    walk(&e.path())
                } else {
                    usize::from(name.ends_with(".toml"))
                }
            })
            .sum()
    }
    walk(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_changes_folder_is_a_place_of_its_own() {
        let base = crate::testing::temp_dir("changes-root");
        let data = base.join("client").join("Data");
        std::fs::create_dir_all(&data).unwrap();
        let folder = |root: PathBuf| ChangesFolder {
            root,
            client_data: data.clone(),
            server_data: None,
            applied: base.join(crate::changes::applied::FILE_NAME),
            characters_db: "characters".into(),
        };
        assert!(check_root(&folder(data.join("content"))).is_err());
        assert!(check_root(&folder(data.clone())).is_err());
        assert!(!data.join("content").exists(), "nothing is made where it may not be");
        let own = base.join("content");
        assert!(check_root(&folder(own.clone())).is_ok());
        assert!(own.is_dir(), "made when it isn't there");
        std::fs::write(own.join("a.toml"), "").unwrap();
        std::fs::create_dir_all(own.join(".git")).unwrap();
        std::fs::write(own.join(".git").join("b.toml"), "").unwrap();
        assert_eq!(count_files(&own), 1);
        std::fs::remove_dir_all(&base).ok();
    }
}
