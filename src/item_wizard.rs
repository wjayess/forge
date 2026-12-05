//! "New item" in the item editor: one page over the editor (a modal: it dims the editor and
//! takes its clicks; Esc or Cancel discards). Name, kind, slot, quality, levels and model; the
//! item open in the editor, if any, lends its kind, slot, model and how it's carried
//! ([`crate::items::LIKE_COLUMNS`]), never its stats. Create adds one `item_template` row to
//! the sandbox as one history entry ([`crate::items::new_item`]); the editor then opens it.

use bevy_egui::egui;
use mysql::Value;

use crate::db::Db;
use crate::fields;
use crate::history::Row;
use crate::item_editor::ItemNames;
use crate::item_types as it;
use crate::items::{ItemRecord, NewItem, LIKE_COLUMNS, TEMPLATE};
use crate::record::{self, int};

#[derive(Default)]
pub struct Wizard {
    open: bool,
    error: Option<String>,
    /// The values, as a row, so the editor's field widgets work on them.
    row: Row,
    /// The item it started from: (entry, name), and the columns it lends.
    like_from: Option<(u32, String)>,
    like: Vec<(String, Value)>,
}

fn blank() -> Row {
    let int = |c: &str, v: i64| (c.to_string(), Value::Int(v));
    vec![
        int("entry", 0),
        ("name".into(), Value::Bytes(Vec::new())),
        int("class", 15),
        int("subclass", 0),
        int("inventory_type", 0),
        int("quality", 1),
        int("item_level", 1),
        int("required_level", 0),
        int("display_id", 0),
    ]
}

impl Wizard {
    /// Open it, starting from `from` (the item open in the editor), if any.
    pub fn start(&mut self, db: &mut Db, from: Option<&ItemRecord>) {
        *self = Wizard {
            open: true,
            row: blank(),
            ..Default::default()
        };
        if let Some(f) = from {
            if let Some(src) = f.effective().and_then(|i| f.record.rows(TEMPLATE).get(i)) {
                let r = &mut self.row;
                for c in ["class", "subclass", "inventory_type", "quality", "item_level", "required_level", "display_id"] {
                    record::set_int(r, c, int(src, c));
                }
                self.like = LIKE_COLUMNS
                    .iter()
                    .filter_map(|c| record::get(src, c).map(|v| (c.to_string(), v.clone())))
                    .collect();
                self.like_from = Some((f.entry, record::text(src, "name")));
            }
        }
        db.ask_next_item();
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    fn item(&self) -> NewItem {
        let r = &self.row;
        NewItem {
            entry: int(r, "entry").max(0) as u32,
            name: record::text(r, "name"),
            class: int(r, "class"),
            subclass: int(r, "subclass"),
            slot: int(r, "inventory_type"),
            quality: int(r, "quality"),
            item_level: int(r, "item_level"),
            required_level: int(r, "required_level"),
            display: int(r, "display_id"),
            like: self.like.clone(),
        }
    }

    fn blocker(&self) -> Option<&'static str> {
        let r = &self.row;
        if record::text(r, "name").trim().is_empty() {
            Some("Give it a name")
        } else if int(r, "display_id") == 0 {
            Some("Pick its model (a display)")
        } else if int(r, "entry") == 0 {
            Some("Waiting for a free id…")
        } else {
            None
        }
    }
}

fn opts(list: &[(i64, &str)]) -> Vec<(i64, String)> {
    list.iter().map(|(v, n)| (*v, n.to_string())).collect()
}

/// The wizard, while open; returns the new item's entry once it's added.
pub fn window(ctx: &egui::Context, w: &mut Wizard, names: &ItemNames, db: &mut Db) -> Option<u32> {
    if !w.open {
        return None;
    }
    // The next free id, shown only: the DB worker picks it again on Create.
    if let Some(e) = db.next_item {
        record::set_int(&mut w.row, "entry", e as i64);
    }
    match db.item_added.take() {
        Some(Ok(e)) => {
            w.open = false;
            return Some(e);
        }
        Some(Err(e)) => w.error = Some(e),
        None => {}
    }
    let mut cancel = crate::esc::closes(ctx, egui::Id::new("forge_new_item"));
    let mut create = false;
    egui::Modal::new(egui::Id::new("forge_new_item")).show(ctx, |ui| {
        ui.set_width(620.0);
        ui.heading("New item");
        ui.separator();
        let r = &mut w.row;
        egui::Grid::new("forge_new_item_grid")
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                crate::help::label(ui, "Name", "The item's name, in its quality's colour.");
                fields::line(ui, r, "name", 300.0);
                ui.end_row();
                crate::help::label(ui, "Kind", "Its class and subclass: weapon › sword, armor › plate, consumable › potion …");
                crate::item_editor::kind_choice(ui, "new_item_kind", r);
                ui.end_row();
                crate::help::label(ui, "Worn in", "The slot it's equipped in; Not equipped for anything else.");
                fields::choice(ui, "new_item_slot", r, "inventory_type", &opts(it::SLOTS));
                ui.end_row();
                crate::help::label(ui, "Quality", "Poor (grey) to Legendary (orange): its name's colour, and how loot rules and disenchanting treat it.");
                let now = int(r, "quality");
                egui::ComboBox::from_id_salt("new_item_quality")
                    .selected_text(
                        egui::RichText::new(it::QUALITIES.iter().find(|x| x.0 == now).map_or("?", |x| x.1))
                            .color(it::quality_color(now)),
                    )
                    .show_ui(ui, |ui| {
                        for (n, name, _) in it::QUALITIES {
                            let text = egui::RichText::new(*name).color(it::quality_color(*n));
                            if ui.selectable_label(*n == now, text).clicked() {
                                record::set_int(r, "quality", *n);
                            }
                        }
                    });
                ui.end_row();
                crate::help::label(ui, "Item level", "How strong it is meant to be; Blizzard's usual weapon damage follows it.");
                fields::number(ui, r, "item_level", (0, 255));
                ui.end_row();
                crate::help::label(ui, "Required level", "The level a player needs to use it; 0 = any.");
                fields::number(ui, r, "required_level", (0, 255));
                ui.end_row();
                crate::help::label(ui, "Model", "How it looks (and its icon): an ItemDisplayInfo.dbc id. Open an item before making a new one to start from its kind, slot, model and how it's carried.");
                ui.vertical(|ui| {
                    fields::id(ui, "new_item_display", r, "display_id", &names.displays, 1);
                    if let Some((e, n)) = &w.like_from {
                        let hint = format!("Started from {n} ({e}): its kind, slot, model and how it's carried");
                        ui.label(egui::RichText::new(hint).weak());
                    }
                });
                ui.end_row();
                crate::help::label(ui, "Id", "Its entry: the next free one, taken again when it's created.");
                fields::next_free_id(ui, "new_item_id", int(r, "entry"));
                ui.end_row();
            });
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Stats, damage, spells and prices are set in the editor afterwards.")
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
                } else if db.item_busy {
                    "Adding…"
                } else {
                    blocker.unwrap_or("")
                };
                let r = ui
                    .add_enabled(ready && blocker.is_none() && !db.item_busy, egui::Button::new("✚ Create item"))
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
        db.add_item(w.item());
    }
    None
}
