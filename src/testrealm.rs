//! The test realm: a second mangosd, run by forge, that plays the sandbox. It shows in the realm
//! list as "Forge Test" (`[sandbox] test_realm`) next to the real realm.
//!
//! - Databases: the sandbox's `forge_world`, plus `forge_characters` and `forge_logs`, copies of
//!   the real characters and logs databases (made the first time; "Reset test characters" copies
//!   the characters again). The login database is the real `realmd`, through the server's own
//!   login, as any realm uses it.
//! - Files: `forge-sandbox/server/mangosd.conf`, rewritten from the real conf at every start with
//!   only the databases, realm id, port, data and log folders changed ([`test_conf`]); the data
//!   is the sandbox's hard-linked copy.
//! - The process: the real `mangosd` binary, run from `forge-sandbox/server`. Its console output
//!   goes to `console.log` there and to the Test realm window; "World initialized." means it is
//!   up. It stops with `server shutdown 0` on its console (players are saved), or is killed after
//!   [`STOP_WAIT`]. mangosd also stops by itself when its console closes, so it never outlives
//!   forge.
//!
//! VMaNGOS reads most of the world database at startup, so edits show after a restart; the
//! window counts the changes made since the server started.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::config::{normalize, ForgeConfig};
use crate::db::{Db, PrepError, SpawnsEdited};
use crate::process::{Process, StopBy, LOG_LINES};
use crate::sandbox::SandboxSetup;

pub struct TestRealmPlugin;

impl Plugin for TestRealmPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TestRealm>()
            .add_systems(Update, drive)
            .add_systems(Last, stop_on_exit);
    }
}

/// How long a stop waits for mangosd to save and exit before killing it.
pub const STOP_WAIT: Duration = Duration::from_secs(30);
/// What mangosd prints once it is up (`World.cpp`).
const READY_LINE: &str = "World initialized.";

/// The one-time SQL that adds the test realm (shown when it's missing). `{name}` is replaced.
pub const REALM_SQL: &str = "-- Run once as the MySQL root user.
INSERT INTO realmd.realmlist (name, address, localAddress, localSubnetMask, port, icon, realmflags,
  timezone, allowedSecurityLevel, population, gamebuild_min, gamebuild_max, flag, realmbuilds)
SELECT '{name}', address, localAddress, localSubnetMask, 8086, icon, realmflags, timezone,
  allowedSecurityLevel, 0, gamebuild_min, gamebuild_max, flag, realmbuilds
FROM realmd.realmlist WHERE id = 1;
INSERT INTO realmd.account_access (id, gmlevel, RealmID)
SELECT id, gmlevel, (SELECT id FROM realmd.realmlist WHERE name = '{name}')
FROM realmd.account_access WHERE RealmID = 1;
GRANT SELECT ON characters.* TO 'forge'@'localhost';
GRANT SELECT ON logs.* TO 'forge'@'localhost';
GRANT SELECT ON realmd.realmlist TO 'forge'@'localhost';";

// ---------------------------------------------------------------------------------------------
// The conf.

/// `text` (a mangosd.conf) with each `(key, value)` in `set` written over that key's line; keys
/// the file doesn't have are appended. Every other line is kept as it is.
pub fn rewrite_conf(text: &str, set: &[(String, String)]) -> String {
    let mut used = vec![false; set.len()];
    let mut out = String::with_capacity(text.len() + 512);
    for line in text.lines() {
        let trimmed = line.trim_start();
        let key = (!trimmed.starts_with('#'))
            .then(|| trimmed.split_once('=').map(|(k, _)| k.trim()))
            .flatten();
        match key.and_then(|k| set.iter().position(|(sk, _)| sk == k)) {
            Some(i) => {
                out.push_str(&format!("{} = {}", set[i].0, set[i].1));
                used[i] = true;
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    let missing: Vec<usize> = (0..set.len()).filter(|&i| !used[i]).collect();
    if !missing.is_empty() {
        out.push_str("\n# Added by forge for the test realm.\n");
        for i in missing {
            out.push_str(&format!("{} = {}\n", set[i].0, set[i].1));
        }
    }
    out
}

/// The conf's `key = value` pairs, values unquoted.
fn conf_values(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().trim_matches('"').to_string()))
        .collect()
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('"', ""))
}

