//! "New object" in the gameobject editor: one page over the editor (a modal: it dims the editor
//! and takes its clicks; Esc or Cancel discards). Name, type, model, size and faction; the
//! gameobject selected in the world, if any, lends its model, size and type to start from.
//! Create adds one `gameobject_template` row to the sandbox as one history entry
//! ([`crate::gameobjects::new_gameobject`]); the editor then opens it.

use bevy_egui::egui;
use mysql::Value;

use crate::catalog::Catalogs;
use crate::db::Db;
use crate::fields;
use crate::gameobjects::NewGo;
use crate::go_editor::GoNames;
use crate::history::Row;
use crate::record::{self, int};

#[derive(Default)]
pub struct Wizard {
    open: bool,
    error: Option<String>,
    /// The values, as a row, so the editor's field widgets work on them.
    row: Row,
    /// Where the model came from: (entry, name).
    look_from: Option<(u32, String)>,
}

fn blank() -> Row {
    let int = |c: &str, v: i64| (c.to_string(), Value::Int(v));
    vec![
        int("entry", 0),
        ("name".into(), Value::Bytes(Vec::new())),
        int("type", 10),
        int("displayId", 0),
        ("size".into(), Value::Float(1.0)),
        int("faction", 0),
    ]
}

impl Wizard {
    /// Open it, starting from the gameobject selected in the world (its model, size and type),
    /// if any.
    pub fn start(&mut self, db: &mut Db, selected: Option<u32>) {
        *self = Wizard {
            open: true,
            row: blank(),
            ..Default::default()
        };
        if let Some(s) = selected.and_then(|e| db.gos.iter().find(|g| g.entry == e)) {
            let r = &mut self.row;
            record::set_int(r, "displayId", s.display as i64);
            record::set_int(r, "type", s.kind);
            self.look_from = Some((s.entry, s.name.clone()));
        }
        db.ask_next_go();
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    fn object(&self) -> NewGo {
        let r = &self.row;
        NewGo {
            entry: int(r, "entry").max(0) as u32,
            name: record::text(r, "name"),
            kind: int(r, "type"),
            display: int(r, "displayId"),
            size: record::float(r, "size"),
            faction: int(r, "faction"),
        }
    }

    fn blocker(&self) -> Option<&'static str> {
        let r = &self.row;
        if record::text(r, "name").trim().is_empty() {
            Some("Give it a name")
        } else if int(r, "displayId") == 0 {
            Some("Pick its model (a display)")
        } else if int(r, "entry") == 0 {
            Some("Waiting for a free id…")
        } else {
            None
        }
    }
}

/// The wizard, while open; returns the new gameobject's entry once it's added.
pub fn window(
    ctx: &egui::Context,
    w: &mut Wizard,
    names: &GoNames,
    cat: &Catalogs,
    factions: Option<&crate::reaction::Factions>,
    db: &mut Db,
) -> Option<u32> {
    if !w.open {
        return None;
    }
    // The next free id, shown only: the DB worker picks it again on Create.
    if let Some(e) = db.next_go {
        record::set_int(&mut w.row, "entry", e as i64);
    }
    match db.go_added.take() {
        Some(Ok(e)) => {
            w.open = false;
            return Some(e);
        }
        Some(Err(e)) => w.error = Some(e),
        None => {}
    }
    let mut cancel = crate::esc::closes(ctx, egui::Id::new("forge_new_go"));
    let mut create = false;
    egui::Modal::new(egui::Id::new("forge_new_go")).show(ctx, |ui| {
        ui.set_width(620.0);
        ui.heading("New gameobject");
        ui.separator();
        let r = &mut w.row;
        egui::Grid::new("forge_new_go_grid")
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                crate::help::label(ui, "Name", "What players see over it and in its tooltip.");
                fields::line(ui, r, "name", 300.0);
                ui.end_row();
                crate::help::label(ui, "Type", "What kind of object it is (door, chest, chair, trap …): it decides what the object does. Hover a type in the list for a line on it; its settings are set in the editor afterwards.");
                crate::go_editor::type_choice(ui, "new_go_type", r);
                ui.end_row();
                crate::help::label(ui, "Model", "Its model: a GameObjectDisplayInfo.dbc id. Select a gameobject in the world before opening this to start from its model and type.");
                ui.vertical(|ui| {
                    fields::id(ui, "new_go_display", r, "displayId", &names.displays, 1);
                    if let Some((e, n)) = &w.look_from {
                        let hint = format!("Started from {n} ({e}), selected in the world: its model and type");
                        ui.label(egui::RichText::new(hint).weak());
                    }
                });
                ui.end_row();
                crate::help::label(ui, "Size", "How big it's drawn: 1 = the model's own size.");
                fields::decimal(ui, r, "size");
                ui.end_row();
                crate::help::label(ui, "Faction", "Whose side it's on; 0 = none, as most objects have (a wild object, hostile to everyone, which matters for traps).");
                crate::creature_editor::faction(
                    ui,
                    "new_go_faction",
                    r,
                    &cat.faction_templates,
                    factions,
                    true,
                );
                ui.end_row();
                crate::help::label(ui, "Id", "Its entry: the next free one, taken again when it's created.");
                fields::next_free_id(ui, "new_go_id", int(r, "entry"));
                ui.end_row();
            });
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "What it does (its lock, loot, spell…) is set in the editor afterwards.",
            )
            .weak(),
        );
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Cancel").on_hover_text("Close without adding anything").clicked() {
                cancel = true;
            }
            if let Some(e) = &w.error {
                ui.colored_label(egui::Color32::from_rgb(240, 120, 100), e);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ready = db.sandbox_ready();
                let blocker = w.blocker();
                let why = if !ready {
                    crate::editing::NEEDS_SANDBOX
                } else if db.go_busy {
                    "Adding…"
                } else {
                    blocker.unwrap_or("")
                };
                let r = ui
                    .add_enabled(
                        ready && blocker.is_none() && !db.go_busy,
                        egui::Button::new("✚ Create gameobject"),
                    )
                    .on_hover_text("Add it to the sandbox as one history entry")
                    .on_disabled_hover_text(why);
                if r.clicked() {
                    create = true;
                }
                if let Some(b) = blocker {
                    ui.label(egui::RichText::new(b).weak());
                }
            });
        });
    });
    if cancel {
        w.open = false;
    }
    if create {
        w.error = None;
        db.add_go(w.object());
    }
    None
}
