//! The page's Publish window (`ui/src/shell/publish.tsx`): what the sandbox has that the real
//! server doesn't ([`crate::publish`]), and sending it.
//!
//! Kept current only while the page has the window open (`{t: "publish.watch", on}`; opening
//! compares the two afresh):
//! - topic `publish`: the SQL folder, whether the real server is up, the comparison's state,
//!   the grant forge still needs, notes;
//! - topic `publish.records`: the pending records as `[key, label, rows, conflict, file]`
//!   (a long list, so sent only when the comparison is done again);
//! - calls `publish.check`, `publish.go {picks, overwrite}`, `publish.folder` (pick the SQL
//!   folder).

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::config::ForgeConfig;
use crate::db::Db;
use crate::publish::{grant_sql, world_port, PendingInfo};
use crate::sandbox::SandboxSetup;

use super::{Topics, WebMsgs, WebOut};

/// How often the real server's port is tried.
const PROBE_EVERY: Duration = Duration::from_secs(3);

#[derive(Resource, Default)]
pub struct WebPublish {
    topics: Topics,
    watched: bool,
    /// The comparison the page has the records of.
    sent: Option<Arc<PendingInfo>>,
    /// The real server's world port, whether it answered, and when it was last tried.
    real_port: Option<u16>,
    real_up: bool,
    probed: Option<Instant>,
}

pub fn drive(
    mut st: ResMut<WebPublish>,
    mut db: ResMut<Db>,
    mut cfg: ResMut<ForgeConfig>,
    setup: Option<Res<SandboxSetup>>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
) {
    let st = &mut *st;
    st.topics.begin(&msgs);
    if msgs.ready() {
        st.watched = false;
        st.sent = None;
    }
    if msgs.of("sub").any(|m| m["topic"] == "publish.records") {
        st.sent = None;
    }
    for m in msgs.of("publish.watch") {
        let on = m["on"].as_bool().unwrap_or(false);
        if on && !st.watched && db.sandbox_ready() {
            db.check_publish();
            db.refresh_published();
        }
        st.watched = on;
    }
    for c in msgs.calls("publish.") {
        let keys = |k: &str| -> HashSet<String> {
            c.args[k].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
        };
        let result = match c.name {
            _ if !db.sandbox_ready() => Err(crate::editing::NEEDS_SANDBOX.to_string()),
            "publish.check" => {
                db.check_publish();
                Ok(())
            }
            "publish.go" if db.publish_busy => Err("A publish is already under way.".to_string()),
            "publish.go" => {
                db.publish(keys("picks"), keys("overwrite"));
                Ok(())
            }
            "publish.folder" => {
                let now = cfg.publish_sql_dir();
                match rfd::FileDialog::new().set_directory(now.parent().unwrap_or(&now)).pick_folder() {
                    Some(dir) => {
                        cfg.config.publish.sql_folder = cfg.store_path(&dir);
                        cfg.save().map_err(|e| format!("Saving forge.toml: {e}"))
                    }
                    None => Ok(()),
                }
            }
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result.map(|()| Value::Null));
    }
    if !st.watched {
        return;
    }
    // Is the real server up? (It reads the world at startup.)
    if let Some(setup) = setup.as_deref() {
        let port = *st.real_port.get_or_insert_with(|| world_port(&setup.server_conf));
        if st.probed.is_none_or(|t| t.elapsed() > PROBE_EVERY) {
            st.probed = Some(Instant::now());
            st.real_up = crate::process::port_in_use("0.0.0.0", port);
        }
    }
    let (state, error, info) = match &db.pending {
        None => ("checking", None, None),
        Some(Err(e)) => ("error", Some(e.clone()), None),
        Some(Ok(info)) => ("ready", None, Some(info.clone())),
    };
    let about = info.as_ref().map(|i| {
        json!({
            "can_write": i.can_write, "real_db": i.real_db,
            "grant": (!i.can_write).then(|| grant_sql(&i.real_db, &cfg.config.sandbox.db_user)),
            "skipped": i.skipped_tables,
            "files": i.records.iter().any(|r| r.key.starts_with("file/")),
        })
    });
    st.topics.set(
        &mut out,
        "publish",
        json!({
            "sql_dir": cfg.publish_sql_dir().display().to_string(), "real_up": st.real_up,
            "state": state, "error": error, "about": about, "busy": db.publish_busy,
        }),
    );
    // The records, once per comparison.
    let same = match (&st.sent, &info) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };
    if !same || info.is_none() {
        let records: Vec<Value> = info
            .iter()
            .flat_map(|i| i.records.iter())
            .map(|r| json!([r.key, r.label, r.rows, r.conflict, r.file]))
            .collect();
        st.topics.set(&mut out, "publish.records", json!(records));
        st.sent = info;
    }
}
