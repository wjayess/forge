//! The login server (realmd), run from forge so the test realm can be played without starting
//! it by hand.
//!
//! It is the real realmd with the real `realmd.conf`, unchanged, run from its own folder: one
//! realmd serves both the real realm and the test realm. forge writes no file for it.
//!
//! A realmd started outside forge is seen (something holds its port) and left alone: forge only
//! stops one it started, and stops it when forge closes. realmd has no console; it stops on
//! SIGTERM (macOS), or is ended (Windows). Either is safe: it keeps nothing in memory, every login
//! is written to the database at once.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::egui;

use crate::config::normalize;
use crate::copy::copy_icon;
use crate::process::{self, port_in_use, Process, StopBy, LOG_LINES};

pub struct RealmdPlugin;

impl Plugin for RealmdPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, drive)
            .add_systems(Last, stop_on_exit);
    }
}

/// How long a stop waits before ending it.
const STOP_WAIT: Duration = Duration::from_secs(10);
/// How often the port is checked (for a realmd forge didn't start).
const CHECK_EVERY: Duration = Duration::from_secs(3);
/// …and while one is starting or stopping.
const CHECK_SOON: Duration = Duration::from_millis(300);

#[derive(Clone, Debug, PartialEq)]
pub enum LoginState {
    Stopped,
    Starting,
    Running,
    /// Running, started outside forge.
    External,
    Stopping,
    Crashed(String),
}

#[derive(Resource)]
pub struct Realmd {
    /// The program and its conf, when the server folder has them.
    pub exe: Option<PathBuf>,
    pub conf: Option<PathBuf>,
    /// From the conf: `BindIP`, `RealmServerPort`, `LogsDir` (made absolute).
    pub bind_ip: String,
    pub port: u16,
    pub logs_dir: Option<PathBuf>,
    pub state: LoginState,
    process: Option<Process>,
    /// A realmd an earlier forge started and couldn't stop (it crashed, or was killed): its pid.
    /// forge treats it as its own.
    adopted: Option<u32>,
    /// `forge-servers.txt`, where forge notes what it has running ([`process::remember`]).
    records: PathBuf,
    listening: bool,
    checked: Option<Instant>,
    stop_asked: Option<Instant>,
    last_log: Vec<String>,
}

impl Realmd {
    pub fn new(exe: Option<PathBuf>, conf: Option<PathBuf>, records: PathBuf) -> Self {
        let text = conf
            .as_deref()
            .and_then(|c| std::fs::read_to_string(c).ok())
            .unwrap_or_default();
        let value = |key: &str| conf_value(&text, key);
        let dir = exe.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let logs_dir = value("LogsDir").filter(|v| !v.is_empty()).map(|v| {
            let p = PathBuf::from(v);
            match &dir {
                Some(d) if p.is_relative() => normalize(&d.join(p)),
                _ => p,
            }
        });
        let adopted = exe
            .as_deref()
            .and_then(|e| process::leftover(&records, "realmd", e));
        if let Some(pid) = adopted {
            info!("forge: realmd {pid}, left running by an earlier forge, is forge's again");
        }
        Self {
            state: if adopted.is_some() {
                LoginState::Running
            } else {
                LoginState::Stopped
            },
            adopted,
            records,
            exe,
            conf,
            bind_ip: value("BindIP").unwrap_or_else(|| "0.0.0.0".into()),
            port: value("RealmServerPort")
                .and_then(|v| v.parse().ok())
                .unwrap_or(3724),
            logs_dir,
            process: None,
            listening: false,
            checked: None,
            stop_asked: None,
            last_log: Vec::new(),
        }
    }

    /// Whether logins work: forge's or another realmd is up.
    pub fn up(&self) -> bool {
        matches!(self.state, LoginState::Running | LoginState::External)
    }

