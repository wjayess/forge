//! The editor's interface, in egui on its own overlay camera (the arrangement benilla's debug panel
//! uses): a menu bar (Edit, Editors, View, Go, Server, Settings; the map you're on and ▶ Sandbox /
//! ▶ Live at the right), an info card at the top centre for the selected spawn, a status bar, and
//! the Settings, Find spawn and Database connection windows.
//! Names over spawns are drawn in the world itself ([`crate::names`]).

use bevy::camera::visibility::RenderLayers;
use bevy::camera::CameraOutputMode;
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy_egui::{
    egui, EguiContexts, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext,
};

use crate::camera::{CameraSpeed, UiCapture};
use crate::config::{Bookmark, DatabaseConfig, ForgeConfig};
use crate::copy::{self as copy_mod, copy_icon};
use crate::db::{Db, DbState, Spawn, SpawnKind};
use crate::nav::{MapList, NavReadout, Teleport, TeleportView};
use crate::spawns::{Select, SpawnFilter, SpawnStore};

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default());
        // egui lives on its own overlay camera (below), so don't let it claim the world camera.
        app.world_mut()
            .resource_mut::<EguiGlobalSettings>()
            .auto_create_primary_context = false;

        app.init_resource::<UiState>()
            .add_systems(Startup, (spawn_ui_camera, seed_ui_state))
            .add_systems(Update, hotkeys)
            .add_systems(
                PreUpdate,
                no_tab_focus
                    .after(bevy_egui::EguiPreUpdateSet::ProcessInput)
                    .before(bevy_egui::EguiPreUpdateSet::BeginPass),
            )
            .add_systems(
                EguiPrimaryContextPass,
                // Panel order matters to egui: top and bottom bars, then the side panels, then
                // floating windows in the space that is left.
                (
                    crate::tabbing::begin,
                    style_once,
                    top_bar,
                    status_bar,
                    crate::windows::one_at_a_time,
                    crate::lock_edit::follow_table,
                    info_card,
                    db_window,
                    settings_window,
                    find_window,
                    open_db_window_on_failure,
                    crate::minimap::draw_minimap,
                    crate::editing::edit_windows,
                    crate::picker::picker_window,
                    (
                        crate::quest_editor::quest_window,
                        crate::creature_editor::creature_window,
                        crate::go_editor::go_window,
                        crate::item_editor::item_window,
                        crate::display_editor::display_window,
                    )
                        .chain(),
                    crate::testrealm::test_realm_window,
                    crate::loading::draw_loading,
                    crate::tabbing::tab,
                    track_capture,
                )
                    .chain(),
            );
    }
}

/// The style, once: no label is selectable (values are copied with their 📋 icons,
/// [`crate::copy`]); the system's CJK font as a fallback ([`crate::fonts`]); scroll bars in a
/// lane of their own beside the content (a floating one covered the 🗑 buttons at the right
/// edge); a little more room inside windows, most on the right.
fn style_once(mut contexts: EguiContexts, mut done: Local<bool>) -> Result {
    if !*done {
        let ctx = contexts.ctx_mut()?;
        copy_mod::no_text_selection(ctx);
        ctx.set_fonts(crate::fonts::definitions());
        ctx.all_styles_mut(|s| {
            s.spacing.scroll = egui::style::ScrollStyle::solid();
            s.spacing.window_margin = egui::Margin {
                left: 10,
                right: 16,
                top: 8,
                bottom: 10,
            };
        });
        *done = true;
    }
    Ok(())
}

/// The full-window overlay camera hosting the egui context, drawn over the world camera.
/// Mirrors benilla's dev-overlay camera, which is known to composite correctly over its world.
fn spawn_ui_camera(mut commands: Commands) {
    commands.spawn((
        PrimaryEguiContext,
        Name::new("forge ui camera"),
        Camera2d,
        bevy::render::view::Msaa::Off,
        RenderLayers::none(),
        Camera {
            order: 2,
            // egui paints a cleared transparent canvas in premultiplied colour; blend it over
            // what the world camera drew, never clearing it.
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            clear_color: ClearColorConfig::Custom(Color::NONE),
            msaa_writeback: bevy::camera::MsaaWriteback::Off,
            ..default()
        },
    ));
}

/// Form and panel state that lives across frames.
#[derive(Resource, Default)]
pub struct UiState {
    pub(crate) show_db_window: bool,
    pub(crate) show_settings: bool,
    pub(crate) show_find: bool,
    /// Put the cursor in Find spawn's box next frame.
    find_focus: bool,
    bookmark_name: String,
    search: String,
    /// Cached search hits (indices into the store), recomputed when the query or the map changes.
    search_hits: Vec<usize>,
    search_key: (String, Option<u32>, usize),
    db_form: DatabaseConfig,
    fps: f32,
}

