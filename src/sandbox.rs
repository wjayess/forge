//! The sandbox: what forge edits instead of the real server and client.
//!
//! - `forge_world`, a full copy of the server's world database (table by table: `CREATE TABLE …
//!   LIKE`, then `INSERT … SELECT`). forge reads and writes only this.
//! - A folder (`[sandbox] folder`, default `WoWServer/forge-sandbox`):
//!   - `client/Data/`: every file of the client's `Data` folder, hard-linked;
//!   - `server/data/`: every file of the server's data folder (dbc, maps, vmaps, mmaps),
//!     hard-linked;
//!   - `store/`: the history's file versions ([`crate::store`]).
//!
//! Hard links cost no space: the sandbox and the real folders share the same file data until forge
//! changes a file, and forge only ever replaces a file ([`crate::store::replace_file`]), never
//! writes into one. They only work within one drive, so the folder must be on the same drive as the
//! client and server folders.
//!
//! The real world database, client and server folders are only ever read.
//!
//! These functions run on the database thread ([`crate::db`] calls them), and on the start
//! screen's own ([`crate::setup`]): forge doesn't open the editor without a sandbox.

use std::path::{Path, PathBuf};

use mysql::prelude::Queryable;
use mysql::Conn;

use crate::config::DatabaseConfig;
use crate::history::{assert_forge_db, q, History};

/// The file that marks a folder as forge's sandbox; nothing is ever deleted from a folder without
/// it.
const MARKER: &str = ".forge-sandbox";

/// Where the sandbox's parts are, worked out on the app side from forge.toml.
#[derive(Clone, Debug, bevy::prelude::Resource)]
pub struct SandboxSetup {
    pub root: PathBuf,
    /// The real client `Data` folder.
    pub client_data: PathBuf,
    /// The real server data folder (`DataDir`), if found.
    pub server_data: Option<PathBuf>,
    pub world_db: String,
    pub meta_db: String,
    /// The test realm ([`crate::testrealm`]): the real server's binary and conf, the real
    /// characters and logs databases it copies, the copies' names, and the realm's name.
    pub mangosd: PathBuf,
    pub server_conf: PathBuf,
    pub characters_source: String,
    pub logs_source: String,
    pub characters_db: String,
    pub logs_db: String,
    pub test_realm: String,
    /// Publish's SQL folder ([`crate::publish`]), for finishing an interrupted publish.
    pub sql_folder: PathBuf,
}

impl SandboxSetup {
    /// The test realm's folder: its conf, logs and console log.
    pub fn server_dir(&self) -> PathBuf {
        self.root.join("server")
    }

    pub fn client_mirror(&self) -> PathBuf {
        self.root.join("client").join("Data")
    }

    pub fn server_mirror(&self) -> PathBuf {
        self.root.join("server").join("data")
    }
}

/// How far a build has got, for the progress bar.
#[derive(Clone, Debug)]
pub struct Progress {
    pub stage: String,
    pub done: usize,
    pub total: usize,
}