    /// Why it can't be started from forge, if it can't.
    pub fn missing(&self) -> Option<&'static str> {
        match (&self.exe, &self.conf) {
            (None, _) => Some("No realmd program in the server folder (or its bin/)"),
            (_, None) => Some("No realmd.conf in the server folder (or its etc/)"),
            _ => None,
        }
    }

    /// Whether this realmd is one an earlier forge left running.
    pub fn adopted(&self) -> bool {
        self.adopted.is_some()
    }

    pub fn start(&mut self) {
        if self.process.is_some() || self.adopted.is_some() || self.missing().is_some() {
            return;
        }
        if port_in_use(&self.bind_ip, self.port) {
            self.listening = true;
            self.state = LoginState::External;
            return;
        }
        let (Some(exe), Some(conf)) = (&self.exe, &self.conf) else {
            return;
        };
        // From its own folder: its conf's relative folders ("../logs") mean what they always do.
        let dir = exe.parent().unwrap_or(Path::new("."));
        match Process::start(exe, conf, dir, None, None, StopBy::Terminate) {
            Ok(p) => {
                info!("forge: realmd starting (port {})", self.port);
                process::remember(&self.records, "realmd", p.pid(), exe);
                self.process = Some(p);
                self.state = LoginState::Starting;
                self.checked = None;
            }
            Err(e) => self.state = LoginState::Crashed(format!("starting {}: {e}", exe.display())),
        }
    }

    /// Start it unless one is already up (the test realm's Start).
    pub fn ensure_running(&mut self) {
        if !self.up() && self.state != LoginState::Starting {
            self.start();
        }
    }

    pub fn stop(&mut self) {
        if let Some(p) = self.process.as_mut() {
            p.request_stop();
        } else if let Some(pid) = self.adopted {
            process::terminate_pid(pid);
        } else {
            return;
        }
        self.stop_asked = Some(Instant::now());
        self.state = LoginState::Stopping;
        self.checked = None;
    }

    pub fn log(&self, n: usize) -> Vec<String> {
        match &self.process {
            Some(p) => p.tail(n),
            None => self.last_log.iter().rev().take(n).rev().cloned().collect(),
        }
    }
}

/// `key = value` from a conf's text, unquoted; comments skipped.
pub(crate) fn conf_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
}

/// Follow its process and its port.
fn drive(mut realmd: ResMut<Realmd>) {
    let realmd = &mut *realmd;
    let soon = matches!(realmd.state, LoginState::Starting | LoginState::Stopping);
    let due = realmd
        .checked
        .is_none_or(|t| t.elapsed() >= if soon { CHECK_SOON } else { CHECK_EVERY });
    if due {
        realmd.checked = Some(Instant::now());
        realmd.listening = port_in_use(&realmd.bind_ip, realmd.port);
    }

    if let Some(pid) = realmd.adopted {
        let exe = realmd.exe.clone().unwrap_or_default();
        if due && !process::pid_runs(pid, &exe) {
            realmd.adopted = None;
            realmd.stop_asked = None;
            process::forget(&realmd.records, "realmd");
            realmd.state = if realmd.state == LoginState::Stopping {
                LoginState::Stopped
            } else {
                LoginState::Crashed("the realmd an earlier forge left running stopped".into())
            };
            realmd.checked = None;
            return;
        }
        if realmd.stop_asked.is_some_and(|t| t.elapsed() > STOP_WAIT) {
            warn!("forge: realmd didn't stop in time; ending it");
            process::kill_pid(pid);
        }
        return;
    }

    if let Some(p) = realmd.process.as_mut() {
        if let Some(status) = p.exited() {
            realmd.last_log = p.tail(LOG_LINES);
            realmd.process = None;
            process::forget(&realmd.records, "realmd");
            realmd.stop_asked = None;
            realmd.state = if realmd.state == LoginState::Stopping {
                LoginState::Stopped
            } else {
                LoginState::Crashed(format!("realmd exited ({status}); see its output below"))
            };
            realmd.checked = None;
            return;
        }
        if realmd.state == LoginState::Starting && realmd.listening {
            realmd.state = LoginState::Running;
        }
        if realmd.stop_asked.is_some_and(|t| t.elapsed() > STOP_WAIT) {
            warn!("forge: realmd didn't stop in time; ending it");
            p.kill();
        }
        return;
    }

    realmd.state = match (&realmd.state, realmd.listening) {
        (_, true) => LoginState::External,
        (LoginState::Crashed(e), false) => LoginState::Crashed(e.clone()),
        _ => LoginState::Stopped,
    };
}

/// A realmd forge started goes when forge closes.
fn stop_on_exit(mut exits: MessageReader<AppExit>, mut realmd: ResMut<Realmd>) {
    if exits.read().count() == 0 {
        return;
    }
    if let Some(mut p) = realmd.process.take() {
        info!("forge: stopping realmd");
        p.stop_blocking(STOP_WAIT);
        process::forget(&realmd.records, "realmd");
    }
    if let Some(pid) = realmd.adopted.take() {
        info!("forge: stopping realmd {pid}");
        let exe = realmd.exe.clone().unwrap_or_default();
        process::terminate_pid(pid);
        let until = Instant::now() + STOP_WAIT;
        while process::pid_runs(pid, &exe) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        if process::pid_runs(pid, &exe) {
            process::kill_pid(pid);
        }
        process::forget(&realmd.records, "realmd");
    }
}

// ---------------------------------------------------------------------------------------------
// The interface.

