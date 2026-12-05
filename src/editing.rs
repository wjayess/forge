//! Editing's interface: the Edit menu, the Sandbox and History windows, confirmations, the
//! undo/redo/delete shortcuts, and the short messages edits leave at the bottom of the view.
//!
//! The work itself happens on the database thread ([`crate::db`], [`crate::history`]).

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::camera::UiCapture;
use crate::copy::copy_icon;
use crate::db::{Db, SandboxState, SpawnKind};
use crate::spawns::SpawnStore;

pub struct EditingPlugin;

impl Plugin for EditingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EditUi>()
            .add_systems(Update, edit_hotkeys);
    }
}

/// How long a message stays up, in seconds.
const TOAST_SECS: f64 = 8.0;

/// Something waiting for a yes.
#[derive(Clone, Debug)]
pub enum Confirm {
    Rebuild,
    Unpublish {
        id: u64,
        label: String,
    },
}

#[derive(Resource, Default)]
pub struct EditUi {
    pub show_history: bool,
    /// The History window shows the publishes instead of the sandbox's changes.
    history_published: bool,
    pub show_publish: bool,
    pub show_sandbox: bool,
    /// The Add spawn picker ([`crate::picker`]).
    pub show_add: bool,
    /// The sandbox window opened by itself once this session (no sandbox yet).
    prompted: bool,
    pub confirm: Option<Confirm>,
    /// Messages and when they arrived (real seconds).
    toasts: Vec<(String, f64)>,
}

pub(crate) const NEEDS_SANDBOX: &str = "Create the sandbox first (Server › Sandbox…)";

/// The Edit menu, drawn inside the menu bar.
pub fn edit_menu(
    ui: &mut egui::Ui,
    edit: &mut EditUi,
    db: &Db,
    store: &SpawnStore,
    tool: &mut crate::spawn_edit::SpawnEdit,
    mode: crate::mode::WorldMode,
) {
    ui.menu_button("Edit", |ui| {
        let ready = db.sandbox_ready();
        let hover = |r: egui::Response| r.on_disabled_hover_text(NEEDS_SANDBOX);
        // The world's edits: Spawn edit mode only ([`crate::mode`]).
        let spawns = mode.spawns();
        let world = |r: egui::Response, what: &str| {
            if !ready {
                r.on_disabled_hover_text(NEEDS_SANDBOX)
            } else if !spawns {
                r.on_disabled_hover_text(crate::mode::NEEDS_SPAWN_EDIT)
            } else {
                r.on_disabled_hover_text(what.to_string())
            }
        };
        if hover(ui.add_enabled(ready, egui::Button::new("Undo").shortcut_text("Ctrl+Z"))).clicked()
        {
            db.undo_latest();
        }
        if hover(ui.add_enabled(
            ready,
            egui::Button::new("Redo").shortcut_text("Ctrl+Shift+Z"),
        ))
        .clicked()
        {
            db.redo_latest();
        }
        if hover(ui.add_enabled(ready, egui::Button::new("History…"))).clicked() {
            edit.show_history = true;
            db.refresh_history();
            db.refresh_published();
        }
        if hover(ui.add_enabled(ready, egui::Button::new("Publish…")))
            .on_hover_text("Send the sandbox's changes to the real server")
            .clicked()
        {
            edit.show_publish = true;
        }
        ui.separator();
        if world(
            ui.add_enabled(ready && spawns, egui::Button::new("Add spawn…").shortcut_text("N")),
            "",
        )
            .on_hover_text("Pick a creature or gameobject and place it in the world")
            .clicked()
        {
            edit.show_add = true;
        }
        let selected = store.selected_spawn();
        let r = ui.add_enabled(
            ready && spawns && selected.is_some() && !tool.busy(),
            egui::Button::new("Snap to ground").shortcut_text("B"),
        );
        let r = world(r, "Select a spawn first");
        if r.on_hover_text("Drop the selected spawn onto the ground under it")
            .clicked()
        {
            tool.request(crate::spawn_edit::Tool::Snap);
        }
        let r = ui.add_enabled(
            ready && spawns && selected.is_some(),
            egui::Button::new("Delete selected spawn").shortcut_text("Del"),
        );
        let r = world(r, "Select a spawn first");
        if r.clicked() {
            if let Some(s) = selected {
                delete_one(db, s);
            }
        }
    });
}

/// Delete one spawn (no confirmation: it's one Ctrl+Z away).
pub fn delete_one(db: &Db, s: &crate::db::Spawn) {
    let what = match s.kind {
        SpawnKind::Creature => "creature",
        SpawnKind::GameObject => "gameobject",
    };
    db.delete(
        s.kind,
        vec![s.guid],
        format!("Delete {what} {} (guid {})", s.name, s.guid),
    );
}

