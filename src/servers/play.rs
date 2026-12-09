//! ▶ Play, Restart and Stop: benilla on the server, as you'd start it yourself.
//!
//! **Play** starts the login server and mangosd if they're off, waits for both, then runs
//! benilla with the client's `Data` and its own profile (no `BENILLA_HOME`, `WOW_HOST` or
//! `WOW_MAP` from forge), so it logs in to whatever realm that profile names. forge edits the
//! server's own world database, so what it saved is already there; but mangosd reads most of
//! it when it starts, so one that has yet to read forge's latest changes is [`Play::stale`]
//! (the bar's Restart turns yellow). **Restart** closes the game, restarts mangosd and opens
//! the game again, as the character that was in the world when it was pressed
//! ([`who_is_in`]: read from the characters database before anything stops; benilla's
//! `WOW_CHAR`). The game logs in by itself when forge.toml has its login (`[play] account`
//! and `password`: benilla's `WOW_USER` / `WOW_PASS`); without one the login is typed and the
//! character is still picked. **Stop** closes the game and stops both servers.
//!
//! mangosd is run from its own folder with its own conf, unchanged; forge writes no file for
//! it. One started outside forge (something holds its `WorldServerPort`) is left alone. forge
//! stops the one it started when it closes (`server shutdown 0` on its console, which saves
//! players; SIGTERM when the conf turns the console off), and closes the benilla it started.
//! Neither needs to be remembered across a crash: mangosd stops by itself when its console
//! (forge) goes, and benilla is left alone.
//!
//! benilla keeps what the server told it about creatures, items and quests (`cache/` in its
//! profile), which an edit makes stale: forge empties that folder before each launch.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::startup::config::{normalize, DatabaseConfig, ForgeConfig};
use crate::db::Db;
use crate::servers::process::{port_in_use, Process, StopBy, LOG_LINES};
use crate::servers::realmd::{LoginState, Realmd};

pub struct PlayPlugin;

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, drive)
            .add_systems(Last, stop_on_exit);
    }
}

/// How long ▶ Play waits for the servers.
const WAIT_LIMIT: Duration = Duration::from_secs(300);
/// How long a stop waits (players are saved) before the server is ended.
const STOP_WAIT: Duration = Duration::from_secs(30);
/// How long the game gets to close before it is ended.
const GAME_STOP_WAIT: Duration = Duration::from_secs(5);
/// How long Restart waits to hear who is in the world.
const WHO_WAIT: Duration = Duration::from_secs(3);
/// benilla's profile folder, its own name for it.
const PROFILE: &str = "benilla-config";
/// mangosd's line once the world is loaded.
const READY_LINE: &str = "World initialized.";
const CHECK_EVERY: Duration = Duration::from_secs(3);
const CHECK_SOON: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq)]
pub enum WorldState {
    Stopped,
    Starting,
    Running,
    /// Running, started outside forge.
    External,
    Stopping,
    Crashed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayState {
    Idle,
    /// Waiting for the login server and mangosd.
    Waiting,
    Running,
    Failed(String),
}

#[derive(Resource)]
pub struct Play {
    /// mangosd and its conf.
    pub mangosd: PathBuf,
    pub conf: PathBuf,
    /// The client's `Data`.
    pub data: PathBuf,
    /// The benilla program, when found.
    pub exe: Option<PathBuf>,
    /// benilla's profile folder, when found (its `cache/` is emptied before a launch).
    pub profile: Option<PathBuf>,
    /// From the conf: `BindIP`, `WorldServerPort`, `Console.Enable`.
    pub bind_ip: String,
    pub port: u16,
    console: bool,
    pub world: WorldState,
    server: Option<Process>,
    listening: bool,
    checked: Option<Instant>,
    stop_asked: Option<Instant>,
    server_log: Vec<String>,
    /// forge's changes ([`Db::edits`]) when the mangosd it started came up; `None` for one it
    /// didn't start (forge can't know what that one has read).
    started_at: Option<u64>,
    /// Start again once the stop under way is done.
    restart: bool,
    /// benilla.
    pub state: PlayState,
    game: Option<Process>,
    since: Option<Instant>,
    game_log: Vec<String>,
    /// When forge asked the game to close (Restart, Stop): its exit is then no failure.
    game_stop_asked: Option<Instant>,
    /// Restart, before anything stops: who is in the world is being read.
    asking: Option<(Mutex<Receiver<Option<String>>>, Instant)>,
    /// The game's login from forge.toml, when it has one: the next launch logs in by itself.
    login: Option<(String, String)>,
    /// The character the next launch enters the world as.
    enter: Option<String>,
}

/// The game's login in forge.toml (`[play] account` and `password`), when both are there.
fn game_login(cfg: &ForgeConfig) -> Option<(String, String)> {
    let p = &cfg.config.play;
    (!p.account.trim().is_empty() && !p.password.is_empty()).then(|| (p.account.trim().to_string(), p.password.clone()))
}

/// Who is in the world right now: the character online on `account`, or, with no account
/// named, the only character online. Read on a thread of its own, with the server's login.
fn who_is_in(cfg: &ForgeConfig, account: Option<String>) -> Receiver<Option<String>> {
    let db: DatabaseConfig = cfg.effective_db();
    let (characters, logins) = match &cfg.server_conf {
        Some(Ok(c)) => (c.characters.as_ref().map(|d| d.name.clone()), c.logon.as_ref().map(|d| d.name.clone())),
        _ => (None, None),
    };
    let characters = characters.unwrap_or_else(|| "characters".into());
    let logins = logins.unwrap_or_else(|| "realmd".into());
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        use mysql::prelude::Queryable;
        let q = crate::changes::history::q;
        let found = crate::changes::folder::login(&db).ok().and_then(|mut conn| {
            conn.query::<(String, String), _>(format!(
                "SELECT a.`username`, c.`name` FROM {}.`characters` c JOIN {}.`account` a ON a.`id` = c.`account` WHERE c.`online` = 1",
                q(&characters),
                q(&logins)
            ))
            .ok()
        });
        let _ = tx.send(found.and_then(|rows| pick_character(rows, account.as_deref())));
    });
    rx
}

