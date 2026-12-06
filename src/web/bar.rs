//! The page's menu bar, status bar and tool hint (`ui/src/shell/bar.tsx`, `status.tsx`,
//! `tool.tsx`): forge keeps their topics current and answers the bar's calls. The page draws
//! them; nothing here draws.
//!
//! - topic `bar`: what the bar's buttons and menus show (the sandbox, the selection, what is
//!   shown in the world, saved places, the map, ▶ Sandbox / ▶ Live, the unpublished count);
//! - topic `status`: the status bar's pieces, each `[text, tone, hover]`, refreshed a few
//!   times a second;
//! - topic `tool`: the move / turn / place hint while the tool is busy, else null;
//! - calls `bar.show {key, on}`, `bar.city {i}`, `bar.saved {i}`, `bar.unsave {i}`,
//!   `bar.save {name}`, `bar.go {text}` (a typed position: x y z [map]), `bar.snap`, `bar.delete`,
//!   `bar.play`, `bar.live`, `bar.pending` (count what isn't published yet), `bar.where`
//!   (the map card's values).

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::camera::CameraSpeed;
use crate::config::{Bookmark, ForgeConfig};
use crate::db::{Db, DbState, SandboxState};
use crate::nav::{MapList, NavReadout, Teleport, TeleportView, CITIES};
use crate::play::{Play, PlayState};
use crate::spawns::{SpawnFilter, SpawnStore};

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
    /// The history's counter when the unpublished count was last asked for: the count is
    /// shown only while nothing has changed since.
    pending_gen: Option<u64>,
}

/// The servers and games forge runs.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Servers<'w> {
    pub realm: ResMut<'w, crate::testrealm::TestRealm>,
    pub realmd: ResMut<'w, crate::realmd::Realmd>,
    pub play: ResMut<'w, Play>,
    pub live: ResMut<'w, crate::live::Live>,
}

fn map_name(maps: &MapList, id: u32) -> String {
    maps.0.iter().find(|(m, _)| *m == id).map(|(_, n)| n.clone()).unwrap_or_else(|| format!("map {id}"))
}

fn play_json(state: &PlayState) -> Value {
    match state {
        PlayState::Idle => json!({ "state": "idle" }),
        PlayState::Waiting => json!({ "state": "waiting" }),
        PlayState::Running => json!({ "state": "running" }),
        PlayState::Failed(e) => json!({ "state": "failed", "error": e }),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn drive(
    mut bar: ResMut<WebBar>,
    mut db: ResMut<Db>,
    mut cfg: ResMut<ForgeConfig>,
    mut filter: ResMut<SpawnFilter>,
    mut servers: Servers,
    (store, nav, maps, speed): (Res<SpawnStore>, Res<NavReadout>, Res<MapList>, Option<Res<CameraSpeed>>),
    (mut tool, mode): (ResMut<crate::spawn_edit::SpawnEdit>, Res<crate::mode::WorldMode>),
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
        let ready = db.sandbox_ready();
        let needs_spawn = || match store.selected_spawn() {
            _ if !ready => Err(crate::editing::NEEDS_SANDBOX.to_string()),
            _ if !mode.spawns() => Err(crate::mode::NEEDS_SPAWN_EDIT.to_string()),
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
            "bar.go" => match crate::nav::parse_go(c.args["text"].as_str().unwrap_or("")) {
                Some((pos, map)) => {
                    teleport.write(Teleport { map: map.or(nav.map).unwrap_or(0), pos, view: TeleportView::At });
                    Ok(Value::Null)
                }
                None => Err("Couldn't read that: expected x y z [map].".into()),
            },
            "bar.snap" => needs_spawn().and_then(|_| {
                if tool.busy() {
                    return Err("Finish the move first (click to drop, Esc to put back).".into());
                }
                tool.request(crate::spawn_edit::Tool::Snap);
                Ok(Value::Null)
            }),
            "bar.delete" => needs_spawn().map(|s| {
                crate::editing::delete_one(&db, s);
                Value::Null
            }),
            "bar.play" if !ready => Err(crate::editing::NEEDS_SANDBOX.to_string()),
            "bar.play" => {
                let Servers { realm, realmd, play, .. } = &mut servers;
                play.press(realm, realmd, &mut db);
                Ok(Value::Null)
            }
            "bar.live" => {
                let Servers { realmd, play, live, .. } = &mut servers;
                live.press(play, realmd);
                Ok(Value::Null)
            }
            // How many changes the real server doesn't have yet (the Publish button's count).
            "bar.pending" => {
                if ready && bar.pending_gen != Some(db.history_gen) {
                    bar.pending_gen = Some(db.history_gen);
                    db.check_publish();
                }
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
    let pending = match (&db.pending, bar.pending_gen == Some(db.history_gen)) {
        (Some(Ok(p)), true) => Some(p.records.len()),
        _ => None,
    };
    let saved: Vec<Value> = cfg
        .config
        .viewer
        .bookmarks
        .iter()
        .map(|b| json!([b.name, format!("{} · {:.2} {:.2} {:.2}", map_name(&maps, b.map), b.position[0], b.position[1], b.position[2])]))
        .collect();
    let value = json!({
        "sandbox": db.sandbox_ready(),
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
        "play": play_json(&servers.play.state),
        "live": play_json(&servers.live.state),
        "pending": pending,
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
    match &db.sandbox {
        SandboxState::Ready { .. } => left.push(piece("Sandbox", "ok", "forge reads and edits the sandbox, never the real server")),
        SandboxState::Building => left.push(piece("Building the sandbox…", "warn", "")),
        SandboxState::Missing => left.push(piece("No sandbox", "bad", "The sandbox's databases are gone: Settings › Sandbox rebuilds them")),
        SandboxState::Unknown => {}
    }
    left.extend(crate::realmd::status(&servers.realmd).map(|(t, tone)| piece(t, tone, "")));
    left.extend(crate::testrealm::status(&servers.realm).map(|(t, tone)| piece(&t, tone, "")));
    left.extend(crate::live::status(&servers.live).map(|(t, tone)| piece(t, tone, "")));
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