fn seed_ui_state(mut state: ResMut<UiState>, cfg: Res<ForgeConfig>, mut db: ResMut<Db>) {
    state.db_form = cfg.effective_db();
    // Malformed config: say so (Settings shows it too).
    if let Some(e) = &cfg.error {
        db.notices.push(format!("forge.toml has an error: {e}"));
    }
}

/// The Editors menu. Not split into server and client: nearly everything lives on both sides
/// (DBCs are read by the client and VMaNGOS; map edits mean new vmaps/mmaps too).
const EDITORS: &[&str] = &[
    "Creatures",
    "Displays",
    "Gameobjects",
    "Items",
    "Quests",
    "DBC tables",
    "Maps",
];

/// Tab never moves egui's focus between buttons or fields: it's the world's key (the spawn
/// nearest the middle of the screen, [`crate::spawns`]). Taken out of egui's input before its pass.
fn no_tab_focus(mut inputs: Query<&mut bevy_egui::EguiInput>) {
    for mut input in &mut inputs {
        input.events.retain(|e| {
            !matches!(
                e,
                egui::Event::Key {
                    key: egui::Key::Tab,
                    ..
                }
            )
        });
    }
}

/// F frames the selection; Ctrl/⌘+F opens Find spawn.
fn hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    capture: Res<UiCapture>,
    store: Res<SpawnStore>,
    mut state: ResMut<UiState>,
    mut teleport: MessageWriter<Teleport>,
) {
    if capture.keyboard {
        return;
    }
    let ctrl = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]);
    if keys.just_pressed(KeyCode::KeyF) {
        if ctrl {
            state.show_find = true;
            state.find_focus = true;
        } else if let (Some(s), Some(map)) = (store.selected_spawn(), store.map) {
            teleport.write(frame_spawn(map, s));
        }
    }
}

fn frame_spawn(map: u32, s: &Spawn) -> Teleport {
    Teleport {
        map,
        pos: s.pos,
        view: TeleportView::Frame,
    }
}

