//! forge's own windows on the page (`ui/src/shell/`): Settings (with its Database and Sandbox
//! tabs), Find spawn, History, the selection's info card and the messages (toasts). The page
//! draws them; this keeps their topics current and answers their calls.
//!
//! - topics `settings`, `database`, `sandbox`, `history`, `conflict`, `card` (pushed when they
//!   change, and again when the page subscribes);
//! - calls `settings.set {key, value}`, `find.search {q}` /
//!   `find.pick {i, guid}`, `database.connect {form}` / `database.save {form}`,
//!   `sandbox.build`, `history.refresh` / `.undo {ids}` / `.redo {ids}` / `.unpublish {id}` /
//!   `.conflict_done`;
//! - messages for the user ([`Db::notices`]) go out as `{t: "toast", text}`.

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::config::{DatabaseConfig, ForgeConfig};
use crate::db::{Db, DbState, SandboxState, Spawn, SpawnKind};
use crate::history::EntrySummary;
use crate::nav::{Teleport, TeleportView};
use crate::spawns::{Select, SpawnStore};

use super::{Topics, WebMsgs, WebOut};

/// How many search hits Find spawn lists.
const FIND_LIMIT: usize = 200;

#[derive(Resource, Default)]
pub struct WebShell {
    topics: Topics,
    /// Settings opened by itself once this session on its Sandbox tab (the sandbox is gone)
    /// and on its Database tab (the first failed connection).
    prompted: bool,
    db_failed: bool,
}

