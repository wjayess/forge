//! VMaNGOS updates: the migrations in the VMaNGOS source (`sql/migrations/<id>_<database>.sql`)
//! for each of the server's databases (world, characters, logon, logs), which forge can run
//! itself (Changes › VMaNGOS updates). The world's run with the snapshot's checks around them,
//! so forge knows exactly which rows an update changed (the import: `db/outside.rs`); the other
//! databases aren't forge's data, so theirs just run.
//!
//! Each file records its id in its database's `migrations` table as it runs (the ones VMaNGOS
//! writes do it inside a procedure, which only runs when the id isn't there yet), so a file
//! whose id is in that table has run.
//!
//! The files are written for the `mysql` command line (`DELIMITER ??` around the procedure);
//! [`statements`] splits them as it would.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use mysql::prelude::Queryable;
use mysql::Conn;

use crate::changes::history::q;
use crate::startup::config::{DatabaseConfig, ForgeConfig};

/// Which of the server's databases an update is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Database {
    World,
    Characters,
    Logon,
    Logs,
}

impl Database {
    pub const ALL: [Database; 4] = [Database::World, Database::Characters, Database::Logon, Database::Logs];

    /// Its name in an update file's name, and as the Changes window says it.
    pub fn word(self) -> &'static str {
        match self {
            Database::World => "world",
            Database::Characters => "characters",
            Database::Logon => "logon",
            Database::Logs => "logs",
        }
    }
}

/// Where one database's updates run: the login and the database's name.
#[derive(Clone, Debug)]
pub struct Target {
    pub db: Database,
    pub login: DatabaseConfig,
    pub name: String,
}

/// Where the updates come from and where each database's run.
#[derive(Clone, Debug)]
pub struct Updates {
    pub folder: PathBuf,
    pub targets: Vec<Target>,
}

impl Updates {
    /// From forge.toml and mangosd.conf: the world as forge connects to it; the others by their
    /// lines in mangosd.conf (each with its own login), else by VMaNGOS' usual names with the
    /// world's login. `None`: no updates folder was found.
    pub fn of(cfg: &ForgeConfig) -> Option<Self> {
        let world = cfg.effective_db();
        let conf = cfg.server_conf.as_ref().and_then(|c| c.as_ref().ok());
        let other = |db: Database, line: Option<&crate::startup::config::DbInfo>, usual: &str| match line {
            Some(d) => Target { db, login: d.login(&world), name: d.name.clone() },
            None => Target { db, login: world.clone(), name: usual.to_string() },
        };
        let targets = vec![
            Target { db: Database::World, login: world.clone(), name: world.world_db.clone() },
            other(Database::Characters, conf.and_then(|c| c.characters.as_ref()), "characters"),
            other(Database::Logon, conf.and_then(|c| c.logon.as_ref()), "realmd"),
            other(Database::Logs, conf.and_then(|c| c.logs.as_ref()), "logs"),
        ];
        Some(Self { folder: cfg.updates_dir()?, targets })
    }

    fn target(&self, db: Database) -> &Target {
        self.targets.iter().find(|t| t.db == db).expect("every database has a target")
    }
}

/// A login per database, opened when first needed; the world's is the caller's own.
pub struct Logins<'a> {
    world: &'a mut Conn,
    updates: &'a Updates,
    open: HashMap<Database, Conn>,
}

impl<'a> Logins<'a> {
    pub fn new(world: &'a mut Conn, updates: &'a Updates) -> Self {
        Self { world, updates, open: HashMap::new() }
    }

    /// The login for `db`'s updates, and the database's name.
    fn get(&mut self, db: Database) -> Result<(&mut Conn, String), String> {
        let t = self.updates.target(db);
        if db == Database::World {
            return Ok((&mut *self.world, t.name.clone()));
        }
        let conn = match self.open.entry(db) {
            Entry::Occupied(open) => open.into_mut(),
            Entry::Vacant(new) => new.insert(crate::changes::folder::login(&t.login).map_err(|e| format!("the {} database: {e}", db.word()))?),
        };
        Ok((conn, t.name.clone()))
    }
}

/// One update file.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    /// "20261203105642" (when it was written, UTC).
    pub id: String,
    pub db: Database,
    pub path: PathBuf,
    /// Its first comment ("Fix Baron Rivendare only summoning one skeleton at a time."), else
    /// the start of its first query.
    pub what: String,
}

/// Where the VMaNGOS source's migrations are likely to be, from the server folder: in it
/// (built in place), beside it, or in the WoWServer tree's `src/VMaNGOS`.
pub fn find_folder(server: &Path) -> Option<PathBuf> {
    let rel = Path::new("sql").join("migrations");
    let mut at = Some(server);
    // The server folder, then up to two folders above it.
    for _ in 0..3 {
        let dir = at?;
        for c in [dir.join(&rel), dir.join("VMaNGOS").join(&rel), dir.join("src").join("VMaNGOS").join(&rel)] {
            if c.is_dir() {
                return Some(c);
            }
        }
        at = dir.parent();
    }
    None
}

