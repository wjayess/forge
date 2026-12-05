//! Copy to clipboard, the only way to take text out of forge's panels: no label is selectable
//! ([`no_text_selection`]), and IDs, names, coordinates and paths get a small 📋 icon beside them
//! that copies the value and turns into a green ✔ for a moment.

use bevy_egui::egui;

/// How long the ✔ shows after a copy, in seconds.
const CONFIRM_SECS: f64 = 1.5;
const COPIED: egui::Color32 = egui::Color32::from_rgb(90, 200, 90);

/// Turn off text selection in every label, in both themes. Text inside input boxes stays
/// editable and selectable.
pub fn no_text_selection(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| s.interaction.selectable_labels = false);
}

/// When the copy keyed by `salt` last happened, if it's still within the ✔ window.
fn recently_copied(ui: &egui::Ui, id: egui::Id) -> bool {
    let now = ui.input(|i| i.time);
    ui.data(|d| d.get_temp::<f64>(id))
        .is_some_and(|t| now - t < CONFIRM_SECS)
}

fn mark_copied(ui: &egui::Ui, id: egui::Id, value: String) {
    let now = ui.input(|i| i.time);
    ui.ctx().copy_text(value);
    ui.data_mut(|d| d.insert_temp(id, now));
}

/// A small 📋 that copies `value`; `salt` names the spot, so two icons with the same value don't
/// share their ✔.
pub fn copy_icon(ui: &mut egui::Ui, salt: impl std::hash::Hash, value: impl Into<String>) {
    let id = egui::Id::new(("forge_copy", salt));
    let done = recently_copied(ui, id);
    let icon = if done {
        egui::RichText::new("✔").color(COPIED)
    } else {
        egui::RichText::new("📋").weak()
    };
    let response = ui
        .add(egui::Button::new(icon.small()).frame(false))
        .on_hover_text(if done { "Copied" } else { "Copy" });
    if response.clicked() {
        mark_copied(ui, id, value.into());
    }
}