/// The character to come back as, from everyone online (account, character).
fn pick_character(online: Vec<(String, String)>, account: Option<&str>) -> Option<String> {
    match account {
        Some(a) => online.into_iter().find(|(user, _)| user.eq_ignore_ascii_case(a)).map(|(_, c)| c),
        None if online.len() == 1 => online.into_iter().next().map(|(_, c)| c),
        None => None,
    }
}

/// benilla, and the profile it uses: `[play] benilla`, else `benilla`/`benilla.exe` in the client
/// folder; `[play] profile`, else `benilla-config` beside it, else the source checkout's (a
/// development build keeps its state in the checkout it was built from, wherever the binary
/// was copied: `WoWServer/src/benilla` beside `WoWServer/client`).
pub fn find_game(cfg: &ForgeConfig) -> (Option<PathBuf>, Option<PathBuf>) {
    let exe = match cfg.resolve(&cfg.config.play.benilla) {
        Some(p) => Some(p),
        None => cfg
            .client_dir()
            .and_then(|dir| ["benilla", "benilla.exe"].iter().map(|n| dir.join(n)).find(|p| p.is_file())),
    };
    let profile = match cfg.resolve(&cfg.config.play.profile) {
        Some(p) => Some(p),
        None => {
            let mut tries: Vec<PathBuf> = Vec::new();
            if let Some(dir) = exe.as_deref().and_then(Path::parent) {
                tries.push(dir.join(PROFILE));
                tries.push(dir.join("../src/benilla").join(PROFILE));
            }
            // forge built in `src/forge`, its forge.toml in `target/release`.
            tries.push(cfg.base_dir().join("../../../benilla").join(PROFILE));
            tries.into_iter().map(|p| normalize(&p)).find(|p| p.is_dir())
        }
    };
    (exe, profile)
}

