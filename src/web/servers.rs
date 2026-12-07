//! The page's Servers tab in Settings (`ui/src/shell/servers.tsx`): the login server, the
//! server and the game forge runs ([`crate::servers::realmd`], [`crate::servers::play`]).
//!
//! - topic `servers`: every section's state, buttons, paths and last output lines; kept
//!   current only while the page has the window open (`{t: "servers.watch", on}`), as the
//!   output moves all the time;
//! - calls `servers.login.start|stop`, `servers.world.start|stop|restart`,
//!   `servers.game.login {account, password}` (the game's login, saved in forge.toml).

use std::path::PathBuf;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::startup::config::ForgeConfig;
use crate::db::Db;
use crate::servers::play::{PlayState, WorldState};
use crate::servers::process::LOG_LINES;
use crate::servers::realmd::LoginState;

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
    mut cfg: ResMut<ForgeConfig>,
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
    let Servers { realmd, play } = &mut servers;

    for c in msgs.calls("servers.") {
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
            "servers.world.start" => {
                play.start_world();
                Ok(())
            }
            "servers.world.stop" => {
                play.stop_world();
                Ok(())
            }
            "servers.world.restart" => {
                play.restart_world();
                Ok(())
            }
            "servers.game.login" => {
                let text = |k: &str| c.args[k].as_str().unwrap_or("").to_string();
                cfg.config.play.account = text("account").trim().to_string();
                // A password is kept as typed (spaces and all).
                cfg.config.play.password = text("password");
                if let Err(e) = cfg.save() {
                    db.notices.push(format!("Couldn't save the settings: {e}"));
                }
                Ok(())
            }
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result.map(|()| Value::Null));
    }

    if !st.watched {
        return;
    }

    // ── The login server ──
    let (mut text, tone) = crate::servers::realmd::state_text(&realmd.state);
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

    // ── The server ──
    let (text, tone) = crate::servers::play::world_text(&play.world);
    let ours = matches!(play.world, WorldState::Starting | WorldState::Running);
    let world = json!({
        "text": text, "tone": tone, "tag": format!("port {}", play.port),
        "stale": play.stale(&db),
        "start": if matches!(play.world, WorldState::Stopped | WorldState::Crashed(_)) { Value::Null } else { json!("Already running") },
        "stop": match (ours, &play.world) {
            (true, _) => Value::Null,
            (_, WorldState::External) => json!("Started outside forge: stop it where it was started"),
            _ => json!("Not running"),
        },
        "restart": match (ours, &play.world) {
            (true, _) => Value::Null,
            (_, WorldState::External) => json!("Started outside forge: restart it where it was started"),
            _ => json!("Not running"),
        },
        "paths": paths(vec![("Program", Some(play.mangosd.clone())), ("Conf", Some(play.conf.clone()))]),
        "log": (play.world != WorldState::External).then(|| play.server_log(LOG_LINES)),
    });

    // ── The game ──
    let (text, tone) = match &play.state {
        PlayState::Idle => ("Not running".to_string(), "weak"),
        PlayState::Waiting => ("Waiting for the servers…".to_string(), "warn"),
        PlayState::Running => ("Running".to_string(), "ok"),
        PlayState::Failed(e) => (e.clone(), "bad"),
    };
    let game = json!({
        "text": text, "tone": tone,
        "warn": play.exe.is_none().then_some("benilla wasn't found in the client folder; set [play] benilla in forge.toml."),
        "paths": paths(vec![("benilla", play.exe.clone()), ("Profile", play.profile.clone())]),
        "account": cfg.config.play.account,
        "password": cfg.config.play.password,
        "log": play.game_log(LOG_LINES),
    });

    st.topics.set(&mut out, "servers", json!({ "login": login, "world": world, "game": game }));
}
