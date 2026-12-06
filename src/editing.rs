//! Editing's shortcuts in the world: undo, redo, delete the selected spawn, add a spawn. The
//! menu bar's buttons for them and every window (History, Publish, Add spawn, the undo
//! conflict question) are the page's (`ui/src/shell/`, [`crate::web`]).
//!
//! The work itself happens on the database thread ([`crate::db`], [`crate::history`]).

use bevy::prelude::*;

use crate::camera::UiCapture;
use crate::db::{Db, SpawnKind};
use crate::spawns::SpawnStore;

pub struct EditingPlugin;

impl Plugin for EditingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, edit_hotkeys);
    }
}

pub(crate) const NEEDS_SANDBOX: &str = "The sandbox isn't ready (Settings › Sandbox)";

/// Delete one spawn (no confirmation: it's one Ctrl+Z away).
pub fn delete_one(db: &Db, s: &crate::db::Spawn) {
    let what = match s.kind {
        SpawnKind::Creature => "creature",
        SpawnKind::GameObject => "gameobject",
    };
    db.delete(
        s.kind,
        vec![s.guid],
        format!("Delete {what} {} (guid {})", s.name, s.guid),
    );
}

/// Del (a Mac's delete key too) deletes the selection; Ctrl+Z / Ctrl+Shift+Z (⌘ on a Mac too)
/// undo and redo; N opens Add spawn (not Shift+A: that's the camera's fast strafe).
fn edit_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    capture: Res<UiCapture>,
    db: Res<Db>,
    store: Res<SpawnStore>,
    mode: Res<crate::mode::WorldMode>,
    mut web: ResMut<crate::web::WebOut>,
) {
    if capture.keyboard || !db.sandbox_ready() {
        return;
    }
    let ctrl = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    if !ctrl && !alt && mode.spawns() && keys.just_pressed(KeyCode::KeyN) {
        web.open("add-spawn", serde_json::json!({}));
    } else if ctrl && keys.just_pressed(KeyCode::KeyZ) {
        if shift {
            db.redo_latest();
        } else {
            db.undo_latest();
        }
    } else if mode.spawns() && keys.any_just_pressed([KeyCode::Delete, KeyCode::Backspace]) {
        // A Mac's "delete" key is Backspace.
        if let Some(s) = store.selected_spawn() {
            delete_one(&db, s);
        }
    }
}