impl Play {
    pub fn new(mangosd: PathBuf, conf: PathBuf, data: PathBuf, game: (Option<PathBuf>, Option<PathBuf>)) -> Self {
        let text = std::fs::read_to_string(&conf).unwrap_or_default();
        let value = |key: &str| crate::servers::realmd::conf_value(&text, key);
        Self {
            bind_ip: value("BindIP").unwrap_or_else(|| "0.0.0.0".into()),
            port: value("WorldServerPort")
                .and_then(|v| v.parse().ok())
                .unwrap_or(8085),
            console: value("Console.Enable").is_none_or(|v| v != "0"),
            mangosd,
            conf,
            data,
            exe: game.0,
            profile: game.1,
            world: WorldState::Stopped,
            server: None,
            listening: false,
            checked: None,
            stop_asked: None,
            server_log: Vec::new(),
            started_at: None,
            restart: false,
            state: PlayState::Idle,
            game: None,
            since: None,
            game_log: Vec::new(),
            game_stop_asked: None,
            asking: None,
            login: None,
            enter: None,
        }
    }

    /// The server is up (forge's or another mangosd).
    pub fn world_up(&self) -> bool {
        matches!(self.world, WorldState::Running | WorldState::External)
    }

    pub fn start_world(&mut self) {
        if self.server.is_some() {
            return;
        }
        if port_in_use(&self.bind_ip, self.port) {
            self.listening = true;
            self.world = WorldState::External;
            return;
        }
        // From its own folder: the conf's relative folders mean what they always do.
        let dir = self.mangosd.parent().unwrap_or(Path::new("."));
        // `server shutdown 0` saves players; with the console off, SIGTERM (macOS) does.
        let stop_by = if self.console {
            StopBy::Console("server shutdown 0")
        } else {
            StopBy::Terminate
        };
        match Process::start(&self.mangosd, &self.conf, dir, None, Some(READY_LINE), stop_by) {
            Ok(p) => {
                info!("forge: mangosd starting (port {})", self.port);
                self.server = Some(p);
                self.world = WorldState::Starting;
                self.checked = None;
            }
            Err(e) => {
                self.world =
                    WorldState::Crashed(format!("starting {}: {e}", self.mangosd.display()))
            }
        }
    }

    pub fn stop_world(&mut self) {
        let Some(p) = self.server.as_mut() else {
            return;
        };
        p.request_stop();
        self.stop_asked = Some(Instant::now());
        self.world = WorldState::Stopping;
        self.checked = None;
    }

    /// Stop the server and start it again (so it reads the world database afresh).
    pub fn restart_world(&mut self) {
        if self.server.is_some() {
            self.restart = true;
            self.stop_world();
        } else {
            self.start_world();
        }
    }

    /// Whether the mangosd forge started has yet to read changes forge made since.
    pub fn stale(&self, db: &Db) -> bool {
        self.world == WorldState::Running && self.started_at.is_some_and(|at| at != db.edits)
    }

    /// The game is open, opening, or about to be.
    pub fn playing(&self) -> bool {
        self.game.is_some() || self.state == PlayState::Waiting || self.asking.is_some()
    }

    /// Something of forge's own is running that Restart would restart: its mangosd or the game.
    pub fn can_restart(&self) -> bool {
        self.server.is_some() || self.playing()
    }

    /// ▶ Play: start what's off, then wait for it ([`drive`] opens the game).
    pub fn press(&mut self, realmd: &mut Realmd, cfg: &ForgeConfig) {
        if self.playing() {
            return;
        }
        self.login = game_login(cfg);
        self.enter = None;
        self.wait_for_servers(false, realmd);
    }

    /// Restart: the game closes, mangosd starts again (so it reads the world as it is now) and
    /// the game opens again, as the character that is in the world now. Who that is must be
    /// read while the server still knows, so nothing stops until [`drive`] has heard.
    pub fn restart(&mut self, realmd: &mut Realmd, cfg: &ForgeConfig) {
        if !self.can_restart() || self.asking.is_some() {
            return;
        }
        self.login = game_login(cfg);
        self.enter = None;
        if self.game.is_some() && self.game_stop_asked.is_none() {
            let account = self.login.as_ref().map(|(a, _)| a.clone());
            self.asking = Some((Mutex::new(who_is_in(cfg, account)), Instant::now()));
        } else {
            self.restart_now(realmd);
        }
    }