/// What the test realm changes in the real conf.
pub struct ConfInputs<'a> {
    pub host: &'a str,
    pub port: u16,
    pub user: &'a str,
    pub password: &'a str,
    pub world_db: &'a str,
    pub characters_db: &'a str,
    pub logs_db: &'a str,
    pub realm_id: u32,
    pub world_port: u16,
    pub data_dir: &'a Path,
    pub logs_dir: &'a Path,
    /// The real mangosd's folder: other relative `…Dir` settings resolve against it (mangosd
    /// reads them relative to where it runs).
    pub mangosd_dir: &'a Path,
}

/// The test realm's conf, from the real one's text.
pub fn test_conf(real: &str, c: &ConfInputs) -> String {
    let info = |db: &str| {
        quoted(&format!(
            "{};{};{};{};{db}",
            c.host, c.port, c.user, c.password
        ))
    };
    let mut set: Vec<(String, String)> = vec![
        ("WorldDatabase.Info".into(), info(c.world_db)),
        ("CharacterDatabase.Info".into(), info(c.characters_db)),
        ("LogsDatabase.Info".into(), info(c.logs_db)),
        ("RealmID".into(), c.realm_id.to_string()),
        ("WorldServerPort".into(), c.world_port.to_string()),
        ("DataDir".into(), quoted(&c.data_dir.display().to_string())),
        ("LogsDir".into(), quoted(&c.logs_dir.display().to_string())),
        ("Console.Enable".into(), "1".into()),
        ("Ra.Enable".into(), "0".into()),
        ("SOAP.Enable".into(), "0".into()),
        ("PidFile".into(), quoted("")),
    ];
    // Any other relative folder (Warden.ModuleDir, …) still means the real server's.
    for (k, v) in conf_values(real) {
        if !k.ends_with("Dir") || v.is_empty() || set.iter().any(|(sk, _)| *sk == k) {
            continue;
        }
        let p = PathBuf::from(&v);
        if p.is_relative() {
            let abs = normalize(&c.mangosd_dir.join(p));
            set.push((k, quoted(&abs.display().to_string())));
        }
    }
    rewrite_conf(real, &set)
}

// ---------------------------------------------------------------------------------------------
// The app side.

#[derive(Clone, Debug, PartialEq)]
pub enum RealmState {
    Stopped,
    /// Copying databases / finding the realm.
    Preparing,
    Starting,
    Running,
    Stopping,
    /// It exited on its own, or wouldn't start.
    Crashed(String),
}

#[derive(Resource)]
pub struct TestRealm {
    pub state: RealmState,
    /// Something the Servers window explains happened (the realm is missing): open it.
    pub wants_window: bool,
    server: Option<Process>,
    /// When a stop was asked for, to kill it after [`STOP_WAIT`].
    stop_asked: Option<Instant>,
    /// Start again once stopped (Restart).
    restart: bool,
    /// Edits, undos and redos since the server started.
    pub changes: u32,
    /// The realm in use: id and port.
    pub realm: Option<(u32, u16)>,
    /// The test realm isn't in realmlist: why, to show with the SQL.
    pub missing: Option<String>,
    /// The last lines of a run that ended, kept for the window.
    last_log: Vec<String>,
}

impl Default for TestRealm {
    fn default() -> Self {
        Self {
            state: RealmState::Stopped,
            wants_window: false,
            server: None,
            stop_asked: None,
            restart: false,
            changes: 0,
            realm: None,
            missing: None,
            last_log: Vec::new(),
        }
    }
}

impl TestRealm {
    /// Whether a server process is up (or on its way up or down).
    pub fn busy(&self) -> bool {
        matches!(
            self.state,
            RealmState::Preparing
                | RealmState::Starting
                | RealmState::Running
                | RealmState::Stopping
        )
    }

    pub fn start(&mut self, db: &mut Db) {
        if self.busy() {
            return;
        }
        self.missing = None;
        self.state = RealmState::Preparing;
        db.prepare_test_realm(false, true);
    }

    pub fn stop(&mut self) {
        if let Some(server) = self.server.as_mut() {
            server.request_stop();
            self.stop_asked = Some(Instant::now());
            self.state = RealmState::Stopping;
        }
    }

    pub fn restart(&mut self, db: &mut Db) {
        if self.server.is_some() {
            self.restart = true;
            self.stop();
        } else {
            self.start(db);
        }
    }

    pub fn reset_characters(&mut self, db: &mut Db) {
        if self.busy() {
            return;
        }
        self.state = RealmState::Preparing;
        db.prepare_test_realm(true, false);
    }