/// The database and id of an update file's name ("20261203105642_world.sql").
fn file_id(name: &str) -> Option<(Database, &str)> {
    let (id, rest) = name.split_once('_')?;
    let db = Database::ALL.into_iter().find(|d| rest.strip_suffix(".sql") == Some(d.word()))?;
    (id.len() == 14 && id.bytes().all(|b| b.is_ascii_digit())).then_some((db, id))
}

/// What an update says it does: its first comment after the template's own lines, else the
/// start of its first query.
fn what(sql: &str) -> String {
    const TEMPLATE: &[&str] = &["Add your query below.", "End of migration."];
    let body = sql.split_once("Add your query below.").map_or(sql, |(_, b)| b);
    let mut first_query = None;
    for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(c) = line.strip_prefix("--").map(str::trim) {
            if !c.is_empty() && !TEMPLATE.contains(&c) {
                return c.to_string();
            }
        } else if first_query.is_none() && !line.to_ascii_uppercase().starts_with("DELIMITER") {
            first_query = Some(line);
        }
    }
    let line = first_query.unwrap_or("");
    let short: String = line.chars().take(80).collect();
    if short.len() < line.len() {
        format!("{short}…")
    } else {
        short
    }
}

/// Every update file in `folder`, oldest first (one id's files in the order of [`Database`]).
pub fn files(folder: &Path) -> Result<Vec<Update>, String> {
    let list = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut out = Vec::new();
    for entry in list.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((db, id)) = file_id(&name) else { continue };
        let path = entry.path();
        let sql = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        out.push(Update { id: id.to_string(), db, what: what(&sql), path });
    }
    out.sort_by(|a, b| (&a.id, a.db).cmp(&(&b.id, b.db)));
    Ok(out)
}

/// The update files that haven't run on their database yet, oldest first.
pub fn pending(logins: &mut Logins, updates: &Updates) -> Result<Vec<Update>, String> {
    let mut done: HashMap<Database, HashSet<String>> = HashMap::new();
    for db in Database::ALL {
        let (conn, name) = logins.get(db)?;
        let ids: Vec<String> = conn
            .query(format!("SELECT `id` FROM {}.`migrations`", q(&name)))
            .map_err(|e| format!("reading the {} database's `migrations` table: {e}", db.word()))?;
        done.insert(db, ids.into_iter().collect());
    }
    Ok(files(&updates.folder)?.into_iter().filter(|u| !done[&u.db].contains(&u.id)).collect())
}

/// Run one update on its database. Its statements run one at a time; the first that fails
/// stops it (what ran before stays: the files aren't one transaction).
pub fn run(logins: &mut Logins, update: &Update) -> Result<(), String> {
    let sql = std::fs::read_to_string(&update.path).map_err(|e| format!("{}: {e}", update.path.display()))?;
    let (conn, name) = logins.get(update.db)?;
    conn.query_drop(format!("USE {}", q(&name))).map_err(|e| e.to_string())?;
    for s in statements(&sql) {
        conn.query_drop(&s).map_err(|e| {
            let start: String = s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
            format!("{e} (in \"{start}…\")")
        })?;
    }
    Ok(())
}

