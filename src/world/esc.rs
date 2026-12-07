//! Esc gets out of everything in forge (rule), one press at a time, in this order:
//! 1. a move, turn or placement under way is put back ([`crate::world::spawn_edit`] does that);
//! 2. whatever the page has open closes, topmost first: a box being typed in lets go, a menu or
//!    dropdown closes, then the window (a prompt's Esc is its Cancel). The page does that
//!    itself (`ui/src/kit/keyboard/`); it has the keyboard while anything of its is open;
//! 3. the minimap closes (it is the page's, but it leaves the keyboard with the world so you
//!    can fly with it open, so its Esc comes through here);
//! 4. with nothing open, the world's selection is cleared ([`crate::world::spawns`]).
//!
//! [`decide`] runs before the world's input each frame and says whether a press is the world's.

use bevy::prelude::*;

pub struct EscPlugin;

impl Plugin for EscPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Esc>()
            .add_systems(Update, decide.before(crate::world::spawns::SpawnsSet));
    }
}

/// What this frame's Esc press is for.
#[derive(Resource, Default)]
pub struct Esc {
    /// Nothing on the page wants it: the world clears its selection.
    pub world: bool,
}

fn decide(
    keys: Res<ButtonInput<KeyCode>>,
    tool: Res<crate::world::spawn_edit::SpawnEdit>,
    capture: Res<crate::world::camera::UiCapture>,
    minimap: Option<Res<crate::web::WebMinimap>>,
    mut out: ResMut<crate::web::WebOut>,
    mut esc: ResMut<Esc>,
) {
    let pressed = keys.just_pressed(KeyCode::Escape) && !capture.keyboard && !tool.busy();
    if pressed && minimap.is_some_and(|m| m.open()) {
        out.msgs.push(serde_json::json!({ "t": "minimap.toggle" }));
        esc.world = false;
        return;
    }
    esc.world = pressed;
}
