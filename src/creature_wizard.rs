//! "New creature" in the creature editor: one page over the editor (a modal: it dims the editor
//! and takes its clicks; Esc or Cancel discards). Name, level, faction, look and what it does;
//! the creature selected in the world, if any, lends its look (display and weapons), faction,
//! level and type to start from. Create adds one `creature_template` row to the sandbox as one
//! history entry ([`crate::creatures::new_creature`]); the editor then opens it.

use bevy_egui::egui;
use mysql::Value;

use crate::catalog::Catalogs;
use crate::creature_editor::{faction, Names, CLASSES, NPC_FLAGS, RANKS, TYPES};
use crate::creatures::NewCreature;
use crate::db::Db;
use crate::fields;
use crate::history::Row;
use crate::record::{self, int};

#[derive(Default)]
pub struct Wizard {
    open: bool,
    error: Option<String>,
    /// The values, as a row, so the editor's field widgets work on them.
    row: Row,
    /// Where the look came from: (entry, name).
    look_from: Option<(u32, String)>,
}

fn blank() -> Row {
    let int = |c: &str, v: i64| (c.to_string(), Value::Int(v));
    vec![
        int("entry", 0),
        ("name".into(), Value::Bytes(Vec::new())),
        ("subname".into(), Value::Bytes(Vec::new())),
        int("level_min", 1),
        int("level_max", 1),
        int("faction", 35),
        int("display_id1", 0),
        int("equipment_id", 0),
        int("rank", 0),
        int("type", 7),
        int("unit_class", 1),
        int("npc_flags", 0),
    ]
}

impl Wizard {
    /// Open it, starting from the creature selected in the world (its look, faction, level and
    /// type), if any.
    pub fn start(&mut self, db: &mut Db, selected: Option<u32>) {
        *self = Wizard {
            open: true,
            row: blank(),
            ..Default::default()
        };
        if let Some(s) = selected.and_then(|e| db.creatures.iter().find(|c| c.entry == e)) {
            let r = &mut self.row;
            record::set_int(r, "display_id1", s.display as i64);
            record::set_int(r, "equipment_id", s.equipment.max(0));
            record::set_int(r, "faction", s.faction);
            record::set_int(r, "level_min", s.level_min);
            record::set_int(r, "level_max", s.level_max);
            record::set_int(r, "type", s.kind);
            self.look_from = Some((s.entry, s.name.clone()));
        }
        db.ask_next_creature();
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    fn creature(&self) -> NewCreature {
        let r = &self.row;
        NewCreature {
            entry: int(r, "entry").max(0) as u32,
            name: record::text(r, "name"),
            subname: record::text(r, "subname"),
            level_min: int(r, "level_min"),
            level_max: int(r, "level_max"),
            faction: int(r, "faction"),
            display: int(r, "display_id1"),
            equipment: int(r, "equipment_id"),
            rank: int(r, "rank"),
            kind: int(r, "type"),
            class: int(r, "unit_class"),
            npc_flags: int(r, "npc_flags"),
        }
    }

    fn blocker(&self) -> Option<&'static str> {
        let r = &self.row;
        if record::text(r, "name").trim().is_empty() {
            Some("Give it a name")
        } else if int(r, "display_id1") == 0 {
            Some("Pick its look (a display)")
        } else if int(r, "entry") == 0 {
            Some("Waiting for a free id…")
        } else {
            None
        }
    }
}

