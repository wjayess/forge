//! The page's Servers tab in Settings (`ui/src/shell/servers.tsx`) and ▶ Sandbox's restart question:
//! the login server, the test realm, the real server and the games forge runs
//! ([`crate::realmd`], [`crate::testrealm`], [`crate::live`], [`crate::play`]).
//!
//! - topic `servers`: every section's state, buttons, paths and last output lines; kept
//!   current only while the page has the window open (`{t: "servers.watch", on}`), as the
//!   output moves all the time;
//! - topic `play.ask`: the changes the running test realm hasn't loaded when ▶ Sandbox was
//!   pressed (the page asks Restart and play / Play anyway), else null;
//! - calls `servers.login.start|stop`, `servers.realm.start|stop|restart|reset`,
//!   `servers.world.start|stop`, `servers.play {how: "restart" | "anyway" | "cancel"}`.

use std::path::PathBuf;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::Db;
use crate::live::WorldState;
use crate::process::LOG_LINES;
use crate::realmd::LoginState;
use crate::sandbox::SandboxSetup;
use crate::testrealm::{RealmState, REALM_SQL};

use super::bar::Servers;
use super::{Topics, WebMsgs, WebOut};

#[derive(Resource, Default)]
pub struct WebServers {
    topics: Topics,
    /// The page has the Servers window open.
    watched: bool,
}

fn paths(list: Vec<(&str, Option<PathBuf>)>) -> Value {
    list.into_iter().filter_map(|(label, p)| Some(json!([label, p?.display().to_string()]))).collect()
}