/// `p` with symlinks resolved as far as it exists (`/tmp` → `/private/tmp` on a Mac), the rest
/// appended as written.
fn resolve(p: &Path) -> PathBuf {
    let mut tail = Vec::new();
    let mut cur = p.to_path_buf();
    loop {
        if let Ok(c) = std::fs::canonicalize(&cur) {
            return tail
                .iter()
                .rev()
                .fold(c, |acc: PathBuf, part| acc.join(part));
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

/// Refuse a sandbox folder that would overlap the real data, or a folder that is in use for
/// something else.
pub fn check_root(setup: &SandboxSetup) -> Result<(), String> {
    let root = &setup.root;
    let mut real = vec![setup.client_data.clone()];
    real.extend(setup.server_data.clone());
    for r in &real {
        if within(root, r) || within(r, root) {
            return Err(format!(
                "forge keeps its sandbox beside itself ({}), which overlaps {}. Move forge to \
                 a folder outside the client and server.",
                root.display(),
                r.display()
            ));
        }
    }
    if root.is_dir() && !root.join(MARKER).is_file() {
        let empty = std::fs::read_dir(root)
            .map(|mut d| d.next().is_none())
            .unwrap_or(false);
        if !empty {
            return Err(format!(
                "{} is there but isn't forge's sandbox, so forge won't touch it. Move or rename \
                 it, and forge builds its own.",
                root.display()
            ));
        }
    }
    Ok(())
}

/// Whether the folder side of the sandbox is there.
pub fn folder_ready(setup: &SandboxSetup) -> bool {
    setup.root.join(MARKER).is_file() && setup.client_mirror().is_dir()
}

/// Every file under `dir`, relative to it.
fn files_under(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        for entry in std::fs::read_dir(dir.join(&rel))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let child = rel.join(entry.file_name());
            if kind.is_dir() {
                stack.push(child);
            } else if kind.is_file() {
                out.push(child);
            }
            // Symlinks in the real data are skipped: forge doesn't follow them.
        }
    }
    out.sort();
    Ok(out)
}

/// Rebuild the folder side: the marker, then fresh hard-link mirrors of the client `Data` folder
/// and the server data folder. The store is kept.
pub fn build_folder(
    setup: &SandboxSetup,
    mut progress: impl FnMut(Progress),
) -> Result<(), String> {
    check_root(setup)?;
    let root = &setup.root;
    std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    std::fs::write(
        root.join(MARKER),
        "forge's sandbox: hard links to the real client and server data, and the history's \
         file store. forge manages this folder; don't edit it by hand.\n",
    )
    .map_err(|e| e.to_string())?;

    // Only ever clear the mirrors inside a marked folder.
    for sub in ["client", "server"] {
        let p = root.join(sub);
        if p.exists() {
            std::fs::remove_dir_all(&p).map_err(|e| format!("clearing {}: {e}", p.display()))?;
        }
    }

    let mut jobs: Vec<(PathBuf, PathBuf)> =
        vec![(setup.client_data.clone(), setup.client_mirror())];
    if let Some(server) = &setup.server_data {
        jobs.push((server.clone(), setup.server_mirror()));
    }
    let mut lists = Vec::new();
    for (src, dst) in &jobs {
        let files = files_under(src).map_err(|e| format!("{}: {e}", src.display()))?;
        lists.push((src, dst, files));
    }
    let total: usize = lists.iter().map(|l| l.2.len()).sum();
    let mut done = 0;
    for (src, dst, files) in lists {
        for rel in files {
            let from = src.join(&rel);
            let to = dst.join(&rel);
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
            if let Err(e) = std::fs::hard_link(&from, &to) {
                return Err(link_error(&from, root, e));
            }
            done += 1;
            if done % 200 == 0 || done == total {
                progress(Progress {
                    stage: "Linking client and server data".into(),
                    done,
                    total,
                });
            }
        }
    }
    Ok(())
}

/// Explain a failed hard link, the usual cause being another drive.
fn link_error(from: &Path, root: &Path, e: std::io::Error) -> String {
    // EXDEV on macOS/Linux is 18; ERROR_NOT_SAME_DEVICE on Windows is 17.
    let other_drive = matches!(e.raw_os_error(), Some(18) | Some(17));
    if other_drive {
        format!(
            "forge keeps its sandbox beside itself ({}), on a different drive from {}, so \
             its files can't be hard-linked. Move forge onto the same drive as the client and \
             server.",
            root.display(),
            from.display()
        )
    } else {
        format!("linking {}: {e}", from.display())
    }
}

/// Clone the world database `source` into `target` (dropped first), table by table, with the
/// source's engines, indexes and charset.
pub fn clone_db(
    conn: &mut Conn,
    source: &str,
    target: &str,
    mut progress: impl FnMut(Progress),
) -> Result<(), String> {
    assert_forge_db(target).map_err(|e| e.to_string())?;
    if source == target {
        return Err("the sandbox database can't be the real one".into());
    }
    let err = |e: mysql::Error| e.to_string();
    let charset: Option<(String, String)> = conn
        .exec_first(
            "SELECT `DEFAULT_CHARACTER_SET_NAME`, `DEFAULT_COLLATION_NAME` \
             FROM information_schema.`SCHEMATA` WHERE `SCHEMA_NAME` = ?",
            (source,),
        )
        .map_err(err)?;
    let Some((charset, collation)) = charset else {
        return Err(format!(
            "can't see the world database `{source}`; forge's MySQL user needs SELECT on it"
        ));
    };
    let tables: Vec<String> = conn
        .exec(
            "SELECT `TABLE_NAME` FROM information_schema.`TABLES` \
             WHERE `TABLE_SCHEMA` = ? AND `TABLE_TYPE` = 'BASE TABLE' ORDER BY `TABLE_NAME`",
            (source,),
        )
        .map_err(err)?;
    if tables.is_empty() {
        return Err(format!("`{source}` has no tables forge can read"));
    }
    let (s, t) = (q(source), q(target));
    conn.query_drop(format!("DROP DATABASE IF EXISTS {t}"))
        .map_err(err)?;
    conn.query_drop(format!(
        "CREATE DATABASE {t} CHARACTER SET {charset} COLLATE {collation}"
    ))
    .map_err(err)?;
    let total = tables.len();
    for (i, table) in tables.iter().enumerate() {
        progress(Progress {
            stage: format!("Copying {source}: {table}"),
            done: i,
            total,
        });
        let name = q(table);
        conn.query_drop(format!("CREATE TABLE {t}.{name} LIKE {s}.{name}"))
            .map_err(|e| format!("creating {table}: {e}"))?;
        conn.query_drop(format!("INSERT INTO {t}.{name} SELECT * FROM {s}.{name}"))
            .map_err(|e| format!("copying {table}: {e}"))?;
    }
    progress(Progress {
        stage: format!("{source} copied"),
        done: total,
        total,
    });
    Ok(())
}

/// Log in as forge's own MySQL user (never the server's).
pub fn login(cfg: &DatabaseConfig) -> Result<Conn, String> {
    let opts = mysql::OptsBuilder::new()
        .ip_or_hostname(Some(cfg.host.clone()))
        .tcp_port(cfg.port)
        .user(Some(cfg.user.clone()))
        .pass(Some(cfg.password.clone()))
        .tcp_connect_timeout(Some(std::time::Duration::from_secs(5)));
    Conn::new(opts).map_err(|e| {
        format!(
            "can't log in as forge's MySQL user `{}` at {}:{}: {e}. forge needs its own user; \
             see [sandbox] db_user in forge.toml.",
            cfg.user, cfg.host, cfg.port
        )
    })
}

/// The history's tables, made if they aren't there.
pub fn ensure_meta(conn: &mut Conn, cfg: &DatabaseConfig, setup: &SandboxSetup) -> Result<(), String> {
    History::ensure_schema(conn, &setup.meta_db).map_err(|e| {
        format!(
            "forge's MySQL user `{}` can't use `{}`: {e}. It needs ALL PRIVILEGES on forge_%.",
            cfg.user, setup.meta_db
        )
    })
}

/// Is the whole sandbox there (its database built, its folder in place)? `Ok` = when it was
/// built; `Err` = what is missing, as a sentence for the start menu.
pub fn check(cfg: &DatabaseConfig, setup: &SandboxSetup) -> Result<String, String> {
    check_root(setup)?;
    let mut conn = login(cfg).map_err(|e| format!("The database isn't reachable: {e}"))?;
    ensure_meta(&mut conn, cfg, setup)?;
    match built_at(&mut conn, &setup.meta_db, &setup.world_db)? {
        None => Err("The sandbox hasn't been built yet.".into()),
        Some(_) if !folder_ready(setup) => Err("The sandbox's files aren't there or aren't complete: build it again.".into()),
        Some(built) => Ok(built),
    }
}

/// How many entries the sandbox's history holds (0 when it can't be read): the start menu
/// offers Start over only when there is something to forget.
pub fn history_size(conn: &mut Conn, setup: &SandboxSetup) -> u64 {
    conn.query_first(format!("SELECT COUNT(*) FROM {}.`change_entry`", q(&setup.meta_db)))
        .ok()
        .flatten()
        .unwrap_or(0)
}

/// Build the sandbox, or rebuild it from the real data: clone `source` into the sandbox's
/// world database, mirror the folders, then make the history's changes again on top. Gives
/// the history, how many changes were made again, and those skipped (the real data changed
/// under them). `fresh` = start over: the history is cleared first, so nothing is made again
/// and the sandbox is the real server and client as they are.
pub fn build(
    conn: &mut Conn,
    source: &str,
    setup: &SandboxSetup,
    fresh: bool,
    mut progress: impl FnMut(Progress),
) -> Result<(History, usize, Vec<String>), String> {
    check_root(setup)?;
    mark_building(conn, &setup.meta_db, source, &setup.world_db)?;
    clone_db(conn, source, &setup.world_db, &mut progress)?;
    build_folder(setup, &mut progress)?;
    let mut h = History::new(&setup.meta_db, &setup.world_db, &setup.root).map_err(|e| e.to_string())?;
    if fresh {
        // After the copy, so a build that failed before here has lost nothing.
        h.forget(conn).map_err(|e| format!("clearing the history: {e}"))?;
    }
    let (made, skipped) = h.replay(conn).map_err(|e| format!("replaying the history: {e}"))?;
    mark_built(conn, &setup.meta_db, source, &setup.world_db)?;
    Ok((h, made, skipped))
}

/// The sandbox's record in the history database.
pub fn mark_built(conn: &mut Conn, meta: &str, source: &str, world: &str) -> Result<(), String> {
    assert_forge_db(meta).map_err(|e| e.to_string())?;
    conn.exec_drop(
        format!(
            "REPLACE INTO {}.`sandbox_info` (`id`, `source_db`, `world_db`, `state`, `built`) \
             VALUES (1, ?, ?, 'ready', NOW())",
            q(meta)
        ),
        (source, world),
    )
    .map_err(|e| e.to_string())
}

pub fn mark_building(conn: &mut Conn, meta: &str, source: &str, world: &str) -> Result<(), String> {
    assert_forge_db(meta).map_err(|e| e.to_string())?;
    conn.exec_drop(
        format!(
            "REPLACE INTO {}.`sandbox_info` (`id`, `source_db`, `world_db`, `state`, `built`) \
             VALUES (1, ?, ?, 'building', NULL)",
            q(meta)
        ),
        (source, world),
    )
    .map_err(|e| e.to_string())
}

/// When the sandbox database was built, if it is complete and still there.
pub fn built_at(conn: &mut Conn, meta: &str, world: &str) -> Result<Option<String>, String> {
    let row: Option<(String, Option<String>)> = conn
        .exec_first(
            format!(
                "SELECT `state`, DATE_FORMAT(`built`, '%Y-%m-%d %H:%i') \
                 FROM {}.`sandbox_info` WHERE `id` = 1 AND `world_db` = ?",
                q(meta)
            ),
            (world,),
        )
        .map_err(|e| e.to_string())?;
    let Some((state, built)) = row else {
        return Ok(None);
    };
    if state != "ready" {
        return Ok(None);
    }
    let exists: Option<String> = conn
        .exec_first(
            "SELECT `SCHEMA_NAME` FROM information_schema.`SCHEMATA` WHERE `SCHEMA_NAME` = ?",
            (world,),
        )
        .map_err(|e| e.to_string())?;
    Ok(exists.map(|_| built.unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::temp_dir;

    fn setup_in(dir: &Path) -> SandboxSetup {
        let client = dir.join("client").join("Data");
        let server = dir.join("server").join("data");
        std::fs::create_dir_all(client.join("Interface")).unwrap();
        std::fs::create_dir_all(server.join("maps")).unwrap();
        std::fs::write(client.join("dbc.MPQ"), b"mpq").unwrap();
        std::fs::write(client.join("Interface").join("x.blp"), b"blp").unwrap();
        std::fs::write(server.join("maps").join("0004331.map"), b"map").unwrap();
        SandboxSetup {
            root: dir.join("forge-sandbox"),
            client_data: client,
            server_data: Some(server),
            world_db: "forge_world".into(),
            meta_db: "forge_meta".into(),
            mangosd: dir.join("mangosd"),
            server_conf: dir.join("mangosd.conf"),
            characters_source: "characters".into(),
            logs_source: "logs".into(),
            characters_db: "forge_characters".into(),
            logs_db: "forge_logs".into(),
            test_realm: "Forge Test".into(),
            sql_folder: dir.join("custom-sql"),
        }
    }

    #[test]
    fn mirrors_are_hard_links_and_rebuilds_keep_the_real_files() {
        let dir = temp_dir("mirror");
        let s = setup_in(&dir);
        build_folder(&s, |_| {}).unwrap();
        let linked = s.server_mirror().join("maps").join("0004331.map");
        assert_eq!(std::fs::read(&linked).unwrap(), b"map");
        assert!(folder_ready(&s));

        // An edit through forge's write path doesn't reach the real file…
        crate::store::replace_file(&linked, b"edited").unwrap();
        assert_eq!(
            std::fs::read(
                s.server_data
                    .as_ref()
                    .unwrap()
                    .join("maps")
                    .join("0004331.map")
            )
            .unwrap(),
            b"map"
        );
        // …and a rebuild clears the mirrors without touching the real files.
        build_folder(&s, |_| {}).unwrap();
        assert_eq!(std::fs::read(&linked).unwrap(), b"map");
        assert_eq!(
            std::fs::read(s.client_data.join("dbc.MPQ")).unwrap(),
            b"mpq"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_overlapping_or_foreign_folders() {
        let dir = temp_dir("refuse");
        let mut s = setup_in(&dir);
        s.root = s.client_data.join("sandbox");
        assert!(check_root(&s).is_err(), "inside the client data");
        s.root = dir.clone();
        assert!(check_root(&s).is_err(), "containing the real data");
        let foreign = dir.join("someone-elses");
        std::fs::create_dir_all(&foreign).unwrap();
        std::fs::write(foreign.join("notes.txt"), b"keep").unwrap();
        s.root = foreign.clone();
        assert!(
            check_root(&s).is_err(),
            "a non-empty folder without the marker"
        );
        assert!(build_folder(&s, |_| {}).is_err());
        assert_eq!(std::fs::read(foreign.join("notes.txt")).unwrap(), b"keep");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