/// A SQL file's statements, as the `mysql` command line splits them: on the delimiter (`;`
/// until a `DELIMITER x` line changes it), never inside quotes or comments. Empty ones are
/// left out.
pub fn statements(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut delim = ";".to_string();
    let push = |cur: &mut String, out: &mut Vec<String>| {
        let s = cur.trim();
        if !s.is_empty() {
            out.push(s.to_string());
        }
        cur.clear();
    };
    // Inside a quote (its character), or a /* */ comment, across lines.
    let mut quote: Option<char> = None;
    let mut block = false;
    for line in sql.split_inclusive('\n') {
        if quote.is_none() && !block && cur.trim().is_empty() {
            let t = line.trim();
            if let Some(rest) = t.get(..10).filter(|h| h.eq_ignore_ascii_case("DELIMITER ")).and_then(|_| t.get(10..)) {
                delim = rest.trim().to_string();
                cur.clear();
                continue;
            }
        }
        let chars: Vec<char> = line.chars().collect();
        let d: Vec<char> = delim.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if block {
                cur.push(c);
                if c == '*' && chars.get(i + 1) == Some(&'/') {
                    cur.push('/');
                    i += 1;
                    block = false;
                }
            } else if let Some(qc) = quote {
                cur.push(c);
                if c == '\\' && qc != '`' {
                    if let Some(&n) = chars.get(i + 1) {
                        cur.push(n);
                        i += 1;
                    }
                } else if c == qc {
                    // A doubled quote stays inside.
                    if chars.get(i + 1) == Some(&qc) {
                        cur.push(qc);
                        i += 1;
                    } else {
                        quote = None;
                    }
                }
            } else if c == '\'' || c == '"' || c == '`' {
                quote = Some(c);
                cur.push(c);
            } else if c == '#' || (c == '-' && chars.get(i + 1) == Some(&'-') && chars.get(i + 2).is_none_or(|n| n.is_whitespace())) {
                // A comment to the end of the line.
                cur.extend(&chars[i..]);
                break;
            } else if c == '/' && chars.get(i + 1) == Some(&'*') {
                block = true;
                cur.push_str("/*");
                i += 1;
            } else if chars[i..].starts_with(&d) {
                push(&mut cur, &mut out);
                i += d.len();
                continue;
            } else {
                cur.push(c);
            }
            i += 1;
        }
    }
    push(&mut cur, &mut out);
    // A statement that is only comments says nothing.
    out.retain(|s| s.lines().any(|l| {
        let l = l.trim();
        !l.is_empty() && !l.starts_with("--") && !l.starts_with('#')
    }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "DROP PROCEDURE IF EXISTS add_migration;
DELIMITER ??
CREATE PROCEDURE `add_migration`()
BEGIN
DECLARE v INT DEFAULT 1;
SET v = (SELECT COUNT(*) FROM `migrations` WHERE `id`='20261203105642');
IF v = 0 THEN
INSERT INTO `migrations` VALUES ('20261203105642');
-- Add your query below.


-- Fix Baron Rivendare only summoning one skeleton at a time; really.
DELETE FROM `creature_spells_scripts` WHERE `id`=17473;
INSERT INTO `t` VALUES (1, 'it''s ?? ; here', \"a;b\", 'back\\\\'), (2, '-- no', '#no', '/* no */');
/* a ; comment */ UPDATE `t` SET `a` = 1;

-- End of migration.
END IF;
END??
delimiter ;
CALL add_migration();
DROP PROCEDURE IF EXISTS add_migration;
";

    #[test]
    fn a_file_splits_as_the_command_line_splits_it() {
        let s = statements(FILE);
        assert_eq!(s.len(), 4, "{s:#?}");
        assert_eq!(s[0], "DROP PROCEDURE IF EXISTS add_migration");
        assert!(s[1].starts_with("CREATE PROCEDURE") && s[1].ends_with("END"), "{}", s[1]);
        // Inside the procedure the `;`s stay, quotes and comments too.
        assert!(s[1].contains("DELETE FROM `creature_spells_scripts` WHERE `id`=17473;"));
        assert!(s[1].contains("'it''s ?? ; here'") && s[1].contains("/* a ; comment */"));
        assert_eq!(s[2], "CALL add_migration()");
        assert_eq!(s[3], "DROP PROCEDURE IF EXISTS add_migration");
    }

    #[test]
    fn plain_statements_split_on_semicolons() {
        let s = statements("-- a note\nUPDATE a SET b = 'x;y'; # c\nDELETE FROM a;\n-- only a note;\n");
        assert_eq!(s, vec!["-- a note\nUPDATE a SET b = 'x;y'".to_string(), "# c\nDELETE FROM a".to_string()]);
    }

    #[test]
    fn an_update_says_what_it_does() {
        assert_eq!(what(FILE), "Fix Baron Rivendare only summoning one skeleton at a time; really.");
        assert_eq!(what("INSERT INTO `migrations` VALUES ('1');\nUPDATE `x` SET `y` = 1;"), "INSERT INTO `migrations` VALUES ('1');");
    }

    #[test]
    fn every_database_s_files_count() {
        assert_eq!(file_id("20261203105642_world.sql"), Some((Database::World, "20261203105642")));
        assert_eq!(file_id("20261203105642_characters.sql"), Some((Database::Characters, "20261203105642")));
        assert_eq!(file_id("20261203105642_logon.sql"), Some((Database::Logon, "20261203105642")));
        assert_eq!(file_id("20261203105642_logs.sql"), Some((Database::Logs, "20261203105642")));
        assert_eq!(file_id("20261203105642_other.sql"), None);
        assert_eq!(file_id("world_db_updates.sql"), None);
    }

    /// The real VMaNGOS migrations, when the source is beside forge: every file splits into
    /// statements, and a procedure-style file's procedure is one statement, from CREATE to its
    /// END, then called.
    #[test]
    fn every_real_update_splits() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../VMaNGOS/sql/migrations");
        let Ok(all) = files(&dir) else { return };
        assert!(!all.is_empty());
        for f in all {
            let sql = std::fs::read_to_string(&f.path).unwrap();
            let s = statements(&sql);
            assert!(!s.is_empty(), "{}", f.id);
            if sql.to_ascii_uppercase().contains("DELIMITER ??") {
                let short: Vec<String> = s.iter().map(|x| x.chars().take(40).collect()).collect();
                let made: Vec<&String> = s.iter().filter(|x| x.starts_with("CREATE PROCEDURE")).collect();
                assert_eq!(made.len(), 1, "{}: {short:#?}", f.id);
                assert!(made[0].ends_with("END"), "{}: {short:#?}", f.id);
                assert!(s.iter().any(|x| x == "CALL add_migration()"), "{}: {short:#?}", f.id);
            }
        }
    }
}