    /// Close the game, restart the server and wait for it.
    fn restart_now(&mut self, realmd: &mut Realmd) {
        self.close_game();
        self.wait_for_servers(true, realmd);
    }

    /// Stop: the game closes and both servers stop (the ones forge started; one started
    /// outside forge is left alone).
    pub fn stop_all(&mut self, realmd: &mut Realmd) {
        self.asking = None;
        self.enter = None;
        self.restart = false;
        self.close_game();
        if self.state != PlayState::Running {
            self.state = PlayState::Idle;
        }
        if self.server.is_some() && self.world != WorldState::Stopping {
            self.stop_world();
        }
        realmd.stop();
    }

    fn close_game(&mut self) {
        if let (Some(g), None) = (self.game.as_mut(), self.game_stop_asked) {
            g.request_stop();
            self.game_stop_asked = Some(Instant::now());
        }
    }

    /// Start what's off (restarting forge's server if asked), then wait for both servers.
    fn wait_for_servers(&mut self, restart: bool, realmd: &mut Realmd) {
        if self.exe.is_none() {
            self.state = PlayState::Failed(
                "benilla wasn't found in the client folder ([play] benilla in forge.toml)".into(),
            );
            return;
        }
        realmd.ensure_running();
        if restart && self.server.is_some() {
            self.restart = true;
            if self.world != WorldState::Stopping {
                self.stop_world();
            }
        } else if matches!(self.world, WorldState::Stopped | WorldState::Crashed(_)) {
            self.start_world();
        }
        self.state = PlayState::Waiting;
        self.since = Some(Instant::now());
    }

    pub fn server_log(&self, n: usize) -> Vec<String> {
        match &self.server {
            Some(p) => p.tail(n),
            None => self.server_log.iter().rev().take(n).rev().cloned().collect(),
        }
    }

    pub fn game_log(&self, n: usize) -> Vec<String> {
        match &self.game {
            Some(p) => p.tail(n),
            None => self.game_log.iter().rev().take(n).rev().cloned().collect(),
        }
    }
}

/// What benilla remembers of the server's creatures, items and quests is as they were; forge
/// may have changed them. Only ever a folder named `cache` inside one named `benilla-config`.
fn clear_cache(profile: &Path) {
    let cache = profile.join("cache");
    if profile.file_name().is_some_and(|n| n == PROFILE) && cache.is_dir() {
        if let Err(e) = std::fs::remove_dir_all(&cache) {
            warn!("forge: benilla's cache {} wasn't emptied: {e}", cache.display());
        }
    }
}

/// benilla as you'd run it: the client's data and its own profile. With a login from
/// forge.toml it logs in by itself, and after a Restart it enters the world as the character
/// that was in it.
fn launch(play: &Play) -> Result<Process, String> {
    let exe = play.exe.as_deref().ok_or("benilla wasn't found")?;
    if let Some(profile) = &play.profile {
        clear_cache(profile);
    }
    let mut cmd = Command::new(exe);
    // forge's own environment points the engine at its start map; benilla gets none of it.
    cmd.env("WOW_DATA", &play.data)
        .env_remove("WOW_MAP")
        .env_remove("WOW_HOST")
        .env_remove("BENILLA_HOME");
    if let Some((account, password)) = &play.login {
        cmd.env("WOW_USER", account).env("WOW_PASS", password);
    }
    match &play.enter {
        Some(character) => cmd.env("WOW_CHAR", character),
        None => cmd.env_remove("WOW_CHAR"),
    };
    let dir = exe.parent().unwrap_or(Path::new("."));
    Process::spawn(cmd, exe, dir, None, None, StopBy::Terminate)
        .map_err(|e| format!("starting {}: {e}", exe.display()))
}

