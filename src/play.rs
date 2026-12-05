//! Play: benilla on the sandbox, logged in to the test realm.
//!
//! ▶ Play starts the login server and the test realm if they're off (offering a restart when the
//! test realm hasn't loaded the latest edits), waits until both are up, then runs benilla with:
//! - `WOW_DATA` = the sandbox's `client/Data` (the hard-linked client, plus forge's changes);
//! - `WOW_HOST` = this machine's realmd (for this run only; benilla never saves it);
//! - `BENILLA_HOME` = `forge-sandbox/benilla-config`, the sandbox's own benilla profile.
//!
//! The profile is copied from the real one the first time (settings, key bindings, account name;
//! not the cache or diagnostics), and before every launch its `realmName` is set to the test
//! realm and its template cache is emptied, so edited creatures, items and quests show as they
//! are now. The real profile is never touched. forge closes the benilla it started when it closes
//! (the test realm goes with it anyway).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::egui;

use crate::config::{normalize, ForgeConfig};
use crate::copy::copy_icon;
use crate::db::Db;
use crate::process::{Process, StopBy, LOG_LINES};
use crate::realmd::{LoginState, Realmd};
use crate::sandbox::SandboxSetup;
use crate::testrealm::{RealmState, TestRealm};

pub struct PlayPlugin;

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, drive)
            .add_systems(Last, stop_on_exit);
    }
}

/// How long Play waits for the servers (the first start copies the characters database).
const WAIT_LIMIT: Duration = Duration::from_secs(300);
/// The profile's folder name, benilla's own.
const PROFILE: &str = "benilla-config";
/// What the first copy of the profile leaves out: the real realms' caches and dev output.
const NOT_COPIED: &[&str] = &["cache", "Diagnostics", ".DS_Store"];

#[derive(Clone, Debug, PartialEq)]
pub enum PlayState {
    Idle,
    /// Waiting for realmd and the test realm.
    Waiting,
    Running,
    Failed(String),
}

#[derive(Resource)]
pub struct Play {
    pub state: PlayState,
    /// The benilla program, when found.
    pub exe: Option<PathBuf>,
    /// The real profile the sandbox's is copied from, when found.
    pub seed: Option<PathBuf>,
    process: Option<Process>,
    since: Option<Instant>,
    /// The test realm hasn't loaded the latest edits: ask before playing.
    pub ask_restart: bool,
    last_log: Vec<String>,
}

impl Play {
    pub fn new(cfg: &ForgeConfig) -> Self {
        let exe = match cfg.resolve(&cfg.config.play.benilla) {
            Some(p) => Some(p),
            None => cfg.client_dir().and_then(|dir| {
                ["benilla", "benilla.exe"]
                    .iter()
                    .map(|n| dir.join(n))
                    .find(|p| p.is_file())
            }),
        };
        let seed = match cfg.resolve(&cfg.config.play.profile) {
            Some(p) => Some(p),
            None => {
                let base = cfg.base_dir();
                let mut tries: Vec<PathBuf> = Vec::new();
                tries.extend(
                    exe.as_deref()
                        .and_then(Path::parent)
                        .map(|d| d.join(PROFILE)),
                );
                // forge.toml installed in WoWServer/forge, or in the source tree src/forge.
                tries.push(base.join("../src/benilla").join(PROFILE));
                tries.push(base.join("../benilla").join(PROFILE));
                tries
                    .into_iter()
                    .map(|p| normalize(&p))
                    .find(|p| p.is_dir())
            }
        };
        Self {
            state: PlayState::Idle,
            exe,
            seed,
            process: None,
            since: None,
            ask_restart: false,
            last_log: Vec::new(),
        }
    }

    /// The ▶ Play button's press.
    pub fn press(&mut self, realm: &mut TestRealm, realmd: &mut Realmd, db: &mut Db) {
        if self.process.is_some() || self.state == PlayState::Waiting {
            return;
        }
        if realm.state == RealmState::Running && realm.changes > 0 {
            self.ask_restart = true;
            return;
        }
        self.go(false, realm, realmd, db);
    }