/// Parse `.go xyz x y z [map]`, or just `x y z [map]` / `x, y, z`.
pub(crate) fn parse_go(text: &str) -> Option<([f32; 3], Option<u32>)> {
    let nums: Vec<f32> = text
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter_map(|t| t.parse().ok())
        .collect();
    match nums.as_slice() {
        [x, y, z] => Some(([*x, *y, *z], None)),
        [x, y, z, m, ..] if *m >= 0.0 && m.fract() == 0.0 => Some(([*x, *y, *z], Some(*m as u32))),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------

/// The controls, shown when hovering "forge" in the menu bar.
const CONTROLS: &str = "Right mouse: look · WASD: move · E/Q: up/down · Shift: fast · wheel: speed\n\
Left click: select · Tab: nearest spawn to the middle · F: frame it · Esc: clear it\n\
G: move · R: turn · B: snap to ground · N: add spawn · Del: delete\n\
M: minimap · Ctrl/⌘+F: find spawn · Ctrl/⌘+Z: undo";

/// The menu bar: forge │ Edit · Editors · View · Go · Server · Settings │ … map │ ▶ Sandbox ▶ Live.
#[allow(clippy::too_many_arguments)]
fn top_bar(
    mut contexts: EguiContexts,
    mut state: ResMut<UiState>,
    (mut filter, mut quests, mut creatures, mut gos): (
        ResMut<SpawnFilter>,
        ResMut<crate::quest_editor::QuestEditor>,
        ResMut<crate::creature_editor::CreatureEditor>,
        ResMut<crate::go_editor::GoEditor>,
    ),
    mut items: ResMut<crate::item_editor::ItemEditor>,
    mut displays: ResMut<crate::display_editor::DisplayEditor>,
    mut cfg: ResMut<ForgeConfig>,
    mut minimap: ResMut<crate::minimap::Minimap>,
    mut edit: ResMut<crate::editing::EditUi>,
    (mut realm, mut realmd, mut play, mut live): (
        ResMut<crate::testrealm::TestRealm>,
        ResMut<crate::realmd::Realmd>,
        ResMut<crate::play::Play>,
        ResMut<crate::live::Live>,
    ),
    mut db: ResMut<Db>,
    store: Res<SpawnStore>,
    nav: Res<NavReadout>,
    maps: Res<MapList>,
    (mut tool, world_mode): (
        ResMut<crate::spawn_edit::SpawnEdit>,
        Res<crate::mode::WorldMode>,
    ),
    mut teleport: MessageWriter<Teleport>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    egui::TopBottomPanel::top("forge_top").show(&ctx, |ui| {
        ui.horizontal(|ui| {
            ui.strong("forge").on_hover_text(CONTROLS);
            ui.separator();
            crate::editing::edit_menu(ui, &mut edit, &db, &store, &mut tool, *world_mode);
            ui.menu_button("Editors", |ui| {
                // Each editor arrives in its own stage; until then they're listed, greyed out.
                for name in EDITORS {
                    if *name == "Quests" {
                        if ui.button("Quests…").clicked() {
                            quests.open = true;
                            ui.close();
                        }
                        continue;
                    }
                    if *name == "Creatures" {
                        if ui.button("Creatures…").clicked() {
                            creatures.open = true;
                            ui.close();
                        }
                        continue;
                    }
                    if *name == "Gameobjects" {
                        if ui.button("Gameobjects…").clicked() {
                            gos.open = true;
                            ui.close();
                        }
                        continue;
                    }
                    if *name == "Items" {
                        if ui.button("Items…").clicked() {
                            items.open = true;
                            ui.close();
                        }
                        continue;
                    }
                    if *name == "Displays" {
                        if ui.button("Displays…").on_hover_text("Creature looks: model, skins, humanoid look, click voice, sizes").clicked() {
                            displays.open = true;
                            ui.close();
                        }
                        continue;
                    }
                    ui.add_enabled(false, egui::Button::new(*name))
                        .on_disabled_hover_text("Coming soon");
                }
            });
            ui.menu_button("View", |ui| {
                ui.checkbox(
                    &mut filter.creatures,
                    format!("Creatures ({})", store.creature_count),
                );
                ui.checkbox(
                    &mut filter.gameobjects,
                    format!("Gameobjects ({})", store.gameobject_count),
                );
                ui.separator();
                ui.checkbox(&mut filter.labels, "Creature names");
                ui.checkbox(&mut filter.object_labels, "Gameobject names");
            });
            ui.menu_button("Go", |ui| {
                go_menu(ui, &mut state, &mut cfg, &mut minimap, &mut db, &nav, &maps, &mut teleport);
            });
            ui.menu_button("Server", |ui| {
                if ui.button("Servers…").clicked() {
                    realm.show = true;
                    ui.close();
                }
                if ui.button("Sandbox…").clicked() {
                    edit.show_sandbox = true;
                    ui.close();
                }
                if ui.button("Database connection…").clicked() {
                    state.show_db_window = true;
                    ui.close();
                }
            });
            if ui.button("Settings").clicked() {
                state.show_settings = true;
            }
            // At the far right: the map you're on, then ▶ Sandbox and ▶ Live.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                crate::live::button(ui, &mut live, &play, &mut realmd, &mut db);
                crate::play::button(ui, &mut play, &mut realm, &mut realmd, &mut db);
                if let Some(map) = nav.map {
                    ui.separator();
                    ui.menu_button(egui::RichText::new(map_name(&maps, map)).strong(), |ui| {
                        map_card(ui, &nav, &maps, map);
                    })
                    .response
                    .on_hover_text("Where you are");
                }
            });
        });
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn status_bar(
    mut contexts: EguiContexts,
    mut state: ResMut<UiState>,
    db: Res<Db>,
    store: Res<SpawnStore>,
    nav: Res<NavReadout>,
    realm: Res<crate::testrealm::TestRealm>,
    realmd: Res<crate::realmd::Realmd>,
    live: Res<crate::live::Live>,
    speed: Option<Res<CameraSpeed>>,
    time: Res<Time>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let dt = time.delta_secs();
    if dt > 0.0 {
        // A smoothed frame rate.
        state.fps = state.fps * 0.95 + (1.0 / dt) * 0.05;
    }
    egui::TopBottomPanel::bottom("forge_status").show(&ctx, |ui| {
        ui.horizontal(|ui| {
            let (txt, color) = match &db.state {
                DbState::Disconnected => ("DB: not connected".to_string(), egui::Color32::GRAY),
                DbState::Connecting => ("DB: connecting…".to_string(), egui::Color32::YELLOW),
                DbState::Connected { server, .. } => (
                    format!("DB: {server}"),
                    egui::Color32::from_rgb(120, 220, 120),
                ),
                DbState::Failed(_) => (
                    "DB: error".to_string(),
                    egui::Color32::from_rgb(240, 110, 110),
                ),
            };
            ui.colored_label(color, txt);
            ui.separator();
            match &db.sandbox {
                crate::db::SandboxState::Ready { .. } => {
                    ui.colored_label(egui::Color32::from_rgb(120, 220, 120), "Sandbox")
                        .on_hover_text("forge reads and edits the sandbox, never the real server");
                }
                crate::db::SandboxState::Building => {
                    ui.colored_label(egui::Color32::YELLOW, "Building sandbox…");
                }
                crate::db::SandboxState::Missing => {
                    ui.colored_label(egui::Color32::from_rgb(240, 170, 80), "Real DB (read only)")
                        .on_hover_text("No sandbox yet: Server › Sandbox… creates it");
                }
                crate::db::SandboxState::Unknown => {}
            }
            crate::realmd::status(ui, &realmd);
            crate::testrealm::status(ui, &realm);
            crate::live::status(ui, &live);
            ui.separator();
            match store.loading {
                Some(m) => ui.label(format!("Loading spawns for map {m}…")),
                None => ui.label(format!(
                    "{} creatures · {} gameobjects",
                    store.creature_count, store.gameobject_count
                )),
            };
            ui.separator();
            let (have, want) = nav.tiles_resident;
            ui.label(format!(
                "Tiles {have}/{want} · {:.0}% loaded",
                nav.load_fraction * 100.0
            ));
            ui.separator();
            if let Some(s) = &speed {
                ui.label(format!("Speed {:.0} yd/s", s.0));
                ui.separator();
            }
            ui.label(format!("{:.0} fps", state.fps));
        });
    });
    Ok(())
}

fn map_name(maps: &MapList, id: u32) -> String {
    maps.0
        .iter()
        .find(|(m, _)| *m == id)
        .map(|(_, n)| n.clone())
        .unwrap_or_else(|| format!("map {id}"))
}

/// The card under the map name: where the camera is, every value copyable.
fn map_card(ui: &mut egui::Ui, nav: &NavReadout, maps: &MapList, map: u32) {
    egui::Grid::new("map_card")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            let row = |ui: &mut egui::Ui, label: &str, text: String, mono: bool| {
                ui.label(label);
                ui.horizontal(|ui| {
                    if mono {
                        ui.monospace(&text);
                    } else {
                        ui.label(&text);
                    }
                    copy_icon(ui, ("map-card", label), text.clone());
                });
                ui.end_row();
            };
            row(ui, "Map", format!("{map} · {}", map_name(maps, map)), false);
            row(
                ui,
                "Zone",
                nav.zone.clone().unwrap_or_else(|| "—".into()),
                false,
            );
            let [x, y, z] = nav.pos;
            row(ui, "Position", format!("{x:.2} {y:.2} {z:.2}"), true);
            row(ui, "Facing", format!("{:.3}", nav.facing), true);
            row(ui, "ADT tile", format!("{}_{}", nav.tile.0, nav.tile.1), true);
        });
}

/// A few well-known places to start from; the Z is a street-level spot in each.
const PRESETS: &[(&str, u32, [f32; 3])] = &[
    ("Stormwind", 0, [-8833.38, 628.63, 94.01]),
    ("Ironforge", 0, [-4918.88, -940.41, 501.56]),
    ("Undercity", 0, [1584.07, 241.99, -52.15]),
    ("Orgrimmar", 1, [1629.36, -4373.39, 31.26]),
    ("Thunder Bluff", 1, [-1277.37, 124.80, 131.29]),
    ("GM Island", 1, [16222.1, 16252.1, 12.59]),
];

/// The Go menu: the minimap, Find spawn, cities, saved locations.
#[allow(clippy::too_many_arguments)]
fn go_menu(
    ui: &mut egui::Ui,
    state: &mut UiState,
    cfg: &mut ForgeConfig,
    minimap: &mut crate::minimap::Minimap,
    db: &mut Db,
    nav: &NavReadout,
    maps: &MapList,
    teleport: &mut MessageWriter<Teleport>,
) {
    let mut open = minimap.open;
    if ui.checkbox(&mut open, "Minimap (M)").changed() {
        minimap.set_open(open);
        ui.close();
    }
    if ui
        .add(egui::Button::new("Find spawn…").shortcut_text("Ctrl+F"))
        .on_hover_text("Search this map's spawns by name, entry or guid")
        .clicked()
    {
        state.show_find = true;
        state.find_focus = true;
        ui.close();
    }
    ui.separator();
    ui.menu_button("Cities", |ui| {
        for (name, map, pos) in PRESETS {
            if ui.button(*name).clicked() {
                teleport.write(Teleport {
                    map: *map,
                    pos: *pos,
                    view: TeleportView::At,
                });
                ui.close();
            }
        }
    });
    ui.menu_button("Saved", |ui| {
        let mut remove = None;
        for (i, b) in cfg.config.viewer.bookmarks.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .button(b.name.as_str())
                    .on_hover_text(format!(
                        "{} · {:.2} {:.2} {:.2}",
                        map_name(maps, b.map),
                        b.position[0],
                        b.position[1],
                        b.position[2]
                    ))
                    .clicked()
                {
                    teleport.write(Teleport {
                        map: b.map,
                        pos: b.position,
                        view: TeleportView::At,
                    });
                    ui.close();
                }
                if ui.small_button("×").on_hover_text("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if cfg.config.viewer.bookmarks.is_empty() {
            ui.label(egui::RichText::new("None yet.").weak());
        }
        if let Some(i) = remove {
            let b = cfg.config.viewer.bookmarks.remove(i);
            db.notices.push(match cfg.save() {
                Ok(()) => format!("Removed {}.", b.name),
                Err(e) => format!("Couldn't save: {e}"),
            });
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        let zone = nav.zone.clone().unwrap_or_else(|| "Location".into());
        crate::tabbing::add(ui, egui::TextEdit::singleline(&mut state.bookmark_name)
                .hint_text(zone.as_str())
                .desired_width(140.0),
        );
        if ui
            .button("Save this location")
            .on_hover_text("Adds it to Go › Saved (kept in forge.toml)")
            .clicked()
        {
            let name = match state.bookmark_name.trim() {
                "" => zone.clone(),
                n => n.to_string(),
            };
            cfg.config.viewer.bookmarks.push(Bookmark {
                name: name.clone(),
                map: nav.map.unwrap_or(0),
                // Saved at eye position minus the eye height a jump adds back.
                position: [nav.pos[0], nav.pos[1], nav.pos[2] - 2.0],
            });
            state.bookmark_name.clear();
            db.notices.push(match cfg.save() {
                Ok(()) => format!("Saved {name}."),
                Err(e) => format!("Couldn't save: {e}"),
            });
            ui.close();
        }
    });
}

/// A path or name cut with "…" to the width left, then its 📋 (the full text shows on hover
/// when it's cut).
fn copy_row(ui: &mut egui::Ui, salt: &str, text: String) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        copy_icon(ui, ("copy-row", salt), text.clone());
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(&text).monospace()).truncate());
        });
    });
}