/// Del (a Mac's delete key too) deletes the selection; Ctrl+Z / Ctrl+Shift+Z (⌘ on a Mac too) undo and redo.
fn edit_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    capture: Res<UiCapture>,
    db: Res<Db>,
    store: Res<SpawnStore>,
    mode: Res<crate::mode::WorldMode>,
) {
    if capture.keyboard || !db.sandbox_ready() {
        return;
    }
    let ctrl = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if ctrl && keys.just_pressed(KeyCode::KeyZ) {
        if shift {
            db.redo_latest();
        } else {
            db.undo_latest();
        }
    } else if mode.spawns() && keys.any_just_pressed([KeyCode::Delete, KeyCode::Backspace]) {
        // A Mac's "delete" key is Backspace.
        if let Some(s) = store.selected_spawn() {
            delete_one(&db, s);
        }
    }
}

/// The windows and messages, on the editor's egui pass.
pub fn edit_windows(
    mut contexts: EguiContexts,
    mut edit: ResMut<EditUi>,
    mut db: ResMut<Db>,
    realm: Res<crate::testrealm::TestRealm>,
    mut publish: ResMut<crate::publish::PublishUi>,
    mut cfg: ResMut<crate::config::ForgeConfig>,
    setup: Option<Res<crate::sandbox::SandboxSetup>>,
    time: Res<Time<Real>>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let now = time.elapsed_secs_f64();

    if db.is_connected() && db.sandbox == SandboxState::Missing && !edit.prompted {
        edit.prompted = true;
        edit.show_sandbox = true;
    }
    for n in db.notices.drain(..) {
        edit.toasts.push((n, now));
    }

    sandbox_window(&ctx, &mut edit, &mut db, realm.busy());
    history_window(&ctx, &mut edit, &mut db);
    if std::mem::take(&mut edit.show_publish) {
        publish.show = true;
    }
    crate::publish::publish_window(&ctx, &mut publish, &mut db, &mut cfg, setup.as_deref());
    confirm_window(&ctx, &mut edit, &mut db);
    conflict_window(&ctx, &mut db);
    toasts(&ctx, &mut edit, now);
    Ok(())
}

fn path_row(ui: &mut egui::Ui, label: &str, path: &std::path::Path) {
    ui.label(label);
    let text = path.display().to_string();
    ui.horizontal(|ui| {
        ui.monospace(&text);
        copy_icon(ui, ("sandbox-path", label), text.clone());
    });
    ui.end_row();
}

/// `realm_busy`: the test realm is using the sandbox, so it can't be rebuilt under it.
fn sandbox_window(ctx: &egui::Context, edit: &mut EditUi, db: &mut Db, realm_busy: bool) {
    let mut open = edit.show_sandbox;
    if !open {
        return;
    }
    if crate::esc::closes(ctx, egui::Id::new("forge_sandbox")) {
        open = false;
    }
    crate::windows::fixed(
        egui::Window::new("Sandbox").id(egui::Id::new("forge_sandbox")),
        ctx,
        None,
    )
        .open(&mut open)
        .default_width(520.0)
        .show(ctx, |ui| {
            ui.label(
                "forge edits a sandbox, never your real server or client: a copy of the world \
                 database, and the client and server data as hard links (no extra disk space). \
                 Every change is in the history and can be undone.",
            );
            ui.add_space(6.0);
            if let Some(setup) = db.setup.clone() {
                egui::Grid::new("sandbox_paths")
                    .num_columns(2)
                    .show(ui, |ui| {
                        path_row(ui, "Folder", &setup.root);
                        path_row(ui, "Client data", &setup.client_data);
                        match &setup.server_data {
                            Some(p) => path_row(ui, "Server data", p),
                            None => {
                                ui.label("Server data");
                                ui.label(
                                    "not found (mangosd.conf DataDir); only the client is linked",
                                );
                                ui.end_row();
                            }
                        }
                        ui.label("Databases");
                        ui.horizontal(|ui| {
                            ui.monospace(format!("{} · {}", setup.world_db, setup.meta_db));
                            copy_icon(ui, "sandbox-dbs", setup.world_db.clone());
                        });
                        ui.end_row();
                    });
            }
            ui.separator();
            match db.sandbox.clone() {
                SandboxState::Unknown => {
                    ui.label("Connect to the database first (Server › Database connection…).");
                }
                SandboxState::Missing => {
                    ui.label(
                        "No sandbox yet: forge is showing the real world database, read only. \
                         Creating it copies the world database (about a minute) and links the \
                         data folders.",
                    );
                    if ui.button("Create sandbox").clicked() {
                        db.build_sandbox();
                    }
                }
                SandboxState::Building => {
                    match &db.progress {
                        Some(p) => {
                            ui.label(&p.stage);
                            let f = if p.total > 0 {
                                p.done as f32 / p.total as f32
                            } else {
                                0.0
                            };
                            ui.add(egui::ProgressBar::new(f).show_percentage());
                        }
                        None => {
                            ui.label("Starting…");
                        }
                    }
                    ctx.request_repaint();
                }
                SandboxState::Ready { built } => {
                    ui.label(format!(
                        "Ready, built {built}. forge reads and edits the sandbox."
                    ));
                    ui.add_space(4.0);
                    if ui
                        .add_enabled(
                            !realm_busy,
                            egui::Button::new("Rebuild from the real server…"),
                        )
                        .on_disabled_hover_text("Stop the test realm first (Server › Test realm…)")
                        .on_hover_text(
                            "Copy the real world database and data again, then make every change \
                             in the history again on top",
                        )
                        .clicked()
                    {
                        edit.confirm = Some(Confirm::Rebuild);
                    }
                }
            }
        });
    edit.show_sandbox = open;
}

