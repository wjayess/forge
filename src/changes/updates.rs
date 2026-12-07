//! VMaNGOS updates: the world database's migrations (`sql/migrations/<id>_world.sql` in the
//! VMaNGOS source), which forge can run itself (Changes › VMaNGOS updates) so it knows exactly
//! which rows an update changed (the import: `db/outside.rs`).
//!
//! Each file records its id in the world database's `migrations` table as it runs (the ones
//! VMaNGOS writes do it inside a procedure, which only runs when the id isn't there yet), so a
//! file whose id is in that table has run. Files for the other databases (`_characters`,
//! `_logon`, `_logs`) are not forge's.
//!
//! The files are written for the `mysql` command line (`DELIMITER ??` around the procedure);
//! [`statements`] splits them as it would.

use std::path::{Path, PathBuf};

use mysql::prelude::Queryable;
use mysql::Conn;

use crate::changes::history::q;

/// One update file for the world database.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    /// "20261203105642" (when it was written, UTC).
    pub id: String,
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

/// The id of a world update file's name ("20261203105642_world.sql").
fn world_id(name: &str) -> Option<&str> {
    let id = name.strip_suffix("_world.sql")?;
    (id.len() == 14 && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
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

/// Every world update file in `folder`, oldest first.
pub fn world_files(folder: &Path) -> Result<Vec<Update>, String> {
    let list = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut out = Vec::new();
    for entry in list.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(id) = world_id(&name) else { continue };
        let path = entry.path();
        let sql = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        out.push(Update { id: id.to_string(), what: what(&sql), path });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// The world update files in `folder` that haven't run on `world` yet, oldest first.
pub fn pending(conn: &mut Conn, world: &str, folder: &Path) -> Result<Vec<Update>, String> {
    let done: Vec<String> = conn
        .query(format!("SELECT `id` FROM {}.`migrations`", q(world)))
        .map_err(|e| format!("reading the world database's `migrations` table: {e}"))?;
    let done: std::collections::HashSet<String> = done.into_iter().collect();
    Ok(world_files(folder)?.into_iter().filter(|u| !done.contains(&u.id)).collect())
}

/// Run one update on `world`. Its statements run one at a time; the first that fails stops it
/// (what ran before stays: the files aren't one transaction).
pub fn run(conn: &mut Conn, world: &str, update: &Update) -> Result<(), String> {
    let sql = std::fs::read_to_string(&update.path).map_err(|e| format!("{}: {e}", update.path.display()))?;
    conn.query_drop(format!("USE {}", q(world))).map_err(|e| e.to_string())?;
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
    fn only_world_files_count() {
        assert_eq!(world_id("20261203105642_world.sql"), Some("20261203105642"));
        assert_eq!(world_id("20261203105642_characters.sql"), None);
        assert_eq!(world_id("world_db_updates.sql"), None);
    }

    /// The real VMaNGOS migrations, when the source is beside forge: every file splits into
    /// statements, and a procedure-style file's procedure is one statement, from CREATE to its
    /// END, then called.
    #[test]
    fn every_real_update_splits() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../VMaNGOS/sql/migrations");
        let Ok(files) = world_files(&dir) else { return };
        assert!(!files.is_empty());
        for f in files {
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
