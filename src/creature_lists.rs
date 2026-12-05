//! The creature editor's AI line. Its drops, weapons, vendor items, trainer spells, gossip
//! menu, spell list and AI events are edited in place ([`crate::creature_drops`]).

use bevy_egui::egui;

use crate::history::Row;

/// The AIs VMaNGOS knows by name (`ai_name`), with what each does.
const AIS: &[(&str, &str)] = &[
    ("", "Default (by its type and flags)"),
    ("EventAI", "EventAI (runs its AI events)"),
    ("GuardAI", "GuardAI (a city guard)"),
    ("BasicAI", "BasicAI (melee only)"),
    ("NullAI", "NullAI (does nothing)"),
    ("TotemAI", "TotemAI (a totem)"),
];

/// Behaviour's AI line: which AI (its events are the box below it, `creature_drops::ai_events`).
pub(crate) fn ai(ui: &mut egui::Ui, q: &mut Row) {
    let now = crate::record::text(q, "ai_name");
    ui.horizontal_wrapped(|ui| {
        let shown = AIS
            .iter()
            .find(|(n, _)| *n == now)
            .map_or_else(|| now.clone(), |(_, label)| label.to_string());
        let mut pick = None;
        egui::ComboBox::from_id_salt("forge_ai_name")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (n, label) in AIS {
                    if ui.selectable_label(*n == now, *label).clicked() {
                        pick = Some(*n);
                    }
                }
            });
        if let Some(n) = pick {
            crate::record::set_text(q, "ai_name", n);
        }
    });
}
