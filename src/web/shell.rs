//! forge's own windows on the page (`ui/src/shell/`): Settings (with its Database tab), Find
//! spawn, Changes, the selection's info card and the messages (toasts). The page draws them;
//! this keeps their topics current and answers their calls.
//!
//! - topics `settings`, `database`, `changes` (the folder's changed records, the rows changed
//!   outside forge), `conflict`, `card` (pushed when they change, and again when the page
//!   subscribes);
//! - calls `settings.set {key, value}`, `find.search {q}` / `find.pick {i, guid}`,
//!   `database.connect {form}` / `database.save {form}`, `changes.refresh` (read the changes
//!   folder again) / `.restore {file}` / `.settle {token, mine}` / `.keep {token}` /
//!   `.discard {token}` / `.check` / `.snapshot`, the VMaNGOS updates' `changes.updates` (list
//!   them again) / `.updates_browse` (pick their folder) / `.import` (run them),
//!   `history.undo {ids}` / `.redo {ids}` / `.conflict_done`;
//! - messages for the user ([`Db::notices`]) go out as `{t: "toast", text}`.

use std::collections::HashMap;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::changes::updates::Updates;
use crate::startup::config::{DatabaseConfig, ForgeConfig};
use crate::db::{Db, DbState, Spawn};
use crate::records::spawns::SpawnKind;
use crate::world::nav::{Teleport, TeleportView};
use crate::world::spawns::{Select, SpawnStore};

use super::{Topics, WebMsgs, WebOut};

/// How many search hits Find spawn lists.
const FIND_LIMIT: usize = 200;

#[derive(Resource, Default)]
pub struct WebShell {
    topics: Topics,
    /// Settings opened by itself once this session on its Database tab (the first failed
    /// connection).
    db_failed: bool,
    /// The VMaNGOS updates' folder picker was asked for.
    browse: bool,
    /// Find spawn's search waiting on the database: (call, its number, where the camera was).
    finding: Option<(u64, u64, Option<u32>, [f32; 3])>,
    /// Numbers Find spawn's searches.
    searches: u64,
}

/// The VMaNGOS updates' folder picker, on the main thread as macOS requires; the pick is
/// saved (`[server] updates`) and the updates are listed again.
pub fn browse_updates(_main_thread: bevy::ecs::system::NonSendMarker, mut st: ResMut<WebShell>, mut cfg: ResMut<ForgeConfig>, mut db: ResMut<Db>) {
    if !std::mem::take(&mut st.browse) {
        return;
    }
    let from = cfg.updates_dir().or_else(|| cfg.server_dir()).unwrap_or_else(|| cfg.base_dir());
    let picked = rfd::FileDialog::new()
        .set_title("Select the VMaNGOS source's sql/migrations folder (the updates)")
        .set_directory(from)
        .pick_folder();
    let Some(dir) = picked else { return };
    cfg.config.server.updates = cfg.store_path(&dir);
    if let Err(e) = cfg.save() {
        db.notices.push(format!("Couldn't save the settings: {e}"));
    }
    db.list_updates(Updates::of(&cfg));
}

fn form_json(f: &DatabaseConfig) -> Value {
    json!({
        "use_server_conf": f.use_server_conf, "host": f.host, "port": f.port, "world_db": f.world_db,
        "patch": f.patch, "user": f.user, "password": f.password, "auto_connect": f.auto_connect,
    })
}

/// The page's form over `base` (what forge.toml has now).
fn form_from(v: &Value, base: &DatabaseConfig) -> DatabaseConfig {
    let text = |k: &str, d: &str| v[k].as_str().unwrap_or(d).trim().to_string();
    DatabaseConfig {
        use_server_conf: v["use_server_conf"].as_bool().unwrap_or(base.use_server_conf),
        host: text("host", &base.host),
        port: v["port"].as_u64().map_or(base.port, |p| p.clamp(1, 65535) as u16),
        world_db: text("world_db", &base.world_db),
        patch: v["patch"].as_u64().map_or(base.patch, |p| p.min(10) as u32),
        user: text("user", &base.user),
        // A password is kept as typed (spaces and all).
        password: v["password"].as_str().unwrap_or(&base.password).to_string(),
        auto_connect: v["auto_connect"].as_bool().unwrap_or(base.auto_connect),
    }
}

const CREATURE_RANKS: [&str; 5] = ["Normal", "Elite", "Rare elite", "Boss", "Rare"];

