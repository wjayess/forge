//! "✚ New display" in the display editor: one page over the editor (a modal; Esc or Cancel
//! discards). A new display is a copy of one (its skins, size, voice, humanoid look as a look of
//! its own, server values), optionally on another model, or a plain one on a model. The open
//! display, else the one worn by the creature selected in the world, is the copy to start from.
//! Create adds it to the sandbox's client tables as one history entry
//! ([`crate::displays::new_display`]); the editor then opens it.

use bevy_egui::egui;
use mysql::Value;

use crate::db::Db;
use crate::display_editor::Names;
use crate::fields;
use crate::history::Row;
use crate::record::{self, int};

#[derive(Default)]
pub struct Wizard {
    open: bool,
    error: Option<String>,
    /// The values, as a row, so the editor's field widgets work on them.
    row: Row,
}

fn blank(base: u32) -> Row {
    let int = |c: &str, v: i64| (c.to_string(), Value::Int(v));
    vec![int("id", 0), int("base", i64::from(base)), int("model", 0)]
}

impl Wizard {
    /// Open it, copying `base` (0 = none).
    pub fn start(&mut self, db: &mut Db, base: u32) {
        *self = Wizard {
            open: true,
            row: blank(base),
            ..Default::default()
        };
        db.ask_next_display();
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    fn blocker(&self) -> Option<&'static str> {
        let r = &self.row;
        if int(r, "base") == 0 && int(r, "model") == 0 {
            Some("Pick a display to copy or a model")
        } else if int(r, "id") == 0 {
            Some("Waiting for a free id…")
        } else {
            None
        }
    }
}

/// The wizard, while open; returns the new display's id once it's added.
pub fn window(ctx: &egui::Context, w: &mut Wizard, names: &Names, db: &mut Db) -> Option<u32> {
    if !w.open {
        return None;
    }
    // The next free id, shown only: the DB worker picks it again on Create.
    if let Some(id) = db.next_display {
        record::set_int(&mut w.row, "id", i64::from(id));
    }
    match db.display_added.take() {
        Some(Ok(id)) => {
            w.open = false;
            return Some(id);
        }
        Some(Err(e)) => w.error = Some(e),
        None => {}
    }
    let mut cancel = crate::esc::closes(ctx, egui::Id::new("forge_new_display"));
    let mut create = false;
    egui::Modal::new(egui::Id::new("forge_new_display")).show(ctx, |ui| {
        ui.set_width(620.0);
        ui.heading("New display");
        ui.separator();
        let r = &mut w.row;
        egui::Grid::new("forge_new_display_grid")
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                crate::help::label(ui, "Copy of", "The display it starts as: its model, skins, size, click voice, humanoid look (as a look of its own, so changing it never changes the original) and server values. 0 = start plain, on the model below. The display open in the editor, else the one the creature selected in the world wears, is filled in.");
                fields::id(ui, "new_display_base", r, "base", &names.display_names, 1);
                ui.end_row();
                crate::help::label(ui, "Model", "Its model, if not the copied display's. Needed when it copies nothing. 0 = the copied display's.");
                fields::id(ui, "new_display_model", r, "model", &names.models, 1);
                ui.end_row();
                crate::help::label(ui, "Id", "Its id: the next free one, taken again when it's created.");
                fields::next_free_id(ui, "new_display_id", int(r, "id"));
                ui.end_row();
            });
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Its look, voice and sizes are set in the editor afterwards.").weak());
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
                } else if db.display_busy {
                    "Adding…"
                } else {
                    blocker.unwrap_or("")
                };
                if ui
                    .add_enabled(
                        ready && blocker.is_none() && !db.display_busy,
                        egui::Button::new("✚ Create display"),
                    )
                    .on_hover_text("Add it to the sandbox as one history entry")
                    .on_disabled_hover_text(why)
                    .clicked()
                {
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
        let (base, model) = (int(&w.row, "base").max(0) as u32, int(&w.row, "model").max(0) as u32);
        let label = match names.models.name(model) {
            Some(n) => n.to_string(),
            None => names
                .display_names
                .name(base)
                .map(|n| n.split(" · ").next().unwrap_or(n).to_string())
                .unwrap_or_else(|| "copy".to_string()),
        };
        db.add_display(base, model, label);
    }
    None
}