/// Settings: folders, view distance, frame cap. Each change is saved to forge.toml at once.
fn settings_window(
    mut contexts: EguiContexts,
    mut state: ResMut<UiState>,
    mut cfg: ResMut<ForgeConfig>,
    mut db: ResMut<Db>,
    screen: Res<crate::window_size::Screen>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    if !state.show_settings {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let mut open = !crate::esc::closes(&ctx, egui::Id::new("forge_settings"));
    let mut save = false;
    crate::windows::fixed(
        egui::Window::new("Settings").id(egui::Id::new("forge_settings")),
        &ctx,
        None,
    )
    .open(&mut open)
    .show(&ctx, |ui| {
        ui.set_width(520.0);
        if let Some(e) = &cfg.error {
            ui.colored_label(
                egui::Color32::from_rgb(240, 110, 110),
                format!("forge.toml has an error: {e}"),
            );
            ui.add_space(4.0);
        }
        ui.strong("Folders");
        let rows = [
            ("Config", Some(cfg.path.clone())),
            ("Client", cfg.client_dir()),
            ("Server", cfg.server_dir()),
        ];
        egui::Grid::new("settings_folders")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for (name, dir) in rows {
                    ui.label(name);
                    let text = dir.map(|d| d.display().to_string()).unwrap_or_default();
                    ui.allocate_ui(egui::vec2(440.0, ui.spacing().interact_size.y), |ui| {
                        copy_row(ui, name, text);
                    });
                    ui.end_row();
                }
            });
        if ui
            .button("Change folders…")
            .on_hover_text("Reopens forge on its start screen")
            .clicked()
        {
            match crate::setup::relaunch(&cfg.path, true) {
                Ok(()) => {
                    exit.write(AppExit::Success);
                }
                Err(e) => db.notices.push(format!("Couldn't restart forge: {e}")),
            }
        }
        ui.add_space(6.0);
        ui.separator();
        ui.strong("View");
        egui::Grid::new("settings_view")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Resolution");
                let text = |r: Option<[u32; 2]>| match (r, screen.native) {
                    (Some([w, h]), _) => format!("{w} × {h}"),
                    (None, Some(n)) => format!("{} × {} (screen, maximized)", n.x, n.y),
                    (None, None) => "Screen (maximized)".to_string(),
                };
                let current = screen.effective(cfg.config.viewer.resolution);
                let mut picked = None;
                egui::ComboBox::from_id_salt("settings_resolution")
                    .selected_text(text(current))
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(current.is_none(), text(None)).clicked() {
                            picked = Some(None);
                        }
                        for r in screen.choices() {
                            if ui.selectable_label(current == Some(r), text(Some(r))).clicked() {
                                picked = Some(Some(r));
                            }
                        }
                    })
                    .response
                    .on_hover_text(
                        "forge's window size. The screen's own resolution maximizes it; any \
                         other is a window of that size in the middle of the screen.",
                    );
                if let Some(r) = picked {
                    cfg.config.viewer.resolution = r;
                    save = true;
                }
                ui.end_row();
                ui.label("View distance");
                let r = ui
                    .add(
                        egui::Slider::new(&mut cfg.config.viewer.view_distance, 50.0..=600.0)
                            .suffix(" yd"),
                    )
                    .on_hover_text("Spawns closer than this show their models and names");
                save |= r.drag_stopped() || (r.changed() && !r.dragged());
                ui.end_row();
                ui.label("Max FPS");
                let r = crate::tabbing::add(ui, egui::DragValue::new(&mut cfg.config.viewer.max_fps)
                            .range(0..=500)
                            .speed(1.0),
                    )
                    .on_hover_text(
                        "0 = no cap: frames follow the display's refresh (smoothest).\n\
                         A cap that doesn't divide the refresh rate makes motion stutter.",
                    );
                save |= r.drag_stopped() || (r.changed() && !r.dragged());
                ui.end_row();
            });
        ui.add_space(6.0);
        ui.separator();
        ui.strong("Sound");
        egui::Grid::new("settings_sound")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Volume");
                let mut pct = (cfg.config.viewer.volume.clamp(0.0, 1.0) * 100.0).round();
                let r = ui
                    .add(egui::Slider::new(&mut pct, 0.0..=100.0).integer().suffix("%"))
                    .on_hover_text("How loud forge plays sounds (today: the voices the display editor's ▶ plays)");
                if r.changed() {
                    cfg.config.viewer.volume = pct / 100.0;
                }
                save |= r.drag_stopped() || (r.changed() && !r.dragged());
                ui.end_row();
            });
        ui.add_space(6.0);
        ui.separator();
        ui.strong("Editing");
        save |= ui
            .checkbox(
                &mut cfg.config.edit.waypoints_follow,
                "Waypoints follow moved spawns",
            )
            .on_hover_text(
                "When you move or turn a creature, its waypoints (creature_movement) move and \
                 turn with it by the same amount. Snap to ground leaves them alone.",
            )
            .changed();
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Changes are saved to forge.toml as you make them.").weak().small());
    });
    if save {
        if let Err(e) = cfg.save() {
            db.notices.push(format!("Couldn't save the settings: {e}"));
        }
    }
    state.show_settings = open;
    Ok(())
}

