//! Esc gets out of every window in forge (Jacob's rule), one press at a time, in this order:
//! 1. a move, turn or placement under way is put back ([`crate::spawn_edit`] does that);
//! 2. a text box with the cursor in it lets go of it (egui does that);
//! 3. an open menu or dropdown closes (egui does that too);
//! 4. the topmost forge window closes (a prompt's Esc is its Cancel);
//! 5. with no window open, the world's selection is cleared ([`crate::spawns`]).
//!
//! [`decide`] runs before the world's input each frame and works out which of these a press is
//! for; each window calls [`closes`] with its id every frame it shows, and closes itself when
//! that returns true.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

pub struct EscPlugin;

impl Plugin for EscPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Esc>()
            .add_systems(Update, decide.before(crate::spawns::SpawnsSet));
    }
}

/// What this frame's Esc press is for.
#[derive(Resource, Default)]
pub struct Esc {
    /// No window, box or menu wants it: the world clears its selection.
    pub world: bool,
}

/// Where the windows shown in a pass register themselves (egui temp data).
fn shown_id() -> egui::Id {
    egui::Id::new("forge_esc_shown")
}

/// The window this frame's Esc closes (egui temp data).
fn closing_id() -> egui::Id {
    egui::Id::new("forge_esc_closing")
}

/// Called by every forge window, each frame it shows, with its id (the one given to
/// `Window::id` or `Modal::new`). True when Esc closes it this frame.
pub fn closes(ctx: &egui::Context, id: egui::Id) -> bool {
    ctx.data_mut(|d| {
        let shown: &mut Vec<egui::Id> = d.get_temp_mut_or_default(shown_id());
        if !shown.contains(&id) {
            shown.push(id);
        }
        d.get_temp::<Option<egui::Id>>(closing_id()).flatten() == Some(id)
    })
}

fn decide(
    mut contexts: EguiContexts,
    keys: Res<ButtonInput<KeyCode>>,
    tool: Res<crate::spawn_edit::SpawnEdit>,
    loading: Res<crate::loading::Loading>,
    mut esc: ResMut<Esc>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    // The windows that showed last pass; this pass registers them afresh.
    let shown: Vec<egui::Id> = ctx.data_mut(|d| {
        std::mem::take(d.get_temp_mut_or_default::<Vec<egui::Id>>(shown_id()))
    });
    let mut closing = None;
    esc.world = false;
    if keys.just_pressed(KeyCode::Escape)
        && !loading.active
        && !tool.busy()
        && !ctx.wants_keyboard_input()
        && !ctx.is_popup_open()
        && !egui::Popup::is_any_open(&ctx)
    {
        if shown.is_empty() {
            esc.world = true;
        } else {
            closing = topmost(&ctx, &shown);
        }
    }
    ctx.data_mut(|d| d.insert_temp(closing_id(), closing));
    Ok(())
}

/// The one of `shown` drawn on top (a modal, which isn't in the window order, counts as top).
fn topmost(ctx: &egui::Context, shown: &[egui::Id]) -> Option<egui::Id> {
    let order: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    shown.iter().copied().max_by_key(|id| {
        let modal = ctx.memory(|m| m.top_modal_layer()).is_some_and(|l| l.id == *id);
        let at = order.iter().rposition(|l| l.id == *id);
        (modal, at.map_or(0, |p| p + 1))
    })
}
