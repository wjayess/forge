//! The page's menu bar, status bar and tool hint (`ui/src/shell/bar.tsx`, `status.tsx`,
//! `tool.tsx`): forge keeps their topics current and answers the bar's calls. The page draws
//! them; nothing here draws.
//!
//! - topic `bar`: what the bar's buttons and menus show (the database, the selection, what is
//!   shown in the world, saved places, the map, ▶ Play, how many records the changes folder holds
//!   and how many rows wait for a decision);
//! - topic `status`: the status bar's pieces, each `[text, tone, hover]`, refreshed a few
//!   times a second;
//! - topic `tool`: the move / turn / place hint while the tool is busy, else null;
//! - calls `bar.show {key, on}`, `bar.city {i}`, `bar.saved {i}`, `bar.unsave {i}`,
//!   `bar.save {name}`, `bar.go {text}` (a typed position: x y z \[map\]), `bar.snap`, `bar.delete`,
//!   `bar.play`, `bar.where` (the map card's values).

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::world::camera::CameraSpeed;
use crate::startup::config::{Bookmark, ForgeConfig};
use crate::db::{Db, DbState};
use crate::world::nav::{MapList, NavReadout, Teleport, TeleportView, CITIES};
use crate::servers::play::{Play, PlayState};
use crate::world::spawns::{SpawnFilter, SpawnStore};

use super::{Topics, WebMsgs, WebOut};

/// Seconds between two pushes of the status bar (its frame rate and speed move all the time).
const STATUS_EVERY: f64 = 0.25;

#[derive(Resource, Default)]
pub struct WebBar {
    topics: Topics,
    /// A smoothed frame rate.
    fps: f32,
    /// When the status bar was last worked out (seconds of real time).
    status_at: f64,
}

/// The servers and games forge runs.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Servers<'w> {
    pub realmd: ResMut<'w, crate::servers::realmd::Realmd>,
    pub play: ResMut<'w, Play>,
}

pub(crate) fn map_name(maps: &MapList, id: u32) -> String {
    maps.0.iter().find(|(m, _)| *m == id).map(|(_, n)| n.clone()).unwrap_or_else(|| format!("map {id}"))
}

/// ▶ Play, Restart and Stop: the game's state, which buttons work, and whether the server
/// has yet to read forge's latest changes (Restart turns yellow).
fn play_json(servers: &Servers, db: &Db) -> Value {
    let play = &servers.play;
    let (state, error) = match &play.state {
        PlayState::Idle => ("idle", None),
        PlayState::Waiting => ("waiting", None),
        PlayState::Running => ("running", None),
        PlayState::Failed(e) => ("failed", Some(e.clone())),
    };
    json!({
        "state": state,
        "error": error,
        "playing": play.playing(),
        "restart": play.can_restart(),
        "stop": play.can_restart() || servers.realmd.ours(),
        "stale": play.stale(db),
    })
}