/// How many search hits the list shows.
const SEARCH_LIMIT: usize = 200;

/// Go › Find spawn… (Ctrl/⌘+F): this map's spawns by name, entry or guid, nearest first. A pick
/// selects and frames it, and the window gets out of the way.
fn find_window(
    mut contexts: EguiContexts,
    mut state: ResMut<UiState>,
    store: Res<SpawnStore>,
    nav: Res<NavReadout>,
    mut select: MessageWriter<Select>,
    mut teleport: MessageWriter<Teleport>,
) -> Result {
    if !state.show_find {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let state = &mut *state;
    let mut open = !crate::esc::closes(&ctx, egui::Id::new("forge_find_spawn"));
    let mut picked = false;
    crate::windows::fixed(
        egui::Window::new("Find spawn").id(egui::Id::new("forge_find_spawn")),
        &ctx,
        Some(egui::vec2(460.0, 480.0)),
    )
    .open(&mut open)
    .show(&ctx, |ui| {
        let r = crate::tabbing::add(ui, egui::TextEdit::singleline(&mut state.search)
                .hint_text("Name, entry or guid")
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut state.find_focus) {
            r.request_focus();
        }
        let key = (
            state.search.trim().to_lowercase(),
            store.map,
            store.spawns.len(),
        );
        if key != state.search_key {
            state.search_hits = search(&store.spawns, &key.0);
            state.search_key = key;
        }
        if state.search_key.0.is_empty() {
            ui.label(egui::RichText::new("Searches the current map's spawns.").weak());
            return;
        }
        let here = nav.pos;
        // Nearest first.
        let mut hits: Vec<(usize, f32)> = state
            .search_hits
            .iter()
            .filter_map(|&i| store.spawns.get(i).map(|s| (i, dist(here, s.pos))))
            .collect();
        hits.sort_by(|a, b| a.1.total_cmp(&b.1));
        ui.label(egui::RichText::new(format!("{} matches", hits.len())).weak());
        crate::fields::scroll()
            .id_salt("search_hits")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, d) in hits.into_iter().take(SEARCH_LIMIT) {
                    let s = &store.spawns[i];
                    let kind = match s.kind {
                        SpawnKind::Creature => "NPC",
                        SpawnKind::GameObject => "GO",
                    };
                    let text = format!("{kind} {} · {} · {d:.0} yd", s.name, s.entry);
                    let selected = store.selected == Some(i);
                    let cut = crate::fields::cut_off(ui, &text, ui.available_width());
                    let mut r = ui.add(egui::Button::selectable(selected, text.as_str()).truncate());
                    if cut {
                        r = r.on_hover_text(&text);
                    }
                    if r.clicked() {
                        select.write(Select(Some(i)));
                        if let Some(map) = store.map {
                            teleport.write(frame_spawn(map, s));
                        }
                        picked = true;
                    }
                }
            });
    });
    state.show_find = open && !picked;
    Ok(())
}

