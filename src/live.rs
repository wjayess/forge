//! ▶ Live: benilla on the real server, as you'd start it yourself.
//!
//! It starts the login server and the real mangosd if they're off, waits for both, then runs
//! benilla with the real client's `Data`, its own profile (no `BENILLA_HOME`, `WOW_HOST` or
//! `WOW_MAP` from forge), so it logs in to whatever realm that profile names.
//!
//! The real mangosd is run from its own folder with its own conf, unchanged; forge writes no file
//! for it. One started outside forge (something holds its `WorldServerPort`) is left alone. forge
//! stops the one it started when it closes (`server shutdown 0` on its console, which saves
//! players; SIGTERM when the conf turns the console off), and closes the benilla it started.
//! Neither needs to be remembered across a crash: mangosd stops by itself when its console (forge)
//! goes, and benilla is left alone.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::play::{Play, PlayState};
use crate::process::{port_in_use, Process, StopBy, LOG_LINES};
use crate::realmd::{LoginState, Realmd};

pub struct LivePlugin;

impl Plugin for LivePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, drive)
            .add_systems(Last, stop_on_exit);
    }
}

/// How long ▶ Live waits for the servers.
const WAIT_LIMIT: Duration = Duration::from_secs(300);
/// How long a stop waits before ending it (as the test realm's).
const STOP_WAIT: Duration = crate::testrealm::STOP_WAIT;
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

#[derive(Resource)]
pub struct Live {
    /// The real mangosd and its conf.
    pub mangosd: PathBuf,
    pub conf: PathBuf,
    /// The real client's `Data`.
    pub data: PathBuf,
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
    /// benilla on the real server.
    pub state: PlayState,
    game: Option<Process>,
    since: Option<Instant>,
    game_log: Vec<String>,
}

impl Live {
    pub fn new(mangosd: PathBuf, conf: PathBuf, data: PathBuf) -> Self {
        let text = std::fs::read_to_string(&conf).unwrap_or_default();
        let value = |key: &str| crate::realmd::conf_value(&text, key);
        Self {
            bind_ip: value("BindIP").unwrap_or_else(|| "0.0.0.0".into()),
            port: value("WorldServerPort")
                .and_then(|v| v.parse().ok())
                .unwrap_or(8085),
            console: value("Console.Enable").is_none_or(|v| v != "0"),
            mangosd,
            conf,
            data,
            world: WorldState::Stopped,
            server: None,
            listening: false,
            checked: None,
            stop_asked: None,
            server_log: Vec::new(),
            state: PlayState::Idle,
            game: None,
            since: None,
            game_log: Vec::new(),
        }
    }

    /// The real realm is up (forge's or another mangosd).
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
                info!("forge: real mangosd starting (port {})", self.port);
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

    /// ▶ Live's press: start what's off, then wait for it ([`drive`] launches benilla).
    pub fn press(&mut self, play: &Play, realmd: &mut Realmd) {
        if self.game.is_some() || self.state == PlayState::Waiting {
            return;
        }
        if play.exe.is_none() {
            self.state = PlayState::Failed(
                "benilla wasn't found in the client folder ([play] benilla in forge.toml)".into(),
            );
            return;
        }
        realmd.ensure_running();
        if matches!(self.world, WorldState::Stopped | WorldState::Crashed(_)) {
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

/// benilla as you'd run it: the real client data and its own profile.
fn launch(live: &Live, play: &Play) -> Result<Process, String> {
    let exe = play.exe.as_deref().ok_or("benilla wasn't found")?;
    let mut cmd = Command::new(exe);
    // forge's own environment points the engine at its start map and (for a sandbox-reading
    // forge) other data; benilla gets none of it.
    cmd.env("WOW_DATA", &live.data)
        .env_remove("WOW_MAP")
        .env_remove("WOW_HOST")
        .env_remove("BENILLA_HOME");
    let dir = exe.parent().unwrap_or(Path::new("."));
    Process::spawn(cmd, exe, dir, None, None, StopBy::Terminate)
        .map_err(|e| format!("starting {}: {e}", exe.display()))
}

/// Follow the real mangosd (process and port) and ▶ Live's wait.
fn drive(mut live: ResMut<Live>, realmd: Res<Realmd>, play: Res<Play>) {
    let live = &mut *live;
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
            live.world = if live.world == WorldState::Stopping {
                WorldState::Stopped
            } else {
                WorldState::Crashed(match error {
                    Some(e) => format!("mangosd exited ({status}): {e}"),
                    None => format!("mangosd exited ({status}); see its output"),
                })
            };
            live.checked = None;
        } else {
            if live.world == WorldState::Starting && p.ready.load(std::sync::atomic::Ordering::Relaxed)
            {
                live.world = WorldState::Running;
            }
            if live.stop_asked.is_some_and(|t| t.elapsed() > STOP_WAIT) {
                warn!("forge: the real mangosd didn't stop in time; ending it");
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
        if let Some(status) = g.exited() {
            live.game_log = g.tail(LOG_LINES);
            live.game = None;
            live.state = if status.success() {
                PlayState::Idle
            } else {
                PlayState::Failed(format!("benilla exited ({status}); see its output"))
            };
        }
        return;
    }
    if live.state != PlayState::Waiting {
        return;
    }
    let fail = match (&live.world, &realmd.state) {
        (_, LoginState::Crashed(e)) => Some(format!("the login server didn't start: {e}")),
        (WorldState::Crashed(e), _) => Some(format!("the real server didn't start: {e}")),
        (WorldState::Stopped | WorldState::Stopping, _) => {
            Some("the real server was stopped".into())
        }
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
    match launch(live, &play) {
        Ok(g) => {
            info!("forge: benilla started on the real server");
            live.game = Some(g);
            live.state = PlayState::Running;
        }
        Err(e) => live.state = PlayState::Failed(e),
    }
}

/// What forge started goes when forge closes: benilla, then the real mangosd (players saved).
fn stop_on_exit(mut exits: MessageReader<AppExit>, mut live: ResMut<Live>) {
    if exits.read().count() == 0 {
        return;
    }
    if let Some(mut g) = live.game.take() {
        info!("forge: closing benilla (real server)");
        g.stop_blocking(Duration::from_secs(5));
    }
    if let Some(mut p) = live.server.take() {
        info!("forge: stopping the real mangosd");
        p.stop_blocking(STOP_WAIT);
    }
}

// ---------------------------------------------------------------------------------------------
// The interface.

/// The real server's state in words, and the tone to say it in.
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
pub fn status(live: &Live) -> Option<(&'static str, &'static str)> {
    Some(match &live.world {
        WorldState::Stopped => return None,
        WorldState::Starting => ("Real server starting…", "warn"),
        WorldState::Running | WorldState::External => ("Real server up", "ok"),
        WorldState::Stopping => ("Real server stopping…", "warn"),
        WorldState::Crashed(_) => ("Real server stopped unexpectedly", "bad"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_port_and_console_from_the_conf() {
        let dir = crate::store::tests::temp_dir("live-conf");
        let conf = dir.join("mangosd.conf");
        std::fs::write(
            &conf,
            "# WorldServerPort = 1\nWorldServerPort = 8095\nBindIP = \"127.0.0.1\"\nConsole.Enable = 0\n",
        )
        .unwrap();
        let l = Live::new(dir.join("mangosd"), conf, dir.join("Data"));
        assert_eq!(l.port, 8095);
        assert_eq!(l.bind_ip, "127.0.0.1");
        assert!(!l.console);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