    /// Start whatever server is off (restarting the test realm if asked), then wait for them.
    pub fn go(&mut self, restart: bool, realm: &mut TestRealm, realmd: &mut Realmd, db: &mut Db) {
        self.ask_restart = false;
        if self.exe.is_none() {
            self.state = PlayState::Failed(
                "benilla wasn't found in the client folder ([play] benilla in forge.toml)".into(),
            );
            return;
        }
        realmd.ensure_running();
        if restart {
            realm.restart(db);
        } else if !realm.busy() {
            realm.start(db);
        }
        self.state = PlayState::Waiting;
        self.since = Some(Instant::now());
    }

    pub fn log(&self, n: usize) -> Vec<String> {
        match &self.process {
            Some(p) => p.tail(n),
            None => self.last_log.iter().rev().take(n).rev().cloned().collect(),
        }
    }
}

/// The sandbox's profile folder.
pub fn profile_dir(setup: &SandboxSetup) -> PathBuf {
    setup.root.join(PROFILE)
}

/// benilla's output.
pub fn log_path(setup: &SandboxSetup) -> PathBuf {
    setup.root.join("benilla.log")
}

/// Copy `from` into `to` (made fresh), leaving out [`NOT_COPIED`]. Plain copies, not links:
/// benilla rewrites these files.
fn copy_profile(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if NOT_COPIED.iter().any(|n| name.to_str() == Some(*n)) {
            continue;
        }
        let target = to.join(&name);
        if entry.file_type()?.is_dir() {
            copy_profile(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// `config.toml`'s text with `[cvars] realmName` set to `realm`, everything else kept.
pub fn with_realm_name(text: &str, realm: &str) -> Result<String, String> {
    let mut doc: toml::Table = if text.trim().is_empty() {
        toml::Table::new()
    } else {
        text.parse().map_err(|e| format!("config.toml: {e}"))?
    };
    let cvars = doc
        .entry("cvars")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    let Some(cvars) = cvars.as_table_mut() else {
        return Err("config.toml: [cvars] isn't a table".into());
    };
    cvars.insert("realmName".into(), toml::Value::String(realm.into()));
    let body = toml::to_string(&doc).map_err(|e| e.to_string())?;
    // benilla's header, kept: the file is still the client's.
    let header: String = text
        .lines()
        .take_while(|l| l.starts_with('#'))
        .map(|l| format!("{l}\n"))
        .collect();
    Ok(header + &body)
}

/// Make the sandbox's profile ready for a launch on the test realm.
fn prepare_profile(setup: &SandboxSetup, seed: Option<&Path>) -> Result<PathBuf, String> {
    let profile = profile_dir(setup);
    if !profile.is_dir() {
        match seed {
            Some(seed) => {
                info!("forge: copying the benilla profile from {}", seed.display());
                copy_profile(seed, &profile).map_err(|e| {
                    let _ = std::fs::remove_dir_all(&profile);
                    format!("copying the benilla profile from {}: {e}", seed.display())
                })?;
            }
            None => std::fs::create_dir_all(&profile).map_err(|e| e.to_string())?,
        }
    }
    let config = profile.join("config.toml");
    let text = std::fs::read_to_string(&config).unwrap_or_default();
    let text = with_realm_name(&text, &setup.test_realm)?;
    crate::store::replace_file(&config, text.as_bytes()).map_err(|e| e.to_string())?;
    // Cached templates are the test realm's as they were; forge's edits may have changed them.
    let cache = profile.join("cache");
    if cache.is_dir() {
        std::fs::remove_dir_all(&cache).map_err(|e| format!("{}: {e}", cache.display()))?;
    }
    Ok(profile)
}

fn launch(play: &Play, setup: &SandboxSetup, realmd: &Realmd) -> Result<Process, String> {
    let exe = play.exe.as_deref().ok_or("benilla wasn't found")?;
    let profile = prepare_profile(setup, play.seed.as_deref())?;
    let mut cmd = Command::new(exe);
    cmd.env("WOW_DATA", setup.client_mirror())
        .env("WOW_HOST", format!("127.0.0.1:{}", realmd.port))
        .env("BENILLA_HOME", &profile)
        // forge's own start map, which benilla would take as its own.
        .env_remove("WOW_MAP");
    let dir = exe.parent().unwrap_or(Path::new("."));
    Process::spawn(
        cmd,
        exe,
        dir,
        Some(&log_path(setup)),
        None,
        StopBy::Terminate,
    )
    .map_err(|e| format!("starting {}: {e}", exe.display()))
}

fn drive(
    mut play: ResMut<Play>,
    realm: Res<TestRealm>,
    realmd: Res<Realmd>,
    setup: Option<Res<SandboxSetup>>,
) {
    let play = &mut *play;
    if let Some(p) = play.process.as_mut() {
        if let Some(status) = p.exited() {
            play.last_log = p.tail(LOG_LINES);
            play.process = None;
            play.state = if status.success() {
                PlayState::Idle
            } else {
                PlayState::Failed(format!("benilla exited ({status}); see its output"))
            };
        }
        return;
    }
    if play.state != PlayState::Waiting {
        return;
    }
    let fail = match (&realm.state, &realmd.state) {
        (_, LoginState::Crashed(e)) => Some(format!("the login server didn't start: {e}")),
        (RealmState::Crashed(e), _) => Some(format!("the test realm didn't start: {e}")),
        (RealmState::Stopped, _) if realm.missing.is_some() => {
            Some("the test realm isn't set up yet: see Server › Servers…".into())
        }
        (RealmState::Stopped, _) => Some("the test realm was stopped".into()),
        (_, LoginState::Stopped) if realmd.missing().is_some() => Some(format!(
            "the login server is off and forge can't start it: {}",
            realmd.missing().unwrap_or_default()
        )),
        (_, LoginState::Stopped | LoginState::Stopping) => {
            Some("the login server was stopped".into())
        }
        _ if play.since.is_some_and(|t| t.elapsed() > WAIT_LIMIT) => {
            Some("the servers took too long to start".into())
        }
        _ => None,
    };
    if let Some(why) = fail {
        play.state = PlayState::Failed(why);
        return;
    }
    if realm.state != RealmState::Running || !realmd.up() {
        return;
    }
    let Some(setup) = setup.as_deref() else {
        play.state = PlayState::Failed("no sandbox".into());
        return;
    };
    match launch(play, setup, &realmd) {
        Ok(p) => {
            info!("forge: benilla started on the test realm");
            play.process = Some(p);
            play.state = PlayState::Running;
        }
        Err(e) => play.state = PlayState::Failed(e),
    }
}

/// The benilla forge started goes when forge closes.
fn stop_on_exit(mut exits: MessageReader<AppExit>, mut play: ResMut<Play>) {
    if exits.read().count() == 0 {
        return;
    }
    if let Some(mut p) = play.process.take() {
        info!("forge: closing benilla");
        p.stop_blocking(Duration::from_secs(5));
    }
}

// ---------------------------------------------------------------------------------------------
// The interface.

/// The ▶ Sandbox button, at the right of the menu bar.
pub fn button(
    ui: &mut egui::Ui,
    play: &mut Play,
    realm: &mut TestRealm,
    realmd: &mut Realmd,
    db: &mut Db,
) {
    let ready = db.sandbox_ready();
    match &play.state {
        PlayState::Waiting => {
            ui.add_enabled(false, egui::Button::new("Starting servers…"));
            ui.spinner();
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        PlayState::Running => {
            ui.add_enabled(false, egui::Button::new("▶ Sandbox"))
                .on_disabled_hover_text("benilla is running on the test realm");
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        PlayState::Idle | PlayState::Failed(_) => {
            let mut b = ui
                .add_enabled(ready, egui::Button::new("▶ Sandbox"))
                .on_disabled_hover_text("Create the sandbox first (Server › Sandbox…)");
            b = match &play.state {
                PlayState::Failed(e) => b.on_hover_text(format!("Last try: {e}")),
                _ => b.on_hover_text(
                    "Play the sandbox in benilla, on the test realm (its own client data and \
                     profile). Starts the login server and the test realm if they're off.",
                ),
            };
            if b.clicked() {
                play.press(realm, realmd, db);
            }
            if let PlayState::Failed(e) = &play.state {
                ui.colored_label(egui::Color32::from_rgb(240, 110, 110), "⚠")
                    .on_hover_text(e);
            }
        }
    }
}

/// The question when the test realm hasn't loaded the latest edits.
pub fn restart_prompt(
    ctx: &egui::Context,
    play: &mut Play,
    realm: &mut TestRealm,
    realmd: &mut Realmd,
    db: &mut Db,
) {
    if !play.ask_restart {
        return;
    }
    // Esc = Cancel.
    if crate::esc::closes(ctx, egui::Id::new("forge_play_restart")) {
        play.ask_restart = false;
        return;
    }
    egui::Window::new("Play")
        .id(egui::Id::new("forge_play_restart"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(format!(
                "The test realm started before your last {} change(s), so the game won't show \
                 them until it restarts (players on it are saved first).",
                realm.changes
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Restart and play").clicked() {
                    play.go(true, realm, realmd, db);
                }
                if ui.button("Play anyway").clicked() {
                    play.go(false, realm, realmd, db);
                }
                if ui.button("Cancel").clicked() {
                    play.ask_restart = false;
                }
            });
        });
}

/// The Servers window's game section.
pub fn section(ui: &mut egui::Ui, play: &Play, setup: Option<&SandboxSetup>) {
    let (text, color) = match &play.state {
        PlayState::Idle => ("Not running".to_string(), egui::Color32::GRAY),
        PlayState::Waiting => (
            "Waiting for the servers…".to_string(),
            egui::Color32::YELLOW,
        ),
        PlayState::Running => (
            "Running on the test realm".to_string(),
            egui::Color32::from_rgb(120, 220, 120),
        ),
        PlayState::Failed(e) => (e.clone(), egui::Color32::from_rgb(240, 110, 110)),
    };
    ui.horizontal(|ui| {
        ui.label("Status");
        ui.colored_label(color, text);
    });
    let mut paths: Vec<(&str, Option<PathBuf>)> = vec![
        ("benilla", play.exe.clone()),
        ("Profile", setup.map(profile_dir)),
        ("Copied from", play.seed.clone()),
        ("Output", setup.map(log_path)),
    ];
    if play.exe.is_none() {
        ui.colored_label(
            egui::Color32::from_rgb(240, 170, 80),
            "benilla wasn't found in the client folder; set [play] benilla in forge.toml.",
        );
        paths.remove(0);
    }
    for (label, p) in paths {
        if let Some(p) = p {
            ui.horizontal(|ui| {
                ui.label(label);
                let text = p.display().to_string();
                ui.monospace(&text);
                copy_icon(ui, ("play-path", label), text);
            });
        }
    }
    let lines = play.log(LOG_LINES);
    if !lines.is_empty() {
        crate::fields::scroll()
            .id_salt("play_log")
            .stick_to_bottom(true)
            .max_height(140.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for line in lines {
                    ui.monospace(line);
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn realm_name_is_set_and_the_rest_kept() {
        let text = "# benilla local config\n# Managed by the client\n[cvars]\ngxBackend = \"metal\"\nrealmName = \"VMaNGOS\"\n";
        let out = with_realm_name(text, "Forge Test").unwrap();
        assert!(out.starts_with("# benilla local config\n# Managed by the client\n"));
        let t: toml::Table = out.parse().unwrap();
        assert_eq!(t["cvars"]["realmName"].as_str(), Some("Forge Test"));
        assert_eq!(t["cvars"]["gxBackend"].as_str(), Some("metal"));
        // A fresh profile gets the section.
        let t: toml::Table = with_realm_name("", "Forge Test").unwrap().parse().unwrap();
        assert_eq!(t["cvars"]["realmName"].as_str(), Some("Forge Test"));
    }

    #[test]
    fn the_profile_copy_leaves_out_caches() {
        let dir = crate::store::tests::temp_dir("profile");
        let real = dir.join("real");
        std::fs::create_dir_all(real.join("cache/VMaNGOS")).unwrap();
        std::fs::create_dir_all(real.join("bindings")).unwrap();
        std::fs::write(real.join("cache/VMaNGOS/creature.bin"), b"x").unwrap();
        std::fs::write(real.join("bindings/account.txt"), b"keys").unwrap();
        std::fs::write(real.join("config.toml"), b"[cvars]\n").unwrap();
        let copy = dir.join("copy");
        copy_profile(&real, &copy).unwrap();
        assert_eq!(
            std::fs::read(copy.join("bindings/account.txt")).unwrap(),
            b"keys"
        );
        assert!(copy.join("config.toml").is_file());
        assert!(!copy.join("cache").exists());
        // A copy, not a link: changing it leaves the real one alone.
        std::fs::write(copy.join("config.toml"), b"changed").unwrap();
        assert_eq!(
            std::fs::read(real.join("config.toml")).unwrap(),
            b"[cvars]\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