fn search(spawns: &[Spawn], q: &str) -> Vec<usize> {
    if q.is_empty() {
        return Vec::new();
    }
    let num: Option<u32> = q.parse().ok();
    spawns
        .iter()
        .enumerate()
        .filter(|(_, s)| match num {
            Some(n) => s.entry == n || s.guid == n,
            None => s.name_lc.contains(q),
        })
        .map(|(i, _)| i)
        .collect()
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

const CREATURE_RANKS: [&str; 5] = ["Normal", "Elite", "Rare elite", "Boss", "Rare"];

pub(crate) const GAMEOBJECT_TYPES: [&str; 31] = [
    "Door",
    "Button",
    "Quest giver",
    "Chest",
    "Binder",
    "Generic",
    "Trap",
    "Chair",
    "Spell focus",
    "Text",
    "Goober",
    "Transport",
    "Area damage",
    "Camera",
    "Map object",
    "MO transport",
    "Duel arbiter",
    "Fishing node",
    "Summoning ritual",
    "Mailbox",
    "Auction house",
    "Guard post",
    "Spell caster",
    "Meeting stone",
    "Flag stand",
    "Fishing hole",
    "Flag drop",
    "Mini game",
    "Lottery kiosk",
    "Capture point",
    "Aura generator",
];

/// The selected spawn's info card, floating at the top centre of the 3D view: name, subname,
/// level (a gameobject's type), entry and guid, and ✏ Edit (the creature or gameobject
/// editor). Nothing on it changes the spawn.
fn info_card(
    mut contexts: EguiContexts,
    store: Res<SpawnStore>,
    factions: Option<Res<crate::reaction::Factions>>,
    mut select: MessageWriter<Select>,
    mut creatures: ResMut<crate::creature_editor::CreatureEditor>,
    mut gos: ResMut<crate::go_editor::GoEditor>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let Some(s) = store.selected_spawn() else {
        return Ok(());
    };
    // The view is what the menu, status bar and side panels leave.
    let view = ctx.available_rect();
    let name_color = {
        let c = crate::reaction::tint(s, factions.as_deref())
            .color()
            .to_linear();
        egui::Color32::from_rgb(
            (c.red * 255.0) as u8,
            (c.green * 255.0) as u8,
            (c.blue * 255.0) as u8,
        )
    };
    egui::Area::new(egui::Id::new("forge_info_card"))
        .order(egui::Order::Middle)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(egui::pos2(view.center().x, view.top() + 8.0))
        .show(&ctx, |ui| {
            egui::Frame::window(ui.style()).show(ui, |ui| {
                ui.set_min_width(300.0);
                ui.set_max_width(420.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(s.name.as_str())
                            .strong()
                            .size(17.0)
                            .color(name_color),
                    );
                    copy_icon(ui, "card-name", s.name.clone());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("×")
                            .on_hover_text("Deselect (Esc)")
                            .clicked()
                        {
                            select.write(Select(None));
                        }
                        // Opens its template in the creature or gameobject editor.
                        match s.kind {
                            SpawnKind::Creature => {
                                if ui
                                    .small_button("✏")
                                    .on_hover_text("Open its template in the creature editor")
                                    .clicked()
                                {
                                    creatures.open_request = Some(s.entry);
                                }
                            }
                            SpawnKind::GameObject => {
                                if ui
                                    .small_button("✏")
                                    .on_hover_text("Open its template in the gameobject editor")
                                    .clicked()
                                {
                                    gos.open_request = Some(s.entry);
                                }
                            }
                        }
                    });
                });
                if !s.subname.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(format!("<{}>", s.subname));
                        copy_icon(ui, "card-subname", s.subname.clone());
                    });
                }
                match s.kind {
                    SpawnKind::Creature => {
                        let level = if s.level.0 == s.level.1 {
                            format!("Level {}", s.level.0)
                        } else {
                            format!("Level {}–{}", s.level.0, s.level.1)
                        };
                        let rank = match s.type_or_rank {
                            0 => String::new(),
                            r => format!(
                                "  ·  {}",
                                CREATURE_RANKS.get(r as usize).copied().unwrap_or("?")
                            ),
                        };
                        ui.label(format!("{level}{rank}"));
                    }
                    SpawnKind::GameObject => {
                        let kind = GAMEOBJECT_TYPES
                            .get(s.type_or_rank as usize)
                            .copied()
                            .unwrap_or("Gameobject");
                        ui.label(kind);
                    }
                }
                ui.separator();
                egui::Grid::new("card_grid")
                    .num_columns(3)
                    .spacing([10.0, 3.0])
                    .show(ui, |ui| {
                        for (k, v) in [("Entry", s.entry), ("GUID", s.guid)] {
                            ui.label(k).on_hover_text(if k == "Entry" {
                                "The template: every copy of this spawn shares it"
                            } else {
                                "This one placed spawn"
                            });
                            ui.monospace(v.to_string());
                            copy_icon(ui, ("card", k), v.to_string());
                            ui.end_row();
                        }
                    });
            });
        });
    Ok(())
}