    pub fn log(&self, n: usize) -> Vec<String> {
        match &self.server {
            Some(s) => s.tail(n),
            None => self.last_log.iter().rev().take(n).rev().cloned().collect(),
        }
    }
}

/// The test realm's files.
pub(crate) fn paths(setup: &SandboxSetup) -> (PathBuf, PathBuf, PathBuf) {
    let dir = setup.server_dir();
    (
        dir.join("mangosd.conf"),
        dir.join("logs"),
        dir.join("console.log"),
    )
}

/// Write the conf and start mangosd.
fn launch(
    setup: &SandboxSetup,
    cfg: &ForgeConfig,
    realm_id: u32,
    port: u16,
) -> Result<Process, String> {
    let (conf, logs, console) = paths(setup);
    let real = std::fs::read_to_string(&setup.server_conf)
        .map_err(|e| format!("reading {}: {e}", setup.server_conf.display()))?;
    let db = cfg.effective_db();
    let mangosd_dir = setup
        .mangosd
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let data = setup
        .server_data
        .as_ref()
        .map(|_| setup.server_mirror())
        .ok_or("the server's data folder wasn't found (mangosd.conf DataDir)")?;
    let text = test_conf(
        &real,
        &ConfInputs {
            host: &db.host,
            port: db.port,
            user: &db.user,
            password: &db.password,
            world_db: &setup.world_db,
            characters_db: &setup.characters_db,
            logs_db: &setup.logs_db,
            realm_id,
            world_port: port,
            data_dir: &data,
            logs_dir: &logs,
            mangosd_dir: &mangosd_dir,
        },
    );
    std::fs::create_dir_all(&logs).map_err(|e| format!("{}: {e}", logs.display()))?;
    crate::store::replace_file(&conf, text.as_bytes())
        .map_err(|e| format!("{}: {e}", conf.display()))?;
    Process::start(
        &setup.mangosd,
        &conf,
        &setup.server_dir(),
        Some(&console),
        Some(READY_LINE),
        StopBy::Console("server shutdown 0"),
    )
    .map_err(|e| format!("starting {}: {e}", setup.mangosd.display()))
}

/// Follow the preparation, the process and the edits.
fn drive(
    mut realm: ResMut<TestRealm>,
    mut db: ResMut<Db>,
    setup: Option<Res<SandboxSetup>>,
    cfg: Res<ForgeConfig>,
    mut edits: MessageReader<SpawnsEdited>,
) {
    let edited = edits.read().count() as u32;
    if realm.server.is_some() {
        realm.changes += edited;
    }

    if let Some(prep) = db.test_prep.take() {
        match prep {
            Ok(row) => {
                realm.realm = Some((row.id, row.port));
                if !row.then_start {
                    realm.state = RealmState::Stopped;
                } else if let Some(setup) = setup.as_deref() {
                    match launch(setup, &cfg, row.id, row.port) {
                        Ok(server) => {
                            info!(
                                "forge: test realm starting (realm {}, port {})",
                                row.id, row.port
                            );
                            realm.server = Some(server);
                            realm.changes = 0;
                            realm.state = RealmState::Starting;
                        }
                        Err(e) => realm.state = RealmState::Crashed(e),
                    }
                }
            }
            Err(PrepError::NoRealm(why)) => {
                realm.missing = Some(why);
                realm.state = RealmState::Stopped;
                // The Servers window shows the SQL that adds it.
                realm.wants_window = true;
            }
            Err(PrepError::Failed(e)) => realm.state = RealmState::Crashed(e),
        }
    }

    // Field by field from here, not through `ResMut`.
    let realm = &mut *realm;
    let Some(server) = realm.server.as_mut() else {
        return;
    };
    if let Some(status) = server.exited() {
        let tail = server.tail(LOG_LINES);
        let error = server.last_error();
        let was = realm.state.clone();
        realm.server = None;
        realm.last_log = tail;
        realm.stop_asked = None;
        realm.state = if was == RealmState::Stopping {
            RealmState::Stopped
        } else {
            RealmState::Crashed(match error {
                Some(e) => format!("mangosd exited ({status}): {e}"),
                None => format!("mangosd exited ({status}); see its log below"),
            })
        };
        if std::mem::take(&mut realm.restart) && realm.state == RealmState::Stopped {
            realm.start(&mut db);
        }
        return;
    }
    if realm.state == RealmState::Starting && server.ready.load(Ordering::Relaxed) {
        realm.state = RealmState::Running;
    }
    if let Some(asked) = realm.stop_asked {
        if asked.elapsed() > STOP_WAIT {
            warn!("forge: the test realm didn't stop in time; killing it");
            server.kill();
        }
    }
}

