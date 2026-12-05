//! Tab in forge's windows (Jacob's rule): from the box being typed in to the next one in the
//! same window (Shift+Tab: the one before), in the order they're drawn, wrapping around. Only
//! boxes you type in (text and numbers), never buttons or menus, and never out of the window.
//!
//! egui never sees Tab ([`crate::ui`] takes it out of its input), so its own focus moves don't
//! happen. Instead each typing field registers itself as it's drawn ([`field`]); at the end of
//! the pass [`tab`] moves the focus along that list. With no box focused, Tab is the world's
//! (the spawn nearest the middle of the screen).

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

/// The typing fields drawn this pass, in order: (window layer, widget id).
#[derive(Clone, Default)]
struct Fields(Vec<(egui::LayerId, egui::Id)>);

fn key() -> egui::Id {
    egui::Id::new("forge_tab_fields")
}

/// Note a field Tab can move to (call it with the field's response, as it's drawn).
pub fn field(ui: &egui::Ui, r: &egui::Response) {
    let layer = ui.layer_id();
    ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Fields>(key())
            .0
            .push((layer, r.id))
    });
    // Reached by Tab: bring it into view.
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
}

/// `ui.add(widget)` for a typing field (a text box or number box): Tab can move to it.
pub fn add(ui: &mut egui::Ui, widget: impl egui::Widget) -> egui::Response {
    let r = ui.add(widget);
    field(ui, &r);
    r
}

/// Start the pass's list (first in the egui pass).
pub fn begin(mut contexts: EguiContexts) -> Result {
    let ctx = contexts.ctx_mut()?;
    ctx.data_mut(|d| d.insert_temp(key(), Fields::default()));
    Ok(())
}

/// Tab / Shift+Tab: move the focus to the next / previous field of the focused one's window.
pub fn tab(mut contexts: EguiContexts, keys: Res<ButtonInput<KeyCode>>) -> Result {
    if !keys.just_pressed(KeyCode::Tab) {
        return Ok(());
    }
    let back = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let ctx = contexts.ctx_mut()?;
    let Some(focused) = ctx.memory(|m| m.focused()) else {
        return Ok(());
    };
    let fields: Fields = ctx.data(|d| d.get_temp(key())).unwrap_or_default();
    if let Some(next) = next_field(&fields.0, focused, back) {
        ctx.memory_mut(|m| m.request_focus(next));
    }
    Ok(())
}

/// The field after (or before) `focused` among those in its window, wrapping around.
fn next_field(
    fields: &[(egui::LayerId, egui::Id)],
    focused: egui::Id,
    back: bool,
) -> Option<egui::Id> {
    let layer = fields.iter().find(|(_, id)| *id == focused)?.0;
    let mut same: Vec<egui::Id> = Vec::new();
    for (l, id) in fields {
        // A field drawn twice in a pass counts once.
        if *l == layer && !same.contains(id) {
            same.push(*id);
        }
    }
    let i = same.iter().position(|id| *id == focused)?;
    let n = same.len();
    let j = if back { (i + n - 1) % n } else { (i + 1) % n };
    (j != i).then(|| same[j])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_stays_in_the_window_and_wraps() {
        let a = egui::LayerId::new(egui::Order::Middle, egui::Id::new("a"));
        let b = egui::LayerId::new(egui::Order::Middle, egui::Id::new("b"));
        let id = |n: u32| egui::Id::new(n);
        let f = vec![(a, id(1)), (b, id(9)), (a, id(2)), (a, id(3))];
        assert_eq!(next_field(&f, id(1), false), Some(id(2)));
        assert_eq!(next_field(&f, id(3), false), Some(id(1)));
        assert_eq!(next_field(&f, id(1), true), Some(id(3)));
        // Alone in its window: nowhere to go.
        assert_eq!(next_field(&f, id(9), false), None);
        // Not a typing field: Tab does nothing.
        assert_eq!(next_field(&f, id(7), false), None);
    }
}