fn db_window(
    mut contexts: EguiContexts,
    mut state: ResMut<UiState>,
    mut db: ResMut<Db>,
    mut cfg: ResMut<ForgeConfig>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let mut open = state.show_db_window;
    if !open {
        return Ok(());
    }
    if crate::esc::closes(&ctx, egui::Id::new("forge_db_window")) {
        open = false;
    }
    crate::windows::fixed(
        egui::Window::new("Database connection").id(egui::Id::new("forge_db_window")),
        &ctx,
        None,
    )
        .open(&mut open)
        .show(&ctx, |ui| {
            let server_conf = cfg.server_conf.clone();
            let f = &mut state.db_form;
            let was = f.use_server_conf;
            ui.checkbox(&mut f.use_server_conf, "Use the server's mangosd.conf settings");
            match (&server_conf, f.use_server_conf) {
                (Some(Ok(conf)), true) => {
                    if !was {
                        *f = f.with_server_conf(conf);
                    }
                }
                (Some(Err(e)), true) => {
                    ui.colored_label(egui::Color32::from_rgb(240, 110, 110), e.as_str());
                }
                _ => {}
            }
            ui.add_enabled_ui(!f.use_server_conf, |ui| {
                egui::Grid::new("db_form").num_columns(2).show(ui, |ui| {
                    ui.label("Host");
                    crate::tabbing::add(ui, egui::TextEdit::singleline(&mut f.host));
                    ui.end_row();
                    ui.label("Port");
                    crate::tabbing::add(ui, egui::DragValue::new(&mut f.port).range(1..=65535));
                    ui.end_row();
                    ui.label("World database");
                    crate::tabbing::add(ui, egui::TextEdit::singleline(&mut f.world_db));
                    ui.end_row();
                    ui.label("Patch (WowPatch)");
                    crate::tabbing::add(ui, egui::DragValue::new(&mut f.patch).range(0..=10));
                    ui.end_row();
                });
            });
            ui.add_space(4.0);
            ui.label(egui::RichText::new("forge's own login").strong())
                .on_hover_text("Its own MySQL user: writes only forge_* databases, reads the rest");
            egui::Grid::new("db_login").num_columns(2).show(ui, |ui| {
                ui.label("User");
                crate::tabbing::add(ui, egui::TextEdit::singleline(&mut f.user));
                ui.end_row();
                ui.label("Password");
                crate::tabbing::add(ui, egui::TextEdit::singleline(&mut f.password).password(true));
                ui.end_row();
            });
            ui.checkbox(&mut f.auto_connect, "Connect when forge starts");
            ui.label(
                egui::RichText::new(
                    "Settings typed here (password included) are saved in plain text in forge.toml.",
                )
                .weak()
                .small(),
            );
            ui.separator();
            match &db.state {
                DbState::Failed(e) => {
                    ui.colored_label(egui::Color32::from_rgb(240, 110, 110), e.as_str());
                }
                DbState::Connected {
                    server,
                    creature_templates,
                    gameobject_templates,
                } => {
                    ui.colored_label(
                        egui::Color32::from_rgb(120, 220, 120),
                        format!(
                            "Connected to {server}: {creature_templates} creature and \
                             {gameobject_templates} gameobject templates."
                        ),
                    );
                }
                DbState::Connecting => {
                    ui.label("Connecting…");
                }
                DbState::Disconnected => {
                    ui.label("Not connected.");
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Connect").clicked() {
                    db.connect(state.db_form.clone());
                }
                if ui.button("Save to forge.toml").clicked() {
                    let form = state.db_form.clone();
                    cfg.config.sandbox.db_user = form.user.clone();
                    cfg.config.sandbox.db_password = form.password.clone();
                    if form.use_server_conf {
                        // The connection itself stays in mangosd.conf; only the choice is saved.
                        cfg.config.database.use_server_conf = true;
                        cfg.config.database.auto_connect = form.auto_connect;
                    } else {
                        cfg.config.database = form;
                    }
                    db.notices.push(match cfg.save() {
                        Ok(()) => "Database settings saved.".to_string(),
                        Err(e) => format!("Couldn't save: {e}"),
                    });
                }
            });
        });
    state.show_db_window = open;
    Ok(())
}

/// Open the database window the first time a connection fails, so the fix is one click away.
fn open_db_window_on_failure(db: Res<Db>, mut state: ResMut<UiState>, mut shown: Local<bool>) {
    if matches!(db.state, DbState::Failed(_)) && !*shown {
        *shown = true;
        state.show_db_window = true;
    }
}

/// Tell the camera and picker when the UI is using the mouse or keyboard.
fn track_capture(
    mut contexts: EguiContexts,
    mut capture: ResMut<UiCapture>,
    loading: Res<crate::loading::Loading>,
    quests: Res<crate::quest_editor::QuestEditor>,
    creatures: Res<crate::creature_editor::CreatureEditor>,
    gos: Res<crate::go_editor::GoEditor>,
    items: Res<crate::item_editor::ItemEditor>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    // The loading screen takes all input while it is up; so does an editor window (the world
    // view is behind it, not part of it). egui's own widgets keep working.
    let modal =
        loading.active || quests.open || creatures.open || gos.open || items.open;
    capture.pointer = modal || ctx.is_pointer_over_area() || ctx.wants_pointer_input();
    capture.keyboard = modal || ctx.wants_keyboard_input();
    Ok(())
}