/// The selected spawn as its card shows it: identity only (nothing on the card edits).
fn card_json(s: &Spawn, factions: Option<&crate::world::reaction::Factions>) -> Value {
    let c = crate::world::reaction::tint(s, factions).color().to_srgba();
    let line = match s.kind {
        SpawnKind::Creature => {
            let level = if s.level.0 == s.level.1 { format!("Level {}", s.level.0) } else { format!("Level {}–{}", s.level.0, s.level.1) };
            match s.type_or_rank {
                0 => level,
                r => format!("{level}  ·  {}", CREATURE_RANKS.get(r as usize).copied().unwrap_or("?")),
            }
        }
        SpawnKind::GameObject => crate::records::gameobjects::types::type_name(i64::from(s.type_or_rank)).to_string(),
    };
    json!({
        "kind": if s.kind == SpawnKind::Creature { "creature" } else { "gameobject" },
        "name": s.name, "subname": s.subname, "line": line, "entry": s.entry, "guid": s.guid,
        "color": format!("rgb({:.0}, {:.0}, {:.0})", c.red * 255.0, c.green * 255.0, c.blue * 255.0),
    })
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Find spawn's answer: how many, and the first [`FIND_LIMIT`] as `[kind, name, entry,
/// guid, map name, yards (null on another map), map, x, y, z]`, this map's nearest first, then
/// the other maps by name.
/// Later changes a restore takes something from: `{label, time, whole, cols}`.
fn affected_json(list: &[crate::changes::content::Affected]) -> Value {
    Value::Array(list.iter().map(|a| json!({ "label": a.label, "time": a.time, "whole": a.whole, "cols": a.cols })).collect())
}

fn found(
    hits: &[crate::db::SpawnHit],
    names: &HashMap<(SpawnKind, u32), &str>,
    maps: &crate::world::nav::MapList,
    areas: Option<&crate::world::nav::Areas>,
    map: Option<u32>,
    here: [f32; 3],
) -> Value {
    // The zone an area is in ("Winterspring" for Everlook); empty when unknown.
    let zone = |h: &crate::db::SpawnHit| -> String {
        let Some(a) = areas else { return String::new() };
        let Some(id) = h.area_flag.and_then(|f| crate::world::server_areas::area_of_flag(&a.0, f, h.map)) else { return String::new() };
        a.0.top_zone(id).and_then(|z| a.0.name(z)).or_else(|| a.0.name(id)).unwrap_or("").to_string()
    };
    let mut list: Vec<(&crate::db::SpawnHit, Option<f32>, String)> = hits
        .iter()
        .map(|h| (h, (Some(h.map) == map).then(|| dist(here, h.pos)), crate::web::bar::map_name(maps, h.map)))
        .collect();
    let name = |h: &crate::db::SpawnHit| names.get(&(h.kind, h.entry)).copied().unwrap_or("");
    list.sort_by(|a, b| match (a.1, b.1) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.2.cmp(&b.2).then_with(|| name(a.0).cmp(name(b.0))).then(a.0.guid.cmp(&b.0.guid)),
    });
    let shown: Vec<Value> = list
        .iter()
        .take(FIND_LIMIT)
        .map(|(h, d, m)| {
            let kind = if h.kind == SpawnKind::Creature { "NPC" } else { "GO" };
            json!([kind, name(h), h.entry, h.guid, m, d.map(f32::round), h.map, h.pos[0], h.pos[1], h.pos[2], zone(h)])
        })
        .collect();
    json!({ "count": list.len(), "hits": shown })
}