#[allow(clippy::too_many_arguments)]
pub fn drive(
    mut bar: ResMut<WebBar>,
    db: Res<Db>,
    mut cfg: ResMut<ForgeConfig>,
    mut filter: ResMut<SpawnFilter>,
    mut servers: Servers,
    (store, nav, maps, speed): (Res<SpawnStore>, Res<NavReadout>, Res<MapList>, Option<Res<CameraSpeed>>),
    (mut tool, mode): (ResMut<crate::world::spawn_edit::SpawnEdit>, Res<crate::world::mode::WorldMode>),
    time: Res<Time<Real>>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
    mut teleport: MessageWriter<Teleport>,
) {
    let bar = &mut *bar;
    bar.topics.begin(&msgs);
    let dt = time.delta_secs();
    if dt > 0.0 {
        bar.fps = bar.fps * 0.95 + (1.0 / dt) * 0.05;
    }

    for c in msgs.calls("bar.") {
        let index = c.args["i"].as_u64().unwrap_or(u64::MAX) as usize;
        let ready = db.is_connected();
        let needs_spawn = || match store.selected_spawn() {
            _ if !ready => Err(crate::world::editing::NEEDS_DATABASE.to_string()),
            _ if !mode.spawns() => Err(crate::world::mode::NEEDS_SPAWN_EDIT.to_string()),
            None => Err("Select a spawn first.".to_string()),
            Some(s) => Ok(s),
        };
        let result: Result<Value, String> = match c.name {
            "bar.show" => {
                let on = c.args["on"].as_bool().unwrap_or(true);
                match c.args["key"].as_str() {
                    Some("creatures") => filter.creatures = on,
                    Some("gameobjects") => filter.gameobjects = on,
                    Some("names") => filter.labels = on,
                    Some("object_names") => filter.object_labels = on,
                    _ => {}
                }
                Ok(Value::Null)
            }
            "bar.city" => match CITIES.get(index) {
                Some(&(_, map, pos)) => {
                    teleport.write(Teleport { map, pos, view: TeleportView::At });
                    Ok(Value::Null)
                }
                None => Err("which city?".into()),
            },
            "bar.saved" => match cfg.config.viewer.bookmarks.get(index) {
                Some(b) => {
                    teleport.write(Teleport { map: b.map, pos: b.position, view: TeleportView::At });
                    Ok(Value::Null)
                }
                None => Err("That place isn't saved any more.".into()),
            },
            "bar.unsave" if index < cfg.config.viewer.bookmarks.len() => {
                let b = cfg.config.viewer.bookmarks.remove(index);
                cfg.save().map(|()| json!(format!("Removed {}.", b.name))).map_err(|e| format!("Couldn't save: {e}"))
            }
            "bar.save" => {
                let name = match c.args["name"].as_str().map(str::trim) {
                    Some(n) if !n.is_empty() => n.to_string(),
                    _ => nav.zone.clone().unwrap_or_else(|| "Location".into()),
                };
                cfg.config.viewer.bookmarks.push(Bookmark {
                    name: name.clone(),
                    map: nav.map.unwrap_or(0),
                    // Saved at eye position minus the eye height a jump adds back.
                    position: [nav.pos[0], nav.pos[1], nav.pos[2] - 2.0],
                });
                cfg.save().map(|()| json!(format!("Saved {name}."))).map_err(|e| format!("Couldn't save: {e}"))
            }
            "bar.go" => match crate::world::nav::parse_go(c.args["text"].as_str().unwrap_or("")) {
                Some((pos, map)) => {
                    teleport.write(Teleport { map: map.or(nav.map).unwrap_or(0), pos, view: TeleportView::At });
                    Ok(Value::Null)
                }
                None => Err("Couldn't read that: expected x y z [map].".into()),
            },
            "bar.snap" => needs_spawn().and_then(|_| {
                if tool.busy() {
                    return Err("Finish the move first (click to drop, Esc to cancel).".into());
                }
                tool.request(crate::world::spawn_edit::Tool::Snap);
                Ok(Value::Null)
            }),
            "bar.delete" => needs_spawn().map(|s| {
                crate::world::editing::delete_one(&db, s);
                Value::Null
            }),
            "bar.play" if !ready => Err(crate::world::editing::NEEDS_DATABASE.to_string()),
            "bar.play" => {
                let Servers { realmd, play } = &mut servers;
                play.press(realmd, &cfg);
                Ok(Value::Null)
            }
            "bar.restart" if !ready => Err(crate::world::editing::NEEDS_DATABASE.to_string()),
            "bar.restart" => {
                let Servers { realmd, play } = &mut servers;
                play.restart(realmd, &cfg);
                Ok(Value::Null)
            }
            "bar.stop" => {
                let Servers { realmd, play } = &mut servers;
                play.stop_all(realmd);
                Ok(Value::Null)
            }
            "bar.where" => {
                let [x, y, z] = nav.pos;
                Ok(json!({
                    "map": nav.map.map(|m| format!("{m} · {}", map_name(&maps, m))),
                    "zone": nav.zone,
                    "position": format!("{x:.2} {y:.2} {z:.2}"),
                    "facing": format!("{:.3}", nav.facing),
                    "tile": format!("{}_{}", nav.tile.0, nav.tile.1),
                }))
            }
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result);
    }

    // ── The bar ──
    let saved: Vec<Value> = cfg
        .config
        .viewer
        .bookmarks
        .iter()
        .map(|b| json!([b.name, format!("{} · {:.2} {:.2} {:.2}", map_name(&maps, b.map), b.position[0], b.position[1], b.position[2])]))
        .collect();
    let value = json!({
        "ready": db.is_connected(),
        "selected": store.selected_spawn().is_some(),
        "tool_busy": tool.busy(),
        "show": {
            "creatures": filter.creatures, "gameobjects": filter.gameobjects,
            "names": filter.labels, "object_names": filter.object_labels,
        },
        "counts": [store.creature_count, store.gameobject_count],
        "cities": CITIES.iter().map(|c| c.0).collect::<Vec<_>>(),
        "saved": saved,
        "zone": nav.zone,
        "map": nav.map.map(|m| map_name(&maps, m)),
        "play": play_json(&servers, &db),
        "changes": db.changes.iter().map(|r| r.changes.len()).sum::<usize>(),
        "clashes": db.clashes.len() + db.outside.total,
    });
    bar.topics.set(&mut out, "bar", value);

    // ── The tool's hint ──
    let hint = tool.hint(&store).map(|(readout, keys)| json!({ "readout": readout, "keys": keys }));
    bar.topics.set(&mut out, "tool", json!(hint));

    // ── The status bar ──
    let now = time.elapsed_secs_f64();
    if now - bar.status_at < STATUS_EVERY {
        return;
    }
    bar.status_at = now;
    let piece = |text: &str, tone: &str, hover: &str| json!([text, tone, hover]);
    let mut left = vec![match &db.state {
        DbState::Disconnected => piece("Database: not connected", "weak", ""),
        DbState::Connecting => piece("Database: connecting…", "warn", ""),
        DbState::Connected { server, .. } => piece(&format!("Database: {server}"), "ok", ""),
        DbState::Failed(e) => piece("Database: error", "bad", e),
    }];
    let n = db.clashes.len() + db.outside.total;
    if n > 0 {
        left.push(piece(
            &format!("{n} row{} changed outside forge", if n == 1 { "" } else { "s" }),
            "amber",
            "Changes shows them: keep or discard each",
        ));
    }
    left.extend(crate::servers::realmd::status(&servers.realmd).map(|(t, tone)| piece(t, tone, "")));
    left.extend(crate::servers::play::status(&servers.play, &db).map(|(t, tone)| piece(t, tone, "")));
    let (have, want) = nav.tiles_resident;
    let right = vec![
        match store.loading {
            Some(m) => piece(&format!("Loading spawns for map {m}…"), "warn", ""),
            None => piece(&format!("{} creatures · {} gameobjects", store.creature_count, store.gameobject_count), "", "Spawns on this map"),
        },
        piece(&format!("Tiles {have}/{want} · {:.0}% loaded", nav.load_fraction * 100.0), "", ""),
        piece(&speed.map_or(String::new(), |s| format!("Speed {:.0} yd/s", s.0)), "", "The camera's speed (the mouse wheel changes it)"),
        piece(&format!("{:.0} fps", bar.fps), "", ""),
    ];
    bar.topics.set(&mut out, "status", json!({ "left": left, "right": right }));
}