pub fn drive(
    mut st: ResMut<WebServers>,
    mut servers: Servers,
    mut db: ResMut<Db>,
    setup: Option<Res<SandboxSetup>>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
) {
    let st = &mut *st;
    st.topics.begin(&msgs);
    if msgs.ready() {
        st.watched = false;
    }
    for m in msgs.of("servers.watch") {
        st.watched = m["on"].as_bool().unwrap_or(false);
    }
    let ready = db.sandbox_ready();
    let Servers { realm, realmd, play, live } = &mut servers;

    for c in msgs.calls("servers.") {
        let needs_sandbox = |ok: bool| if ok { Ok(()) } else { Err(crate::editing::NEEDS_SANDBOX.to_string()) };
        let result = match c.name {
            "servers.login.start" => match realmd.missing() {
                Some(why) => Err(why.to_string()),
                None => {
                    realmd.start();
                    Ok(())
                }
            },
            "servers.login.stop" => {
                realmd.stop();
                Ok(())
            }
            "servers.realm.start" => needs_sandbox(ready).map(|()| {
                realmd.ensure_running();
                realm.start(&mut db);
            }),
            "servers.realm.stop" => {
                realm.stop();
                Ok(())
            }
            "servers.realm.restart" => needs_sandbox(ready).map(|()| realm.restart(&mut db)),
            "servers.realm.reset" if realm.busy() => Err("Stop the test realm first.".to_string()),
            "servers.realm.reset" => needs_sandbox(ready).map(|()| realm.reset_characters(&mut db)),
            "servers.world.start" => {
                live.start_world();
                Ok(())
            }
            "servers.world.stop" => {
                live.stop_world();
                Ok(())
            }
            "servers.play" => {
                match c.args["how"].as_str() {
                    Some("restart") => play.go(true, realm, realmd, &mut db),
                    Some("anyway") => play.go(false, realm, realmd, &mut db),
                    _ => play.ask_restart = false,
                }
                Ok(())
            }
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result.map(|()| Value::Null));
    }

    if std::mem::take(&mut realm.wants_window) {
        out.open("settings", json!({ "tab": "servers" }));
    }
    st.topics.set(&mut out, "play.ask", json!(play.ask_restart.then_some(realm.changes)));
    if !st.watched {
        return;
    }

    // ── The login server ──
    let (mut text, tone) = crate::realmd::state_text(&realmd.state);
    if realmd.adopted() && realmd.state == LoginState::Running {
        text = "Running (left by an earlier forge; forge stops it as its own)".into();
    }
    let ours = matches!(realmd.state, LoginState::Starting | LoginState::Running);
    let login = json!({
        "text": text, "tone": tone, "tag": format!("port {}", realmd.port),
        "start": match (realmd.missing(), &realmd.state) {
            (Some(why), _) => json!(why),
            (None, LoginState::Stopped | LoginState::Crashed(_)) => Value::Null,
            _ => json!("Already running"),
        },
        "stop": match (ours, &realmd.state) {
            (true, _) => Value::Null,
            (_, LoginState::External) => json!("Started outside forge: stop it where it was started"),
            _ => json!("Not running"),
        },
        "paths": paths(vec![("Conf", realmd.conf.clone()), ("Logs folder", realmd.logs_dir.clone())]),
        "note": realmd.adopted().then_some("Its output went to the forge that started it; its own log is in the logs folder."),
        "log": (!realmd.adopted() && realmd.state != LoginState::External).then(|| realmd.log(LOG_LINES)),
    });

    // ── The test realm ──
    let name = setup.as_ref().map_or("Forge Test".to_string(), |s| s.test_realm.clone());
    let (text, tone) = match &realm.state {
        RealmState::Stopped => ("Stopped".to_string(), "weak"),
        RealmState::Preparing => ("Preparing (copying databases the first time)…".to_string(), "warn"),
        RealmState::Starting => ("Starting…".to_string(), "warn"),
        RealmState::Running => ("Running".to_string(), "ok"),
        RealmState::Stopping => ("Stopping (saving players)…".to_string(), "warn"),
        RealmState::Crashed(e) => (format!("Stopped: {e}"), "bad"),
    };
    let busy = realm.busy();
    let running = matches!(realm.state, RealmState::Starting | RealmState::Running);
    let no_sandbox = crate::editing::NEEDS_SANDBOX;
    let why = |ok: bool, no: &str| if !ready { json!(no_sandbox) } else if ok { Value::Null } else { json!(no) };
    let test = json!({
        "name": name, "text": text, "tone": tone,
        "tag": realm.realm.map(|(id, port)| format!("realm {id}, port {port}")),
        "changes": if realm.state == RealmState::Running { realm.changes } else { 0 },
        "progress": db.progress.as_ref().filter(|_| realm.state == RealmState::Preparing).map(|p| json!({ "stage": p.stage, "done": p.done, "total": p.total })),
        "start": why(!busy, "Already running"),
        "stop": if running { Value::Null } else { json!("Not running") },
        "restart": why(running, "Not running"),
        "reset": why(!busy, "Stop the test realm first"),
        "missing": realm.missing.as_ref().map(|why| json!({ "why": why, "sql": REALM_SQL.replace("{name}", &name) })),
        "paths": setup.as_deref().map_or(json!([]), |s| {
            let (conf, _, console) = crate::testrealm::paths(s);
            paths(vec![("Conf", Some(conf)), ("Console log", Some(console))])
        }),
        "log": realm.log(LOG_LINES),
    });

    // ── The real server ──
    let (text, tone) = crate::live::world_text(&live.world);
    let ours = matches!(live.world, WorldState::Starting | WorldState::Running);
    let world = json!({
        "text": text, "tone": tone, "tag": format!("port {}", live.port),
        "start": if matches!(live.world, WorldState::Stopped | WorldState::Crashed(_)) { Value::Null } else { json!("Already running") },
        "stop": match (ours, &live.world) {
            (true, _) => Value::Null,
            (_, WorldState::External) => json!("Started outside forge: stop it where it was started"),
            _ => json!("Not running"),
        },
        "paths": paths(vec![("Program", Some(live.mangosd.clone())), ("Conf", Some(live.conf.clone()))]),
        "log": (live.world != WorldState::External).then(|| live.server_log(LOG_LINES)),
    });

    // ── The games ──
    let game = |state: &crate::play::PlayState, on: &str| match state {
        crate::play::PlayState::Idle => ("Not running".to_string(), "weak"),
        crate::play::PlayState::Waiting => ("Waiting for the servers…".to_string(), "warn"),
        crate::play::PlayState::Running => (format!("Running on {on}"), "ok"),
        crate::play::PlayState::Failed(e) => (e.clone(), "bad"),
    };
    let (text, tone) = game(&play.state, "the test realm");
    let sandbox_game = json!({
        "text": text, "tone": tone,
        "warn": play.exe.is_none().then_some("benilla wasn't found in the client folder; set [play] benilla in forge.toml."),
        "paths": paths(vec![
            ("benilla", play.exe.clone()),
            ("Profile", setup.as_deref().map(crate::play::profile_dir)),
            ("Copied from", play.seed.clone()),
            ("Output", setup.as_deref().map(crate::play::log_path)),
        ]),
        "log": play.log(LOG_LINES),
    });
    let (text, tone) = game(&live.state, "the real server");
    let live_game = json!({ "text": text, "tone": tone, "paths": [], "log": live.game_log(LOG_LINES) });

    st.topics.set(
        &mut out,
        "servers",
        json!({ "login": login, "realm": test, "world": world, "sandbox_game": sandbox_game, "live_game": live_game }),
    );
}