fn entries(list: &[EntrySummary]) -> Value {
    list.iter()
        .map(|e| {
            json!({
                "id": e.id, "created": e.created, "label": e.label, "state": e.state, "note": e.note,
                "targets": e.targets.iter().map(|(t, i, u, d)| json!([t, i, u, d])).collect::<Vec<_>>(),
            })
        })
        .collect()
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
fn card_json(s: &Spawn, factions: Option<&crate::reaction::Factions>) -> Value {
    let c = crate::reaction::tint(s, factions).color().to_srgba();
    let line = match s.kind {
        SpawnKind::Creature => {
            let level = if s.level.0 == s.level.1 { format!("Level {}", s.level.0) } else { format!("Level {}–{}", s.level.0, s.level.1) };
            match s.type_or_rank {
                0 => level,
                r => format!("{level}  ·  {}", CREATURE_RANKS.get(r as usize).copied().unwrap_or("?")),
            }
        }
        SpawnKind::GameObject => crate::go_types::type_name(i64::from(s.type_or_rank)).to_string(),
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

/// This map's spawns matching `q` (a name part, or an entry or guid), nearest to `here` first:
/// how many, and the first [`FIND_LIMIT`] as `[index, kind, name, entry, guid, yards]`.
fn find(store: &SpawnStore, here: [f32; 3], q: &str) -> Value {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return json!({ "count": 0, "hits": [] });
    }
    let num: Option<u32> = q.parse().ok();
    let mut hits: Vec<(usize, f32)> = store
        .spawns
        .iter()
        .enumerate()
        .filter(|(_, s)| match num {
            Some(n) => s.entry == n || s.guid == n,
            None => s.name_lc.contains(&q),
        })
        .map(|(i, s)| (i, dist(here, s.pos)))
        .collect();
    hits.sort_by(|a, b| a.1.total_cmp(&b.1));
    let list: Vec<Value> = hits
        .iter()
        .take(FIND_LIMIT)
        .map(|&(i, d)| {
            let s = &store.spawns[i];
            json!([i, if s.kind == SpawnKind::Creature { "NPC" } else { "GO" }, s.name, s.entry, s.guid, d.round()])
        })
        .collect();
    json!({ "count": hits.len(), "hits": list })
}

#[allow(clippy::too_many_arguments)]
pub fn drive(
    mut st: ResMut<WebShell>,
    mut db: ResMut<Db>,
    mut cfg: ResMut<ForgeConfig>,
    screen: Res<crate::window_size::Screen>,
    (store, nav, factions): (Res<SpawnStore>, Res<crate::nav::NavReadout>, Option<Res<crate::reaction::Factions>>),
    realm: Res<crate::testrealm::TestRealm>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
    (mut select, mut teleport): (MessageWriter<Select>, MessageWriter<Teleport>),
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
    st.topics.set(
        &mut out,
        "settings",
        json!({
            "error": cfg.error,
            "resolution": size(screen.effective(cfg.config.viewer.resolution)),
            "native": size(screen.native.map(|n| [n.x, n.y])),
            "choices": screen.choices().into_iter().map(|[w, h]| json!([w, h])).collect::<Vec<_>>(),
            "view_distance": cfg.config.viewer.view_distance.round(),
            "max_fps": cfg.config.viewer.max_fps,
            "volume": (cfg.config.viewer.volume.clamp(0.0, 1.0) * 100.0).round(),
            "waypoints_follow": cfg.config.edit.waypoints_follow,
        }),
    );

    // ── Find spawn ──
    for c in msgs.calls("find.") {
        match c.name {
            "find.search" => out.reply(c.id, Ok(find(&store, nav.pos, c.args["q"].as_str().unwrap_or("")))),
            "find.pick" => {
                // Selects it and flies to it; the spawns may have been read again since the search.
                let i = c.args["i"].as_u64().unwrap_or(u64::MAX) as usize;
                let hit = store.spawns.get(i).filter(|s| u64::from(s.guid) == c.args["guid"].as_u64().unwrap_or(u64::MAX));
                match (hit, store.map) {
                    (Some(s), Some(map)) => {
                        select.write(Select(Some(i)));
                        teleport.write(Teleport { map, pos: s.pos, view: TeleportView::Frame });
                        out.reply(c.id, Ok(Value::Null));
                    }
                    _ => out.reply(c.id, Err("That spawn isn't there any more: search again.".into())),
                }
            }
            other => out.reply(c.id, Err(format!("forge has no \"{other}\""))),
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
                cfg.config.sandbox.db_user = form.user.clone();
                cfg.config.sandbox.db_password = form.password.clone();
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
    st.topics.set(
        &mut out,
        "database",
        json!({ "form": form_json(&cfg.effective_db()), "conf": conf, "conf_error": conf_error, "state": kind, "text": text }),
    );

    // ── Sandbox ──
    for c in msgs.calls("sandbox.") {
        let result = match c.name {
            "sandbox.build" if realm.busy() => Err("Stop the test realm first (Settings › Servers).".to_string()),
            "sandbox.build" => {
                // `fresh` = Start over: forget the history, then build.
                db.build_sandbox(c.args["fresh"].as_bool().unwrap_or(false));
                Ok(())
            }
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result.map(|()| Value::Null));
    }
    // The sandbox was there when forge started (the start menu sees to it): if it is gone
    // now, Settings opens where it is rebuilt, once.
    if db.is_connected() && db.sandbox == SandboxState::Missing && !std::mem::replace(&mut st.prompted, true) {
        out.open("settings", json!({ "tab": "sandbox" }));
    }
    let (state, built) = match &db.sandbox {
        SandboxState::Unknown => ("unknown", None),
        SandboxState::Missing => ("missing", None),
        SandboxState::Building => ("building", None),
        SandboxState::Ready { built } => ("ready", Some(built.clone())),
    };
    let progress = db.progress.as_ref().filter(|_| state == "building").map(|p| json!({ "stage": p.stage, "done": p.done, "total": p.total }));
    st.topics.set(
        &mut out,
        "sandbox",
        json!({ "state": state, "built": built, "progress": progress, "realm_busy": realm.busy() }),
    );

    // ── History ──
    for c in msgs.calls("history.") {
        let ids = || c.args["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect::<Vec<u64>>()).unwrap_or_default();
        let result = match c.name {
            "history.conflict_done" => {
                db.conflict = None;
                Ok(())
            }
            _ if !db.sandbox_ready() => Err(crate::editing::NEEDS_SANDBOX.to_string()),
            "history.refresh" => {
                db.refresh_history();
                db.refresh_published();
                Ok(())
            }
            "history.undo" => {
                db.conflict = None;
                db.undo(ids());
                Ok(())
            }
            "history.redo" => {
                db.redo(ids());
                Ok(())
            }
            "history.unpublish" => match c.args["id"].as_u64() {
                Some(id) => {
                    db.unpublish(id);
                    Ok(())
                }
                None => Err("which publish?".to_string()),
            },
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result.map(|()| Value::Null));
    }
    st.topics.set(
        &mut out,
        "history",
        json!({ "entries": entries(&db.history), "published": entries(&db.published), "publish_busy": db.publish_busy }),
    );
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
