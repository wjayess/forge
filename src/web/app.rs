//! What every web window needs to know about forge, pushed as the "app" topic whenever it
//! changes: the database's state, the history's counter (editors re-read their
//! record when it moves) and the spawn selected in the world. Also the page's "a modal window
//! is open" message, who has the mouse and keyboard ([`UiCapture`]), Undo / Redo for the
//! page, `app.zone` (the zone the camera is in) and the world keys that open a page window.

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::world::camera::UiCapture;
use crate::db::Db;
use crate::records::spawns::SpawnKind;
use crate::world::nav::{Teleport, TeleportView};

use super::{WebKeys, WebModal, WebMsgs, WebOut};

#[derive(Resource, Default)]
pub struct AppState {
    /// The "app" topic as last pushed (pushed again only when it differs).
    sent: Option<String>,
}

/// A malformed forge.toml says so at startup (Settings shows it too).
pub fn config_error(cfg: Res<crate::startup::config::ForgeConfig>, mut db: ResMut<Db>) {
    if let Some(e) = &cfg.error {
        db.notices.push(format!("forge.toml has an error: {e}"));
    }
}

/// F frames the selection; Ctrl/⌘+F opens Find spawn.
pub fn hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    capture: Res<UiCapture>,
    store: Res<crate::world::spawns::SpawnStore>,
    mut out: ResMut<WebOut>,
    mut teleport: MessageWriter<Teleport>,
) {
    if capture.keyboard || !keys.just_pressed(KeyCode::KeyF) {
        return;
    }
    if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::SuperLeft, KeyCode::SuperRight]) {
        out.open("find", json!({}));
    } else if let (Some(s), Some(map)) = (store.selected_spawn(), store.map) {
        teleport.write(Teleport { map, pos: s.pos, view: TeleportView::Frame });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn drive(
    mut state: ResMut<AppState>,
    db: Res<Db>,
    store: Res<crate::world::spawns::SpawnStore>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
    mut modal: ResMut<WebModal>,
    mut spawn_edit: ResMut<crate::world::spawn_edit::SpawnEdit>,
    (owner, loading, mut capture): (Res<WebKeys>, Res<crate::world::loading::Loading>, ResMut<UiCapture>),
    nav: Res<crate::world::nav::NavReadout>,
) {
    if msgs.ready() {
        state.sent = None;
        modal.0 = false;
    }
    // A window that watches "app" just opened: it gets the current state at once.
    if msgs.of("sub").any(|m| m["topic"] == "app") {
        state.sent = None;
    }
    for m in msgs.of("modal") {
        let open = m["open"].as_bool().unwrap_or(false);
        // A window opening over the world puts back a move, turn or placement under way (the
        // world gets no clicks or keys while it is open).
        if open && !modal.0 {
            spawn_edit.stop();
        }
        modal.0 = open;
    }
    // Who has the mouse and the keyboard. The loading screen takes both while it is up; so
    // does a window (the world is behind it, not part of it). A click on anything the page
    // draws never reaches the world at all, so the mouse needs no more than that; the
    // keyboard is the page's whenever it says so (a menu open, a box typed in).
    let covered = loading.active || loading.held || modal.0;
    capture.pointer = covered;
    capture.keyboard = covered || owner.0;
    // `app.zone`: the zone the camera is in (AreaTable id; null outside any), for wizards that
    // start there.
    for c in msgs.calls("app.zone") {
        out.reply(c.id, Ok(json!(nav.zone_id)));
    }
    // Ctrl/⌘+Z in a web window: Undo and Redo.
    for c in msgs.calls("edit.") {
        let result = match c.name {
            _ if !db.is_connected() => Err(crate::world::editing::NEEDS_DATABASE.to_string()),
            "edit.undo" => {
                db.undo_latest();
                Ok(())
            }
            "edit.redo" => {
                db.redo_latest();
                Ok(())
            }
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result.map(|()| Value::Null));
    }
    let selection = store.selected_spawn().map(|s| {
        json!({
            "kind": if s.kind == SpawnKind::Creature { "creature" } else { "gameobject" },
            "entry": s.entry,
            "guid": s.guid,
            "name": s.name,
            "display": s.display_id,
            "faction": s.faction,
        })
    });
    let now = json!({
        "connected": db.is_connected(),
        "history": db.history_gen,
        "selection": selection,
    });
    let text = now.to_string();
    if state.sent.as_deref() != Some(&text) {
        state.sent = Some(text);
        out.push("app", now);
    }
}
