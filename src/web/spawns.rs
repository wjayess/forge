//! A web editor's spawn buttons (🎯 N spawns, ✚ Place one), for kinds placed in the world:
//!
//! - `spawn.count {kind, entry}` → how many spawns of it there are (`kind`: "creature" or
//!   "gameobject"), counted again after the history moves;
//! - `spawn.goto {kind, entry}`: the nearest one (the camera's map first) is looked up, the
//!   camera flies to it and selects it once it's in; answered when it's found (or not);
//! - `spawn.place {kind, entry}`: start placing one, as N does (the page closed its window);
//! - topic `spawn.templates`: every creature and gameobject template for the Add spawn window
//!   (`[kind, entry, name, subname, level_min, level_max, go_type]`, kind 0 = creature, the
//!   type as its name), sent
//!   once the page asks for it and again when the templates change.

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::Db;
use crate::records::spawns::SpawnKind;

use super::{WebMsgs, WebOut};

#[derive(Resource, Default)]
pub struct WebSpawns {
    /// `spawn.count` calls waiting for the counts: (call, kind, entry).
    counts: Vec<(u64, SpawnKind, u32)>,
    /// [`Db::history_gen`] the counts were last asked at.
    asked: Option<u64>,
    /// A `spawn.goto` waiting for its spawn: (call, kind, entry).
    going: Option<(u64, SpawnKind, u32)>,
    /// The page asked for `spawn.templates`, and the list it has (by its address).
    wants_templates: bool,
    templates: Option<usize>,
}

fn kind_of(args: &Value) -> Result<SpawnKind, String> {
    match args["kind"].as_str() {
        Some("creature") => Ok(SpawnKind::Creature),
        Some("gameobject") => Ok(SpawnKind::GameObject),
        other => Err(format!("no spawn kind {other:?}")),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn drive(
    mut st: ResMut<WebSpawns>,
    mut db: ResMut<Db>,
    nav: Res<crate::world::nav::NavReadout>,
    mut tool: ResMut<crate::world::spawn_edit::SpawnEdit>,
    mut teleport: MessageWriter<crate::world::nav::Teleport>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
) {
    let st = &mut *st;
    if msgs.ready() {
        *st = WebSpawns::default();
    }
    for c in msgs.calls("spawn.") {
        let entry = c.args["entry"].as_u64().unwrap_or(0) as u32;
        let kind = match kind_of(c.args) {
            Ok(k) => k,
            Err(e) => {
                out.reply(c.id, Err(e));
                continue;
            }
        };
        match c.name {
            "spawn.count" => st.counts.push((c.id, kind, entry)),
            "spawn.goto" => {
                if let Some((old, _, _)) = st.going.take() {
                    out.reply(old, Err("another Go to came first".into()));
                }
                db.find_spawn(kind, entry, nav.map.unwrap_or(0), nav.pos);
                st.going = Some((c.id, kind, entry));
            }
            "spawn.place" => {
                if db.is_connected() {
                    tool.place(kind, entry);
                    out.reply(c.id, Ok(Value::Null));
                } else {
                    out.reply(c.id, Err(crate::world::editing::NEEDS_DATABASE.into()));
                }
            }
            other => out.reply(c.id, Err(format!("forge has no \"{other}\""))),
        }
    }

    if msgs.of("sub").any(|m| m["topic"] == "spawn.templates") {
        st.wants_templates = true;
        st.templates = None;
    }
    let at = std::sync::Arc::as_ptr(&db.templates) as usize;
    if st.wants_templates && st.templates != Some(at) && db.is_connected() {
        st.templates = Some(at);
        let all: Vec<Value> = db
            .templates
            .iter()
            .map(|t| {
                let go_type = crate::records::gameobjects::types::type_name(i64::from(t.go_type));
                json!([u8::from(t.kind == SpawnKind::GameObject), t.entry, t.name, t.subname, t.level.0, t.level.1, go_type])
            })
            .collect();
        out.push("spawn.templates", json!(all));
    }

    // The counts: asked again once the history has moved since.
    if !st.counts.is_empty() && db.is_connected() {
        if st.asked != Some(db.history_gen) {
            st.asked = Some(db.history_gen);
            db.spawn_counts = None;
            db.ask_spawn_counts();
        }
        if let Some(counts) = &db.spawn_counts {
            for (call, kind, entry) in st.counts.drain(..) {
                out.reply(call, Ok(json!(counts.get(kind, entry))));
            }
        }
    }

    if let Some((call, kind, entry)) = st.going {
        if let Some(found) = db.found_spawn.take() {
            st.going = None;
            match found {
                Ok(f) if f.kind == kind && f.entry == entry => {
                    teleport.write(crate::world::nav::Teleport {
                        map: f.map,
                        pos: f.pos,
                        view: crate::world::nav::TeleportView::Frame,
                    });
                    tool.select_when_here(f.kind, f.entry, f.pos);
                    out.reply(call, Ok(Value::Null));
                }
                Ok(_) => out.reply(call, Err("found another spawn".into())),
                Err(e) => out.reply(call, Err(e)),
            }
        }
    }
}