fn history_window(ctx: &egui::Context, edit: &mut EditUi, db: &mut Db) {
    let mut open = edit.show_history;
    if !open {
        return;
    }
    if crate::esc::closes(ctx, egui::Id::new("forge_history")) {
        open = false;
    }
    crate::windows::fixed(
        egui::Window::new("History").id(egui::Id::new("forge_history")),
        ctx,
        Some(egui::vec2(560.0, 480.0)),
    )
        .open(&mut open)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut edit.history_published, false, "Sandbox changes");
                ui.selectable_value(&mut edit.history_published, true, "Published");
            });
            ui.separator();
            if edit.history_published {
                published_list(ui, edit, db);
                return;
            }
            if db.history.is_empty() {
                ui.label("No changes yet.");
                return;
            }
            ui.label(
                egui::RichText::new(
                    "Newest first, the last 20. Any of them can be undone or redone; forge refuses \
                     when a later change touched the same rows, and says which. Older changes stay \
                     in the sandbox (Rebuild and Publish keep them) but can't be undone.",
                )
                .weak()
                .small(),
            );
            crate::fields::scroll().show(ui, |ui| {
                for e in &db.history {
                    ui.horizontal(|ui| {
                        let (state, color) = match e.state.as_str() {
                            "applied" => ("", egui::Color32::from_rgb(120, 220, 120)),
                            "undone" => ("undone", egui::Color32::GRAY),
                            "broken" => ("needs checking", egui::Color32::from_rgb(240, 110, 110)),
                            other => (other, egui::Color32::YELLOW),
                        };
                        ui.monospace(format!("#{}", e.id));
                        let label = egui::RichText::new(&e.label).color(if e.state == "undone" {
                            egui::Color32::GRAY
                        } else {
                            ui.visuals().text_color()
                        });
                        ui.label(label);
                        if !state.is_empty() {
                            ui.colored_label(color, format!("({state})"));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            match e.state.as_str() {
                                "applied" => {
                                    if ui.small_button("Undo").clicked() {
                                        db.undo(vec![e.id]);
                                    }
                                }
                                "undone" => {
                                    if ui.small_button("Redo").clicked() {
                                        db.redo(vec![e.id]);
                                    }
                                }
                                _ => {}
                            }
                        });
                    });
                    egui::CollapsingHeader::new(egui::RichText::new(&e.created).weak().small())
                        .id_salt(("history", e.id))
                        .default_open(false)
                        .show(ui, |ui| {
                            for (target, ins, upd, del) in &e.targets {
                                let mut parts = Vec::new();
                                if *ins > 0 {
                                    parts.push(format!("+{ins} added"));
                                }
                                if *upd > 0 {
                                    parts.push(format!("{upd} changed"));
                                }
                                if *del > 0 {
                                    parts.push(format!("−{del} removed"));
                                }
                                ui.horizontal(|ui| {
                                    ui.monospace(target);
                                    ui.label(parts.join(", "));
                                });
                            }
                            if let Some(note) = &e.note {
                                ui.label(egui::RichText::new(note).italics().small());
                            }
                        });
                    ui.separator();
                }
            });
        });
    edit.show_history = open;
}

