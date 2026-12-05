//! The start screen: forge asks for the client and server folders, inside its own window, before it
//! loads anything else.
//!
//! benilla's engine has to know the client data the moment it starts (it opens the MPQs during
//! startup), and a process can only open its window system once. So setup runs as a light screen of
//! its own, and once both folders check out it saves them to `forge.toml` and relaunches forge
//! straight into the editor. That happens on first run, after a folder goes missing, or from
//! Settings › Change folders….

use std::path::{Path, PathBuf};

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts, EguiPlugin, EguiPrimaryContextPass};

use crate::config::{read_server_conf, ForgeConfig, ServerConf};

// ---------------------------------------------------------------------------------------------
// Folder checks, shared with the editor's startup.

/// What a valid server folder holds.
#[derive(Clone, Debug)]
pub struct ServerFiles {
    pub mangosd: PathBuf,
    pub conf: PathBuf,
    /// The login server and its conf, found the same way (optional: forge can do without).
    pub realmd: Option<PathBuf>,
    pub realmd_conf: Option<PathBuf>,
}

/// The two folders' verdicts.
pub struct Validation {
    /// The client's `Data` folder, or why the client folder won't do.
    pub client: Result<PathBuf, String>,
    pub server: Result<ServerFiles, String>,
}

pub fn validate(cfg: &ForgeConfig) -> Validation {
    Validation {
        client: match cfg.client_dir() {
            Some(d) => check_client(&d),
            None => Err("Not set yet.".into()),
        },
        server: match cfg.server_dir() {
            Some(d) => check_server(&d),
            None => Err("Not set yet.".into()),
        },
    }
}

/// `dir/name`, matching `name` case-insensitively (the client ships `Data`, `dbc.MPQ` and the like
/// in mixed case, and macOS and Windows don't care while Linux does).
fn child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        e.file_name()
            .to_str()
            .filter(|n| n.eq_ignore_ascii_case(name))
            .map(|_| e.path())
    })
}

/// A client folder holds `Data/` with the MPQs, `dbc.MPQ` among them.
pub fn check_client(dir: &Path) -> Result<PathBuf, String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder.", dir.display()));
    }
    let Some(data) = child_ci(dir, "Data").filter(|d| d.is_dir()) else {
        return Err(
            "No Data folder in it. Pick the folder that holds the client's Data folder.".into(),
        );
    };
    if child_ci(&data, "dbc.MPQ").is_none() {
        return Err("Its Data folder has no dbc.MPQ, so it isn't a 1.12 client's.".into());
    }
    Ok(data)
}

/// A server folder holds `mangosd` (`mangosd.exe` on Windows) and `mangosd.conf`, directly or in
/// `bin/` and `etc/`.
pub fn check_server(dir: &Path) -> Result<ServerFiles, String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder.", dir.display()));
    }
    let places = [dir.to_path_buf(), dir.join("bin"), dir.join("etc")];
    let find = |names: &[&str]| {
        places
            .iter()
            .flat_map(|p| names.iter().map(move |n| p.join(n)))
            .find(|f| f.is_file())
    };
    let mangosd = find(&["mangosd", "mangosd.exe"]);
    let conf = find(&["mangosd.conf"]);
    match (mangosd, conf) {
        (Some(mangosd), Some(conf)) => Ok(ServerFiles {
            mangosd,
            conf,
            realmd: find(&["realmd", "realmd.exe"]),
            realmd_conf: find(&["realmd.conf"]),
        }),
        (None, Some(_)) => Err("Found mangosd.conf but no mangosd program.".into()),
        (Some(_), None) => Err("Found mangosd but no mangosd.conf.".into()),
        (None, None) => Err("No mangosd or mangosd.conf in it (or in bin/ and etc/).".into()),
    }
}