/// Follow mangosd (process and port), the game, and ▶ Play's and Restart's waits.
fn drive(mut live: ResMut<Play>, mut realmd: ResMut<Realmd>, db: Res<Db>) {
    let live = &mut *live;
    // Restart: once it is known who is in the world (or that can't be read), go on.
    if let Some((rx, since)) = &live.asking {
        let heard = match rx.lock().unwrap_or_else(|e| e.into_inner()).try_recv() {
            Ok(who) => Some(who),
            Err(TryRecvError::Empty) if since.elapsed() < WHO_WAIT => None,
            Err(_) => Some(None),
        };
        if let Some(who) = heard {
            live.asking = None;
            live.enter = who;
            live.restart_now(&mut realmd);
        }
    }
    let soon = matches!(live.world, WorldState::Starting | WorldState::Stopping)
        || live.state == PlayState::Waiting;
    let due = live
        .checked
        .is_none_or(|t| t.elapsed() >= if soon { CHECK_SOON } else { CHECK_EVERY });
    if due {
        live.checked = Some(Instant::now());
        live.listening = port_in_use(&live.bind_ip, live.port);
    }

    // The server.
    if let Some(p) = live.server.as_mut() {
        if let Some(status) = p.exited() {
            live.server_log = p.tail(LOG_LINES);
            let error = p.last_error();
            live.server = None;
            live.stop_asked = None;
            live.started_at = None;
            live.world = if live.world == WorldState::Stopping {
                WorldState::Stopped
            } else {
                WorldState::Crashed(match error {
                    Some(e) => format!("mangosd exited ({status}): {e}"),
                    None => format!("mangosd exited ({status}); see its output"),
                })
            };
            live.checked = None;
            if std::mem::take(&mut live.restart) && live.world == WorldState::Stopped {
                live.start_world();
            }
        } else {
            if live.world == WorldState::Starting && p.ready.load(std::sync::atomic::Ordering::Relaxed)
            {
                live.world = WorldState::Running;
            }
            // What it read is the database as it was when it began loading.
            if live.world == WorldState::Starting || live.started_at.is_none() {
                live.started_at.get_or_insert(db.edits);
            }
            if live.stop_asked.is_some_and(|t| t.elapsed() > STOP_WAIT) {
                warn!("forge: mangosd didn't stop in time; ending it");
                p.kill();
            }
        }
    } else {
        live.world = match (&live.world, live.listening) {
            (_, true) => WorldState::External,
            (WorldState::Crashed(e), false) => WorldState::Crashed(e.clone()),
            _ => WorldState::Stopped,
        };
    }

    // The game.
    if let Some(g) = live.game.as_mut() {
        let Some(status) = g.exited() else {
            if live.game_stop_asked.is_some_and(|t| t.elapsed() > GAME_STOP_WAIT) {
                warn!("forge: benilla didn't close in time; ending it");
                g.kill();
            }
            return;
        };
        live.game_log = g.tail(LOG_LINES);
        live.game = None;
        let asked = live.game_stop_asked.take().is_some();
        // A restart is already waiting for the servers: the game opens again below.
        if live.state != PlayState::Waiting {
            live.state = if status.success() || asked {
                PlayState::Idle
            } else {
                PlayState::Failed(format!("benilla exited ({status}); see its output"))
            };
        }
    }
    if live.state != PlayState::Waiting {
        return;
    }
    let fail = match (&live.world, &realmd.state) {
        (_, LoginState::Crashed(e)) => Some(format!("the login server didn't start: {e}")),
        (WorldState::Crashed(e), _) => Some(format!("the server didn't start: {e}")),
        (WorldState::Stopped, _) => Some("the server was stopped".into()),
        (WorldState::Stopping, _) if !live.restart => Some("the server was stopped".into()),
        (_, LoginState::Stopped) if realmd.missing().is_some() => Some(format!(
            "the login server is off and forge can't start it: {}",
            realmd.missing().unwrap_or_default()
        )),
        (_, LoginState::Stopped | LoginState::Stopping) => {
            Some("the login server was stopped".into())
        }
        _ if live.since.is_some_and(|t| t.elapsed() > WAIT_LIMIT) => {
            Some("the servers took too long to start".into())
        }
        _ => None,
    };
    if let Some(why) = fail {
        live.state = PlayState::Failed(why);
        return;
    }
    if !live.world_up() || !realmd.up() {
        return;
    }
    match launch(live) {
        Ok(g) => {
            info!("forge: benilla started");
            live.game = Some(g);
            live.enter = None;
            live.state = PlayState::Running;
        }
        Err(e) => live.state = PlayState::Failed(e),
    }
}