/// The History window's Published tab: every publish, newest first, with Unpublish.
fn published_list(ui: &mut egui::Ui, edit: &mut EditUi, db: &Db) {
    if db.published.is_empty() {
        ui.label("Nothing published yet (Edit › Publish…).");
        return;
    }
    ui.label(
        egui::RichText::new(
            "The last 20 publishes. Unpublish puts the real server's rows and the SQL folder's \
             files back as they were and takes the publish off this list; the sandbox keeps the \
             change, so it shows as waiting to publish again. forge refuses when the rows changed \
             since, and says why.",
        )
        .weak()
        .small(),
    );
    crate::fields::scroll()
        .id_salt("published_list")
        .show(ui, |ui| {
            for e in &db.published {
                ui.horizontal(|ui| {
                    let (state, color) = match e.state.as_str() {
                        "applied" => ("", egui::Color32::from_rgb(120, 220, 120)),
                        "undone" => ("unpublished", egui::Color32::GRAY),
                        "broken" => ("needs checking", egui::Color32::from_rgb(240, 110, 110)),
                        other => (other, egui::Color32::YELLOW),
                    };
                    ui.monospace(format!("#{}", e.id));
                    ui.label(&e.label);
                    if !state.is_empty() {
                        ui.colored_label(color, format!("({state})"));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if e.state == "applied"
                            && ui
                                .add_enabled(!db.publish_busy, egui::Button::new("Unpublish"))
                                .clicked()
                        {
                            edit.confirm = Some(Confirm::Unpublish {
                                id: e.id,
                                label: e.label.clone(),
                            });
                        }
                    });
                });
                egui::CollapsingHeader::new(egui::RichText::new(&e.created).weak().small())
                    .id_salt(("published", e.id))
                    .default_open(false)
                    .show(ui, |ui| {
                        for (target, ins, upd, del) in &e.targets {
                            ui.horizontal(|ui| {
                                ui.monospace(target);
                                ui.label(format!("+{ins} · {upd} changed · −{del}"));
                            });
                        }
                        if let Some(note) = &e.note {
                            ui.label(egui::RichText::new(note).italics().small());
                        }
                    });
                ui.separator();
            }
        });
}

fn confirm_window(ctx: &egui::Context, edit: &mut EditUi, db: &mut Db) {
    let Some(confirm) = edit.confirm.clone() else {
        return;
    };
    let (title, body, yes) = match &confirm {
        Confirm::Rebuild => (
            "Rebuild the sandbox",
            "Copy the real world database and data folders again, then make every change in the \
             history again on top. Changes that no longer fit are marked undone. Takes about a \
             minute; the real server is only read."
                .to_string(),
            "Rebuild",
        ),
        Confirm::Unpublish { id, label } => (
            "Unpublish",
            format!(
                "Unpublish #{id} ({label})?\n\nThe real server's rows and the SQL files go back to \
                 how they were before it. The sandbox keeps the change."
            ),
            "Unpublish",
        ),
    };
    // Esc = Cancel.
    let mut close = crate::esc::closes(ctx, egui::Id::new("forge_confirm"));
    egui::Window::new(title)
        .id(egui::Id::new("forge_confirm"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(body);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(yes).clicked() {
                    match &confirm {
                        Confirm::Rebuild => {
                            db.build_sandbox();
                            edit.show_sandbox = true;
                        }
                        Confirm::Unpublish { id, .. } => db.unpublish(*id),
                    }
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
    if close {
        edit.confirm = None;
    }
}

fn conflict_window(ctx: &egui::Context, db: &mut Db) {
    let Some(c) = db.conflict.clone() else {
        return;
    };
    // Esc = Cancel.
    let mut close = crate::esc::closes(ctx, egui::Id::new("forge_conflict"));
    let verb = if c.redo { "redo" } else { "undo" };
    egui::Window::new(format!("Can't {verb} that yet"))
        .id(egui::Id::new("forge_conflict"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(format!("#{} {}: {}.", c.id, c.label, c.message));
            if !c.blockers.is_empty() {
                ui.add_space(4.0);
                ui.label("In the way:");
                for (id, label) in &c.blockers {
                    ui.label(format!("  #{id} {label}"));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if !c.redo && !c.blockers.is_empty() {
                    let n = c.blockers.len();
                    if ui
                        .button(format!("Undo {} too", if n == 1 { "it" } else { "them" }))
                        .on_hover_text("Undo the later changes first (newest first), then this one")
                        .clicked()
                    {
                        let mut ids: Vec<u64> = c.blockers.iter().map(|b| b.0).collect();
                        ids.push(c.id);
                        db.undo(ids);
                        close = true;
                    }
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
    if close {
        db.conflict = None;
    }
}

/// The latest messages, bottom centre of the view.
fn toasts(ctx: &egui::Context, edit: &mut EditUi, now: f64) {
    edit.toasts.retain(|(_, at)| now - at < TOAST_SECS);
    if edit.toasts.is_empty() {
        return;
    }
    ctx.request_repaint();
    let view = ctx.available_rect();
    egui::Area::new(egui::Id::new("forge_toasts"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(egui::pos2(view.center().x, view.bottom() - 12.0))
        .interactable(false)
        .show(ctx, |ui| {
            for (text, _) in edit.toasts.iter().rev().take(4).rev() {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(560.0);
                    ui.label(text);
                });
            }
        });
}