/// Start forge again with this config, into the editor or (with `setup`) the start screen.
pub fn relaunch(config_path: &Path, setup: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--config").arg(config_path);
    if setup {
        cmd.arg("--setup");
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------
// The start screen.

#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    Client,
    Server,
}

/// One folder row: what's typed, and its check (redone when the text changes).
struct Field {
    text: String,
    checked_text: Option<String>,
    verdict: Result<String, String>,
}

impl Field {
    fn new(text: String) -> Self {
        Self {
            text,
            checked_text: None,
            verdict: Err(String::new()),
        }
    }
}

#[derive(Resource)]
struct Setup {
    cfg: ForgeConfig,
    client: Field,
    server: Field,
    server_conf: Option<Result<ServerConf, String>>,
    /// A Browse… button was pressed; the main-thread picker answers it next frame.
    browse: Option<Which>,
    error: Option<String>,
}

impl Setup {
    /// The typed text as a folder: relative text is relative to forge.toml, as in the file.
    fn folder(&self, text: &str) -> Option<PathBuf> {
        self.cfg.resolve(text)
    }

    /// Re-check any field whose text changed.
    fn recheck(&mut self) {
        if self.client.checked_text.as_deref() != Some(self.client.text.as_str()) {
            self.client.checked_text = Some(self.client.text.clone());
            self.client.verdict = match self.folder(&self.client.text) {
                None => Err(String::new()),
                Some(d) => check_client(&d).map(|data| {
                    let mpqs = std::fs::read_dir(&data)
                        .map(|rd| {
                            rd.flatten()
                                .filter(|e| {
                                    e.path()
                                        .extension()
                                        .is_some_and(|x| x.eq_ignore_ascii_case("mpq"))
                                })
                                .count()
                        })
                        .unwrap_or(0);
                    format!("Client found: {mpqs} MPQs in {}", data.display())
                }),
            };
        }
        if self.server.checked_text.as_deref() != Some(self.server.text.as_str()) {
            self.server.checked_text = Some(self.server.text.clone());
            self.server_conf = None;
            self.server.verdict = match self.folder(&self.server.text) {
                None => Err(String::new()),
                Some(d) => check_server(&d).map(|files| {
                    self.server_conf = Some(read_server_conf(&files.conf));
                    format!("Server found: {}", files.mangosd.display())
                }),
            };
        }
    }

    fn ready(&self) -> bool {
        self.client.verdict.is_ok() && self.server.verdict.is_ok()
    }
}

/// Runs the start screen until it relaunches forge or the window closes.
pub fn run(cfg: ForgeConfig) -> AppExit {
    let client = cfg.config.client.folder.clone();
    let server = cfg.config.server.folder.clone();
    let mut setup = Setup {
        client: Field::new(client),
        server: Field::new(server),
        server_conf: None,
        browse: None,
        error: cfg
            .error
            .clone()
            .map(|e| format!("forge.toml has an error: {e}")),
        cfg,
    };
    setup.recheck();

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "forge".into(),
                // The editor's size, so the relaunch opens where you were looking.
                resolution: UVec2::new(1600, 900).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(EguiPlugin::default())
        .insert_resource(ClearColor(Color::srgb(0.07, 0.08, 0.10)))
        .insert_resource(setup)
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Camera2d);
        })
        .add_systems(EguiPrimaryContextPass, setup_ui)
        .add_systems(Update, browse)
        .run()
}

/// The system folder picker, on the main thread as macOS requires.
fn browse(_main_thread: NonSendMarker, mut setup: ResMut<Setup>) {
    let Some(which) = setup.browse.take() else {
        return;
    };
    let (title, current) = match which {
        Which::Client => (
            "Select the benilla client folder (the one with Data in it)",
            &setup.client.text,
        ),
        Which::Server => (
            "Select the VMaNGOS server folder (mangosd and mangosd.conf)",
            &setup.server.text,
        ),
    };
    let start = setup
        .folder(current)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| setup.cfg.base_dir());
    let picked = rfd::FileDialog::new()
        .set_title(title)
        .set_directory(start)
        .pick_folder();
    if let Some(dir) = picked {
        let text = setup.cfg.store_path(&dir);
        match which {
            Which::Client => setup.client.text = text,
            Which::Server => setup.server.text = text,
        }
        setup.recheck();
    }
}

const OK: egui::Color32 = egui::Color32::from_rgb(120, 220, 120);
const BAD: egui::Color32 = egui::Color32::from_rgb(240, 120, 110);

