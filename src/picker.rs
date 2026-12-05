//! Edit › Add spawn… (N): pick a creature or gameobject template, then place it in the
//! world ([`crate::spawn_edit`]'s place mode). Search matches names (any part) or an entry
//! number; the list is every template the database thread read on connect, so searching costs
//! no queries.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::camera::UiCapture;
use crate::copy::copy_icon;
use crate::db::{Db, SpawnKind, TemplateEntry};
use crate::editing::EditUi;
use crate::spawn_edit::SpawnEdit;

pub struct PickerPlugin;

impl Plugin for PickerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PickerUi>()
            .add_systems(Update, open_on_shortcut);
    }
}

/// The picker's state.
#[derive(Resource)]
pub struct PickerUi {
    tab: SpawnKind,
    search: String,
    /// Picked lately, newest first.
    recent: Vec<(SpawnKind, u32)>,
    /// Put the cursor in the search box next frame.
    focus: bool,
    /// The matches for (tab, search, list): indices into [`Db::templates`].
    matches: Vec<usize>,
    matched_for: Option<(SpawnKind, String, usize)>,
}

impl Default for PickerUi {
    fn default() -> Self {
        Self {
            tab: SpawnKind::Creature,
            search: String::new(),
            recent: Vec::new(),
            focus: false,
            matches: Vec::new(),
            matched_for: None,
        }
    }
}

const RECENT: usize = 8;

/// N opens the picker (not Shift+A: Shift+A is the camera's fast strafe).
fn open_on_shortcut(
    keys: Res<ButtonInput<KeyCode>>,
    capture: Res<UiCapture>,
    mut edit_ui: ResMut<EditUi>,
    mut picker: ResMut<PickerUi>,
    mode: Res<crate::mode::WorldMode>,
) {
    if capture.keyboard || !mode.spawns() {
        return;
    }
    let modified = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
        KeyCode::AltLeft,
        KeyCode::AltRight,
    ]);
    if !modified && keys.just_pressed(KeyCode::KeyN) {
        edit_ui.show_add = true;
        picker.focus = true;
    }
}

fn row_text(t: &TemplateEntry) -> String {
    match t.kind {
        SpawnKind::Creature => {
            let level = if t.level.0 == t.level.1 {
                format!("{}", t.level.0)
            } else {
                format!("{}–{}", t.level.0, t.level.1)
            };
            if t.subname.is_empty() {
                format!("{}  ·  {level}", t.name)
            } else {
                format!("{} <{}>  ·  {level}", t.name, t.subname)
            }
        }
        SpawnKind::GameObject => {
            let kind = crate::ui::GAMEOBJECT_TYPES
                .get(t.go_type as usize)
                .copied()
                .unwrap_or("Gameobject");
            format!("{}  ·  {kind}", t.name)
        }
    }
}

/// The Add spawn window.
pub fn picker_window(
    mut contexts: EguiContexts,
    mut edit_ui: ResMut<EditUi>,
    mut picker: ResMut<PickerUi>,
    mut edit: ResMut<SpawnEdit>,
    db: Res<Db>,
    mode: Res<crate::mode::WorldMode>,
) -> Result {
    // Adding is a Spawn edit thing: leaving that mode closes the window.
    if !mode.spawns() {
        edit_ui.show_add = false;
    }
    if !edit_ui.show_add {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let picker = &mut *picker;
    let mut open = !crate::esc::closes(&ctx, egui::Id::new("forge_add_spawn"));
    let mut close = false;
    let ready = db.sandbox_ready();
    let templates = db.templates.clone();
    crate::windows::fixed(
        egui::Window::new("Add spawn").id(egui::Id::new("forge_add_spawn")),
        &ctx,
        Some(egui::vec2(440.0, 500.0)),
    )
        .open(&mut open)
        .show(&ctx, |ui| {
            if !ready {
                ui.label(crate::editing::NEEDS_SANDBOX);
                return;
            }
            ui.horizontal(|ui| {
                ui.selectable_value(&mut picker.tab, SpawnKind::Creature, "Creatures");
                ui.selectable_value(&mut picker.tab, SpawnKind::GameObject, "Gameobjects");
            });
            let search = crate::tabbing::add(ui, egui::TextEdit::singleline(&mut picker.search)
                    .hint_text("Name or entry")
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut picker.focus) {
                search.request_focus();
            }
            ui.label(
                egui::RichText::new(
                    "Click one, then click in the world to add it. Shift+click adds more; Esc stops.",
                )
                .weak()
                .small(),
            );

            let key = (picker.tab, picker.search.clone(), templates.len());
            if picker.matched_for.as_ref() != Some(&key) {
                let q = picker.search.trim().to_lowercase();
                let number = q.parse::<u32>().ok();
                picker.matches = templates
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.kind == picker.tab)
                    .filter(|(_, t)| {
                        q.is_empty() || Some(t.entry) == number || t.name_lc.contains(&q)
                    })
                    .map(|(i, _)| i)
                    .collect();
                // An exact entry first.
                if let Some(n) = number {
                    picker
                        .matches
                        .sort_by_key(|&i| templates[i].entry != n);
                }
                picker.matched_for = Some(key);
            }

            let placing = edit.placing();
            let mut pick: Option<(SpawnKind, u32)> = None;
            let mut row = |ui: &mut egui::Ui, t: &TemplateEntry, salt: &str| {
                ui.horizontal(|ui| {
                    let on = placing == Some((t.kind, t.entry));
                    if ui
                        .selectable_label(on, row_text(t))
                        .on_hover_text("Place it in the world")
                        .clicked()
                    {
                        pick = Some((t.kind, t.entry));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        copy_icon(ui, ("picker", salt, t.entry), t.entry.to_string());
                        ui.monospace(t.entry.to_string());
                    });
                });
            };

            let recent: Vec<&TemplateEntry> = picker
                .recent
                .iter()
                .filter(|(k, _)| *k == picker.tab)
                .filter_map(|&(k, e)| templates.iter().find(|t| t.kind == k && t.entry == e))
                .collect();
            if !recent.is_empty() && picker.search.trim().is_empty() {
                ui.label(egui::RichText::new("Recent").strong());
                for t in recent {
                    row(ui, t, "recent");
                }
                ui.separator();
            }
            ui.label(format!("{} templates", picker.matches.len()));
            let row_h = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
            let matches = &picker.matches;
            crate::fields::scroll()
                .auto_shrink([false, false])
                .show_rows(ui, row_h, matches.len(), |ui, range| {
                    for &i in &matches[range] {
                        row(ui, &templates[i], "list");
                    }
                });
            if let Some((kind, entry)) = pick {
                // The window sits over the middle of the view: it gets out of the way of the
                // placing (N brings it back).
                close = true;
                edit.place(kind, entry);
                picker.recent.retain(|r| *r != (kind, entry));
                picker.recent.insert(0, (kind, entry));
                picker.recent.truncate(RECENT);
            }
        });
    edit_ui.show_add = open && !close;
    Ok(())
}