/// When forge closes, the test server goes too (saving its players).
fn stop_on_exit(mut exits: MessageReader<AppExit>, mut realm: ResMut<TestRealm>) {
    if exits.read().count() == 0 {
        return;
    }
    if let Some(mut server) = realm.server.take() {
        info!("forge: stopping the test realm");
        server.stop_blocking(STOP_WAIT);
    }
}

/// The status bar's piece: its text and tone, when there is something to say.
pub fn status(realm: &TestRealm) -> Option<(String, &'static str)> {
    Some(match &realm.state {
        RealmState::Stopped => return None,
        RealmState::Preparing | RealmState::Starting => ("Test realm starting…".to_string(), "warn"),
        RealmState::Running if realm.changes > 0 => (format!("Test realm: {} change(s) since start", realm.changes), "amber"),
        RealmState::Running => ("Test realm running".to_string(), "ok"),
        RealmState::Stopping => ("Test realm stopping…".to_string(), "warn"),
        RealmState::Crashed(_) => ("Test realm stopped unexpectedly".to_string(), "bad"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &str = "# comment: WorldDatabase.Info = \"no\"
RealmID = 1
DataDir = \"../data\"
LogsDir = \"../logs\"
LoginDatabase.Info = \"127.0.0.1;3306;mangos;mangos;realmd\"
WorldDatabase.Info = \"127.0.0.1;3306;mangos;mangos;mangos\"
CharacterDatabase.Info = \"127.0.0.1;3306;mangos;mangos;characters\"
LogsDatabase.Info = \"127.0.0.1;3306;mangos;mangos;logs\"
WorldServerPort = 8085
Rate.XP.Kill = 3
Warden.ModuleDir = \"../warden_modules\"
HonorDir = \"\"
";

    fn inputs<'a>(dirs: &'a (PathBuf, PathBuf, PathBuf)) -> ConfInputs<'a> {
        ConfInputs {
            host: "127.0.0.1",
            port: 3306,
            user: "forge",
            password: "forge",
            world_db: "forge_world",
            characters_db: "forge_characters",
            logs_db: "forge_logs",
            realm_id: 2,
            world_port: 8086,
            data_dir: &dirs.0,
            logs_dir: &dirs.1,
            mangosd_dir: &dirs.2,
        }
    }

    #[test]
    fn test_conf_changes_only_what_it_must() {
        let dirs = (
            PathBuf::from("/w/forge-sandbox/server/data"),
            PathBuf::from("/w/forge-sandbox/server/logs"),
            PathBuf::from("/w/server/bin"),
        );
        let out = test_conf(REAL, &inputs(&dirs));
        let v: std::collections::HashMap<String, String> = conf_values(&out).into_iter().collect();
        assert_eq!(v["RealmID"], "2");
        assert_eq!(v["WorldServerPort"], "8086");
        assert_eq!(
            v["WorldDatabase.Info"],
            "127.0.0.1;3306;forge;forge;forge_world"
        );
        assert_eq!(
            v["CharacterDatabase.Info"],
            "127.0.0.1;3306;forge;forge;forge_characters"
        );
        assert_eq!(
            v["LogsDatabase.Info"],
            "127.0.0.1;3306;forge;forge;forge_logs"
        );
        // The login database stays the server's own.
        assert_eq!(
            v["LoginDatabase.Info"],
            "127.0.0.1;3306;mangos;mangos;realmd"
        );
        assert_eq!(v["DataDir"], "/w/forge-sandbox/server/data");
        // Other relative folders still mean the real server's.
        assert_eq!(
            PathBuf::from(&v["Warden.ModuleDir"]),
            PathBuf::from("/w/server/warden_modules")
        );
        assert_eq!(v["HonorDir"], "");
        // Everything else is kept, comments included.
        assert_eq!(v["Rate.XP.Kill"], "3");
        assert!(out.starts_with("# comment: WorldDatabase.Info = \"no\"\n"));
        // Keys the file lacks are added.
        assert_eq!(v["SOAP.Enable"], "0");
        assert_eq!(v["Console.Enable"], "1");
    }
}