fn state_text(state: &LoginState) -> (String, egui::Color32) {
    let green = egui::Color32::from_rgb(120, 220, 120);
    match state {
        LoginState::Stopped => ("Stopped".into(), egui::Color32::GRAY),
        LoginState::Starting => ("Starting…".into(), egui::Color32::YELLOW),
        LoginState::Running => ("Running".into(), green),
        LoginState::External => ("Running (started outside forge)".into(), green),
        LoginState::Stopping => ("Stopping…".into(), egui::Color32::YELLOW),
        LoginState::Crashed(e) => (
            format!("Stopped: {e}"),
            egui::Color32::from_rgb(240, 110, 110),
        ),
    }
}

/// The Servers window's login server section.
pub fn section(ui: &mut egui::Ui, realmd: &mut Realmd) {
    ui.label(
        "Logs players in and lists the realms, the real one and the test realm alike. forge runs \
         your realmd with its own conf, and stops it when forge closes.",
    );
    ui.add_space(4.0);
    let (mut text, color) = state_text(&realmd.state);
    if realmd.adopted() && realmd.state == LoginState::Running {
        text = "Running (left by an earlier forge; forge stops it as its own)".into();
    }
    ui.horizontal(|ui| {
        ui.label("Status");
        ui.colored_label(color, text);
        ui.label(egui::RichText::new(format!("port {}", realmd.port)).weak());
    });
    ui.horizontal(|ui| {
        let can_start = realmd.missing().is_none()
            && matches!(realmd.state, LoginState::Stopped | LoginState::Crashed(_));
        let mut start = ui.add_enabled(can_start, egui::Button::new("Start"));
        start = match realmd.missing() {
            Some(why) => start.on_disabled_hover_text(why),
            None => start.on_disabled_hover_text("Already running"),
        };
        if start.clicked() {
            realmd.start();
        }
        let ours = matches!(realmd.state, LoginState::Starting | LoginState::Running);
        let stop = ui
            .add_enabled(ours, egui::Button::new("Stop"))
            .on_disabled_hover_text(if realmd.state == LoginState::External {
                "Started outside forge: stop it where it was started"
            } else {
                "Not running"
            });
        if stop.clicked() {
            realmd.stop();
        }
    });
    let paths = [
        ("Conf", realmd.conf.clone()),
        ("Logs folder", realmd.logs_dir.clone()),
    ];
    for (label, p) in paths {
        if let Some(p) = p {
            ui.horizontal(|ui| {
                ui.label(label);
                let text = p.display().to_string();
                ui.monospace(&text);
                copy_icon(ui, ("realmd-path", label), text);
            });
        }
    }
    if realmd.adopted() {
        ui.label(
            egui::RichText::new(
                "Its output went to the forge that started it; its own log is in the logs folder.",
            )
            .weak(),
        );
    } else if realmd.state != LoginState::External {
        let lines = realmd.log(LOG_LINES);
        crate::fields::scroll()
            .id_salt("realmd_log")
            .stick_to_bottom(true)
            .max_height(140.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if lines.is_empty() {
                    ui.label(egui::RichText::new("No output yet.").weak());
                }
                for line in lines {
                    ui.monospace(line);
                }
            });
    }
}

/// The status bar's piece.
pub fn status(ui: &mut egui::Ui, realmd: &Realmd) {
    let (text, color) = match &realmd.state {
        LoginState::Running | LoginState::External => {
            ("Login server up", egui::Color32::from_rgb(120, 220, 120))
        }
        LoginState::Starting => ("Login server starting…", egui::Color32::YELLOW),
        LoginState::Stopping => ("Login server stopping…", egui::Color32::YELLOW),
        LoginState::Stopped => ("Login server off", egui::Color32::GRAY),
        LoginState::Crashed(_) => (
            "Login server stopped unexpectedly",
            egui::Color32::from_rgb(240, 110, 110),
        ),
    };
    ui.separator();
    ui.colored_label(color, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_port_and_folders_from_the_conf() {
        let dir = crate::store::tests::temp_dir("realmd-conf");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let conf = dir.join("realmd.conf");
        std::fs::write(
            &conf,
            "# RealmServerPort = 1\nLogsDir = \"../logs\"\nRealmServerPort = 3725\nBindIP = \"127.0.0.1\"\n",
        )
        .unwrap();
        let r = Realmd::new(
            Some(bin.join("realmd")),
            Some(conf),
            dir.join("forge-servers.txt"),
        );
        assert_eq!(r.port, 3725);
        assert_eq!(r.bind_ip, "127.0.0.1");
        assert_eq!(r.logs_dir, Some(normalize(&dir.join("logs"))));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