fn setup_ui(
    mut contexts: EguiContexts,
    mut setup: ResMut<Setup>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    // Labels aren't selectable anywhere in forge; values have a copy icon instead.
    crate::copy::no_text_selection(&ctx);
    setup.recheck();

    egui::CentralPanel::default().show(&ctx, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.18).max(20.0));
            ui.heading(egui::RichText::new("forge").size(34.0).strong());
            ui.label(
                egui::RichText::new("World editor for VMaNGOS and benilla")
                    .size(15.0)
                    .weak(),
            );
            ui.add_space(24.0);
        });

        // A fixed-width column in the middle of the window.
        let width = 640.0_f32.min(ui.available_width() - 40.0);
        let side = ((ui.available_width() - width) / 2.0).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.label("Before forge can open the world, tell it where your client and server live.");
                ui.add_space(14.0);

                folder_row(
                    ui,
                    &mut setup,
                    Which::Client,
                    "Client folder",
                    "the benilla folder that holds Data/ (e.g. WoWServer/client)",
                );
                ui.add_space(10.0);
                folder_row(
                    ui,
                    &mut setup,
                    Which::Server,
                    "Server folder",
                    "the VMaNGOS folder with mangosd and mangosd.conf (e.g. WoWServer/server)",
                );

                ui.add_space(12.0);
                match &setup.server_conf {
                    Some(Ok(c)) => {
                        let db = format!("{}@{}:{}/{}", c.user, c.host, c.port, c.world_db);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "Database from mangosd.conf: {db}{}",
                                    c.patch.map(|p| format!(", WowPatch {p}")).unwrap_or_default()
                                ))
                                .weak(),
                            );
                            crate::copy::copy_icon(ui, "setup-db", db.clone());
                        });
                    }
                    Some(Err(e)) => {
                        ui.colored_label(BAD, format!("Couldn't read mangosd.conf: {e}"));
                        ui.label(
                            egui::RichText::new(
                                "forge will still open; set the database by hand under Server › Database connection…",
                            )
                            .weak(),
                        );
                    }
                    None => {}
                }

                if let Some(e) = &setup.error {
                    ui.add_space(8.0);
                    ui.colored_label(BAD, e.as_str());
                }

                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    let go = ui.add_enabled(
                        setup.ready(),
                        egui::Button::new(egui::RichText::new("Continue").size(16.0))
                            .min_size(egui::vec2(140.0, 32.0)),
                    );
                    if go.clicked() {
                        match finish(&mut setup) {
                            Ok(()) => {
                                exit.write(AppExit::Success);
                            }
                            Err(e) => setup.error = Some(e),
                        }
                    }
                    if ui
                        .add(egui::Button::new("Quit").min_size(egui::vec2(80.0, 32.0)))
                        .clicked()
                    {
                        exit.write(AppExit::Success);
                    }
                });
                ui.add_space(6.0);
                let saved_to = setup.cfg.path.display().to_string();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "Saved to {saved_to}. forge reopens into the world when you continue."
                        ))
                        .small()
                        .weak(),
                    );
                    crate::copy::copy_icon(ui, "setup-config", saved_to.clone());
                });
            });
        });
    });
    Ok(())
}

fn folder_row(ui: &mut egui::Ui, setup: &mut Setup, which: Which, label: &str, hint: &str) {
    ui.label(egui::RichText::new(label).strong());
    ui.horizontal(|ui| {
        let field = match which {
            Which::Client => &mut setup.client,
            Which::Server => &mut setup.server,
        };
        ui.add(
            egui::TextEdit::singleline(&mut field.text)
                .hint_text(hint)
                .desired_width(ui.available_width() - 90.0),
        );
        if ui.button("Browse…").clicked() {
            setup.browse = Some(which);
        }
    });
    let field = match which {
        Which::Client => &setup.client,
        Which::Server => &setup.server,
    };
    match &field.verdict {
        Ok(msg) => {
            ui.colored_label(OK, format!("✔ {msg}"));
        }
        Err(e) if e.is_empty() => {}
        Err(e) => {
            ui.colored_label(BAD, e.as_str());
        }
    }
}

/// Save both folders and relaunch into the editor.
fn finish(setup: &mut Setup) -> Result<(), String> {
    let client = setup
        .folder(&setup.client.text)
        .ok_or("Client folder not set.")?;
    let server = setup
        .folder(&setup.server.text)
        .ok_or("Server folder not set.")?;
    setup.cfg.config.client.folder = setup.cfg.store_path(&client);
    setup.cfg.config.server.folder = setup.cfg.store_path(&server);
    setup.cfg.save()?;
    relaunch(&setup.cfg.path, false).map_err(|e| format!("Couldn't restart forge: {e}"))
}