/// What forge started goes when forge closes: benilla, then mangosd (players saved).
fn stop_on_exit(mut exits: MessageReader<AppExit>, mut live: ResMut<Play>) {
    if exits.read().count() == 0 {
        return;
    }
    if let Some(mut g) = live.game.take() {
        info!("forge: closing benilla");
        g.stop_blocking(Duration::from_secs(5));
    }
    if let Some(mut p) = live.server.take() {
        info!("forge: stopping mangosd");
        p.stop_blocking(STOP_WAIT);
    }
}

// ---------------------------------------------------------------------------------------------
// The interface.

/// The server's state in words, and the tone to say it in.
pub(crate) fn world_text(state: &WorldState) -> (String, &'static str) {
    match state {
        WorldState::Stopped => ("Stopped".into(), "weak"),
        WorldState::Starting => ("Starting (loading the world)…".into(), "warn"),
        WorldState::Running => ("Running".into(), "ok"),
        WorldState::External => ("Running (started outside forge)".into(), "ok"),
        WorldState::Stopping => ("Stopping (saving players)…".into(), "warn"),
        WorldState::Crashed(e) => (format!("Stopped: {e}"), "bad"),
    }
}

/// The status bar's piece: its text and tone, when there is something to say.
pub fn status(live: &Play, db: &Db) -> Option<(&'static str, &'static str)> {
    Some(match &live.world {
        WorldState::Stopped => return None,
        WorldState::Starting => ("Server starting…", "warn"),
        WorldState::Running if live.stale(db) => ("Server up: restart it to see the latest edits", "amber"),
        WorldState::Running | WorldState::External => ("Server up", "ok"),
        WorldState::Stopping => ("Server stopping…", "warn"),
        WorldState::Crashed(_) => ("Server stopped unexpectedly", "bad"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_port_and_console_from_the_conf() {
        let dir = crate::testing::temp_dir("live-conf");
        let conf = dir.join("mangosd.conf");
        std::fs::write(
            &conf,
            "# WorldServerPort = 1\nWorldServerPort = 8095\nBindIP = \"127.0.0.1\"\nConsole.Enable = 0\n",
        )
        .unwrap();
        let l = Play::new(dir.join("mangosd"), conf, dir.join("Data"), (None, None));
        assert_eq!(l.port, 8095);
        assert_eq!(l.bind_ip, "127.0.0.1");
        assert!(!l.console);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_restart_comes_back_as_the_character_that_was_in() {
        let on = |list: &[(&str, &str)]| list.iter().map(|(a, c)| (a.to_string(), c.to_string())).collect::<Vec<_>>();
        // With the game's account known: its character, whoever else is on.
        assert_eq!(pick_character(on(&[("BOB", "Bobby"), ("ALICE", "Thrall")]), Some("alice")), Some("Thrall".into()));
        assert_eq!(pick_character(on(&[("BOB", "Bobby")]), Some("alice")), None);
        // Without: only when there is no doubt.
        assert_eq!(pick_character(on(&[("BOB", "Bobby")]), None), Some("Bobby".into()));
        assert_eq!(pick_character(on(&[("BOB", "Bobby"), ("ALICE", "Thrall")]), None), None);
        assert_eq!(pick_character(Vec::new(), None), None);
    }

    #[test]
    fn only_benillas_own_cache_is_emptied() {
        let dir = crate::testing::temp_dir("play-cache");
        let profile = dir.join(PROFILE);
        std::fs::create_dir_all(profile.join("cache").join("realm")).unwrap();
        std::fs::write(profile.join("config.toml"), "x").unwrap();
        std::fs::create_dir_all(dir.join("other").join("cache")).unwrap();
        clear_cache(&profile);
        clear_cache(&dir.join("other"));
        assert!(!profile.join("cache").exists() && profile.join("config.toml").is_file());
        assert!(dir.join("other").join("cache").is_dir(), "a folder that isn't benilla's is left alone");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