/// The wizard, while open; returns the new creature's entry once it's added.
pub fn window(
    ctx: &egui::Context,
    w: &mut Wizard,
    names: &Names,
    cat: &Catalogs,
    factions: Option<&crate::reaction::Factions>,
    db: &mut Db,
) -> Option<u32> {
    if !w.open {
        return None;
    }
    // The next free id, shown only: the DB worker picks it again on Create.
    if let Some(e) = db.next_creature {
        record::set_int(&mut w.row, "entry", e as i64);
    }
    match db.creature_added.take() {
        Some(Ok(e)) => {
            w.open = false;
            return Some(e);
        }
        Some(Err(e)) => w.error = Some(e),
        None => {}
    }
    let mut cancel = crate::esc::closes(ctx, egui::Id::new("forge_new_creature"));
    let mut create = false;
    egui::Modal::new(egui::Id::new("forge_new_creature")).show(ctx, |ui| {
        ui.set_width(620.0);
        ui.heading("New creature");
        ui.separator();
        let r = &mut w.row;
        egui::Grid::new("forge_new_creature_grid")
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                crate::help::label(ui, "Name", "What players see over it and when they target it.");
                fields::line(ui, r, "name", 300.0);
                ui.end_row();
                crate::help::label(ui, "Subname", "A title shown under the name as <Subname> (\"<Weapon Merchant>\"); empty = none.");
                fields::line(ui, r, "subname", 300.0);
                ui.end_row();
                crate::help::label(ui, "Level", "The levels it spawns at: each spawn picks one between the two.");
                ui.horizontal(|ui| {
                    fields::number(ui, r, "level_min", (1, 63));
                    ui.label("to");
                    fields::number(ui, r, "level_max", (1, 63));
                });
                if int(r, "level_max") < int(r, "level_min") {
                    let m = int(r, "level_min");
                    record::set_int(r, "level_max", m);
                }
                ui.end_row();
                crate::help::label(ui, "Faction", "Whose side it's on: who it fights, who can talk to it, and its name's colour.");
                faction(ui, "new_creature_faction", r, &cat.faction_templates, factions, false);
                ui.end_row();
                crate::help::label(ui, "Look", "Its model and skin: a CreatureDisplayInfo.dbc id. Select a creature in the world before opening this to start from its look, weapons, faction, level and type.");
                ui.vertical(|ui| {
                    fields::id(ui, "new_creature_display", r, "display_id1", &names.displays, 1);
                    if let Some((e, n)) = &w.look_from {
                        ui.label(
                            egui::RichText::new(format!(
                                "Started from {n} ({e}), selected in the world: its look, \
                                 weapons, faction, level and type"
                            ))
                            .weak(),
                        );
                    }
                });
                ui.end_row();
                if int(r, "equipment_id") != 0 {
                    crate::help::label(ui, "Weapons", "The weapon set it starts with (from the creature you started from); None = no weapons. Change them in the editor afterwards.");
                    ui.horizontal(|ui| {
                        ui.label(format!("set {}", int(r, "equipment_id")));
                        if ui.small_button("🗑").on_hover_text("No weapons").clicked() {
                            record::set_int(r, "equipment_id", 0);
                        }
                    });
                    ui.end_row();
                }
                crate::help::label(ui, "Rank", "Normal, Elite, Rare, Rare elite or Boss: the dragon around its portrait, and elites are worth more XP.");
                let ranks: Vec<(i64, String)> =
                    RANKS.iter().map(|(v, n)| (*v, n.to_string())).collect();
                fields::choice(ui, "new_creature_rank", r, "rank", &ranks);
                ui.end_row();
                crate::help::label(ui, "Type", "Beast, Humanoid, Undead and so on: which spells and skills work on it (skinning, Hibernate, Shackle Undead …).");
                let types: Vec<(i64, String)> =
                    TYPES.iter().map(|(v, n)| (*v, n.to_string())).collect();
                fields::choice(ui, "new_creature_type", r, "type", &types);
                ui.end_row();
                crate::help::label(ui, "Class", crate::creature_editor::CLASS_HOVER);
                let classes: Vec<(i64, String)> =
                    CLASSES.iter().map(|(v, n)| (*v, n.to_string())).collect();
                fields::choice(ui, "new_creature_class", r, "unit_class", &classes);
                ui.end_row();
                crate::help::label(ui, "Services", "What players can do with it: talk, vendor, trainer, flight master, innkeeper and so on.");
                fields::tags(ui, "new_creature_flags", r, NPC_FLAGS, &[]);
                ui.end_row();
                crate::help::label(ui, "Id", "Its entry: the next free one, taken again when it's created.");
                fields::next_free_id(ui, "new_creature_id", int(r, "entry"));
                ui.end_row();
            });
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(
                "Everything else (stats, movement, loot…) starts at the usual values; change \
                 it in the editor afterwards.",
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
                } else if db.creature_busy {
                    "Adding…"
                } else {
                    blocker.unwrap_or("")
                };
                let r = ui
                    .add_enabled(
                        ready && blocker.is_none() && !db.creature_busy,
                        egui::Button::new("✚ Create creature"),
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
        db.add_creature(w.creature());
    }
    None
}