#[allow(clippy::too_many_arguments)]
pub fn drive(
    mut st: ResMut<WebShell>,
    mut db: ResMut<Db>,
    mut cfg: ResMut<ForgeConfig>,
    screen: Res<crate::startup::window_size::Screen>,
    (store, nav, factions): (Res<SpawnStore>, Res<crate::world::nav::NavReadout>, Option<Res<crate::world::reaction::Factions>>),
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
    (mut select, mut teleport): (MessageWriter<Select>, MessageWriter<Teleport>),
    (maps, mut tool, areas): (Res<crate::world::nav::MapList>, ResMut<crate::world::spawn_edit::SpawnEdit>, Option<Res<crate::world::nav::Areas>>),
) {
    let st = &mut *st;
    st.topics.begin(&msgs);

    // ── Messages for the user ──
    for text in db.notices.drain(..) {
        out.msgs.push(json!({ "t": "toast", "text": text }));
    }

    // ── Settings ──
    let mut save = false;
    for c in msgs.calls("settings.") {
        let v = &c.args["value"];
        let viewer = &mut cfg.config.viewer;
        let result = match (c.name, c.args["key"].as_str()) {
            ("settings.set", Some("resolution")) => {
                viewer.resolution = v.as_array().and_then(|r| Some([r.first()?.as_u64()? as u32, r.get(1)?.as_u64()? as u32]));
                Ok(())
            }
            ("settings.set", Some("view_distance")) => {
                viewer.view_distance = (v.as_f64().unwrap_or(200.0) as f32).clamp(50.0, 600.0);
                Ok(())
            }
            ("settings.set", Some("max_fps")) => {
                viewer.max_fps = v.as_u64().unwrap_or(0).min(500) as u32;
                Ok(())
            }
            ("settings.set", Some("volume")) => {
                viewer.volume = (v.as_f64().unwrap_or(100.0) as f32 / 100.0).clamp(0.0, 1.0);
                Ok(())
            }
            ("settings.set", Some("waypoints_follow")) => {
                cfg.config.edit.waypoints_follow = v.as_bool().unwrap_or(true);
                Ok(())
            }
            (name, key) => Err(format!("forge has no \"{name}\" {key:?}")),
        };
        save |= result.is_ok() && c.name == "settings.set";
        out.reply(c.id, result.map(|()| Value::Null));
    }
    if save {
        if let Err(e) = cfg.save() {
            db.notices.push(format!("Couldn't save the settings: {e}"));
        }
    }
    let size = |r: Option<[u32; 2]>| r.map(|[w, h]| json!([w, h]));
    st.topics.set_watched(&mut out, "settings", || {
        json!({
            "error": cfg.error,
            "resolution": size(screen.effective(cfg.config.viewer.resolution)),
            "native": size(screen.native.map(|n| [n.x, n.y])),
            "choices": screen.choices().into_iter().map(|[w, h]| json!([w, h])).collect::<Vec<_>>(),
            "view_distance": cfg.config.viewer.view_distance.round(),
            "max_fps": cfg.config.viewer.max_fps,
            "volume": (cfg.config.viewer.volume.clamp(0.0, 1.0) * 100.0).round(),
            "waypoints_follow": cfg.config.edit.waypoints_follow,
        })
    });

    // ── Find spawn ──
    for c in msgs.calls("find.") {
        match c.name {
            "find.search" => {
                let q = c.args["q"].as_str().unwrap_or("").trim().to_lowercase();
                // A newer search answers the last one's caller with nothing (it stopped waiting).
                if let Some((old, ..)) = st.finding.take() {
                    out.reply(old, Ok(json!({ "count": 0, "hits": [] })));
                }
                if q.is_empty() || !db.is_connected() {
                    let why = if q.is_empty() { Ok(json!({ "count": 0, "hits": [] })) } else { Err(crate::world::editing::NEEDS_DATABASE.to_string()) };
                    out.reply(c.id, why);
                    continue;
                }
                let number: Option<u32> = q.parse().ok();
                let (mut creatures, mut objects) = (Vec::new(), Vec::new());
                if number.is_none() {
                    for t in db.templates.iter().filter(|t| t.name_lc.contains(&q)) {
                        match t.kind {
                            SpawnKind::Creature => creatures.push(t.entry),
                            SpawnKind::GameObject => objects.push(t.entry),
                        }
                    }
                }
                st.searches += 1;
                st.finding = Some((c.id, st.searches, nav.map, nav.pos));
                db.search_spawns(st.searches, creatures, objects, number);
            }
            "find.pick" => {
                // Flies to it and selects it: at once when it is on this map and loaded, else
                // once it is (another map goes behind the loading screen).
                let a = c.args;
                let kind = if a["kind"] == "GO" { SpawnKind::GameObject } else { SpawnKind::Creature };
                let num = |k: &str| a[k].as_u64().and_then(|v| u32::try_from(v).ok());
                let at = |k: &str| a[k].as_f64().map(|v| v as f32);
                let (Some(guid), Some(entry), Some(map), Some(x), Some(y), Some(z)) = (num("guid"), num("entry"), num("map"), at("x"), at("y"), at("z")) else {
                    out.reply(c.id, Err("which spawn?".into()));
                    continue;
                };
                let here = (store.map == Some(map)).then(|| store.spawns.iter().position(|s| s.guid == guid && s.kind == kind)).flatten();
                match here {
                    Some(i) => {
                        select.write(Select(Some(i)));
                        teleport.write(Teleport { map, pos: store.spawns[i].pos, view: TeleportView::Frame });
                    }
                    None => {
                        teleport.write(Teleport { map, pos: [x, y, z], view: TeleportView::Frame });
                        tool.select_when_here(kind, entry, [x, y, z]);
                    }
                }
                out.reply(c.id, Ok(Value::Null));
            }
            other => out.reply(c.id, Err(format!("forge has no \"{other}\""))),
        }
    }

    // Find spawn's answer, once the database has it (an older search's is dropped).
    if let Some((seq, result)) = db.spawns_found.take() {
        match st.finding {
            Some((call, want, map, here)) if want == seq => {
                st.finding = None;
                let names: HashMap<(SpawnKind, u32), &str> = db.templates.iter().map(|t| ((t.kind, t.entry), t.name.as_str())).collect();
                out.reply(call, result.map(|hits| found(&hits, &names, &maps, areas.as_deref(), map, here)));
            }
            _ => {}
        }
    }

    // ── Database connection ──
    for c in msgs.calls("database.") {
        let form = form_from(&c.args["form"], &cfg.effective_db());
        // With "use the server's settings" the connection is mangosd.conf's, whatever was typed.
        let form = match (&cfg.server_conf, form.use_server_conf) {
            (Some(Ok(conf)), true) => form.with_server_conf(conf),
            _ => form,
        };
        let result = match c.name {
            "database.connect" => {
                db.connect(form);
                Ok(())
            }
            "database.save" => {
                if form.use_server_conf {
                    // The connection itself stays in mangosd.conf; only the choice is saved.
                    cfg.config.database.use_server_conf = true;
                    cfg.config.database.auto_connect = form.auto_connect;
                } else {
                    cfg.config.database = form;
                }
                cfg.save().map_err(|e| format!("Couldn't save: {e}"))
            }
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result.map(|()| Value::Null));
    }
    let (kind, text) = match &db.state {
        DbState::Disconnected => ("disconnected", "Not connected.".to_string()),
        DbState::Connecting => ("connecting", "Connecting…".to_string()),
        DbState::Connected { server, creature_templates, gameobject_templates } => (
            "connected",
            format!("Connected to {server}: {creature_templates} creature and {gameobject_templates} gameobject templates."),
        ),
        DbState::Failed(e) => ("failed", e.clone()),
    };
    // The first failed connection opens the window, so the fix is one click away.
    if kind == "failed" && !std::mem::replace(&mut st.db_failed, true) {
        out.open("settings", json!({ "tab": "database" }));
    }
    let (conf, conf_error) = match &cfg.server_conf {
        Some(Ok(conf)) => (Some(form_json(&cfg.config.database.with_server_conf(conf))), None),
        Some(Err(e)) => (None, Some(e.clone())),
        None => (None, None),
    };
    st.topics.set_watched(&mut out, "database", || {
        json!({ "form": form_json(&cfg.effective_db()), "conf": conf, "conf_error": conf_error, "state": kind, "text": text })
    });

    // ── Changes: the changes folder against the game ──
    for c in msgs.calls("changes.") {
        let text = |k: &str| c.args[k].as_str().map(str::to_string).filter(|t| !t.is_empty());
        let result = match c.name {
            _ if !db.is_connected() => Err(crate::world::editing::NEEDS_DATABASE.to_string()),
            _ if db.folder_busy => Err("forge is still working on the last one.".to_string()),
            "changes.refresh" => {
                db.sync();
                Ok(())
            }
            "changes.restore" => {
                let ids: Vec<String> =
                    c.args["ids"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
                match (ids.is_empty(), text("label")) {
                    (false, Some(label)) => {
                        db.restore(ids, label);
                        Ok(())
                    }
                    _ => Err("which change?".to_string()),
                }
            }
            "changes.settle" => match (text("token"), c.args["mine"].as_bool()) {
                (Some(token), Some(mine)) => {
                    db.settle(token, mine);
                    Ok(())
                }
                _ => Err("which row?".to_string()),
            },
            "changes.keep" => text("token").map(|t| db.keep_outside(t)).ok_or("which row?".to_string()),
            "changes.discard" => text("token").map(|t| db.discard_outside(t)).ok_or("which row?".to_string()),
            "changes.check" | "changes.snapshot" | "changes.import" if !db.outside.busy.is_empty() => Err("forge is still reading the database.".to_string()),
            "changes.check" => {
                db.check_outside();
                Ok(())
            }
            "changes.snapshot" => {
                db.new_snapshot();
                Ok(())
            }
            "changes.updates" => {
                db.list_updates(Updates::of(&cfg));
                Ok(())
            }
            "changes.updates_browse" => {
                st.browse = true;
                Ok(())
            }
            "changes.import" => match Updates::of(&cfg) {
                Some(updates) => {
                    db.import_updates(updates);
                    Ok(())
                }
                None => Err("Pick the VMaNGOS updates' folder first.".to_string()),
            },
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result.map(|()| Value::Null));
    }
    // Rows changed outside forge, one list: the ones forge changed too (clashes) first.
    let clashes = db.clashes.iter().map(|c| {
        let how = if c.why.contains("gone") {
            "deleted"
        } else if c.why.contains("already has") {
            "added"
        } else {
            "changed"
        };
        json!({ "token": c.token, "what": c.what, "how": how, "detail": "forge changed this row too", "clash": true, "update": false })
    });
    let outside =
        db.outside.rows.iter().map(|o| json!({ "token": o.token, "what": o.what, "how": o.how, "detail": o.detail, "clash": false, "update": o.update }));
    let u = &db.updates;
    st.topics.set_watched(&mut out, "changes", || {
        json!({
            "folder": db.folder.as_ref().map(|p| p.root.display().to_string()),
            "records": db.changes.iter().map(|r| json!({
                "key": r.key, "title": r.title, "time": r.time,
                "affected": affected_json(&r.affected),
                "changes": r.changes.iter().map(|c| json!({
                    "id": c.id, "label": c.label, "time": c.time,
                    "affected": affected_json(&c.affected),
                    "rows": c.rows.iter().map(|r| json!({
                        "head": r.head, "how": r.how,
                        "cols": r.cols.iter().map(|(_, text)| text).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "outside": clashes.chain(outside).collect::<Vec<_>>(),
            "outside_total": db.clashes.len() + db.outside.total,
            "notes": db.outside.notes,
            "scan": db.outside.busy,
            "snapshot": db.outside.snapshot.map(|i| json!({ "taken": i.taken, "rows": i.rows, "tables": i.tables })),
            "busy": db.folder_busy,
            "undo": db.history.iter().any(|e| e.applied),
            "updates": {
                "folder": u.folder, "error": u.error, "running": u.running,
                "pending": u.pending.iter().map(|(id, db, what)| json!([id, db, what])).collect::<Vec<_>>(),
            },
        })
    });

    // ── Undo and redo ──
    for c in msgs.calls("history.") {
        let ids = || c.args["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect::<Vec<u64>>()).unwrap_or_default();
        let result = match c.name {
            "history.conflict_done" => {
                db.conflict = None;
                Ok(())
            }
            _ if !db.is_connected() => Err(crate::world::editing::NEEDS_DATABASE.to_string()),
            "history.undo" => {
                db.conflict = None;
                db.undo(ids());
                Ok(())
            }
            "history.redo" => {
                db.redo(ids());
                Ok(())
            }
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result.map(|()| Value::Null));
    }
    // An undo or redo refused because later changes are in the way: the page asks what to do.
    let conflict = db.conflict.as_ref().map(|c| {
        json!({
            "redo": c.redo, "id": c.id, "label": c.label, "message": c.message,
            "blockers": c.blockers.iter().map(|(id, label)| json!([id, label])).collect::<Vec<_>>(),
        })
    });
    st.topics.set(&mut out, "conflict", json!(conflict));

    // ── The selection's card ──
    st.topics.set(&mut out, "card", json!(store.selected_spawn().map(|s| card_json(s, factions.as_deref()))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_keeps_what_the_page_left_out() {
        let base = DatabaseConfig { host: "db".into(), port: 3307, user: "forge".into(), password: " p w ".into(), ..DatabaseConfig::default() };
        let f = form_from(&json!({ "host": " other ", "port": 99999, "patch": 12 }), &base);
        assert_eq!((f.host.as_str(), f.port, f.patch), ("other", 65535, 10));
        assert_eq!((f.user.as_str(), f.password.as_str()), ("forge", " p w "), "untouched fields stay; a password isn't trimmed");
    }
}
