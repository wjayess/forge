//! The gameobject editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s), and its models' names.
//!
//! The catalog carries every gameobject (for the list and the names) and what
//! `gameobject_template`'s numbers mean ([`crate::go_types`]: the types, what each type's
//! `data0` … `data23` hold, the flags), so the page draws a type's settings from data. Its
//! loot table, gossip menu and lock are edited beside the record and saved with it.
//!
//! Topic `names.go_displays`: every `GameObjectDisplayInfo` id as "model · first object using
//! it" (the client's table, read by [`crate::models::DisplayTables`]).

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::Db;
use crate::gameobjects::{GoRecord, NewGo, TEMPLATE};
use crate::go_types::{self, K};
use crate::lists::Owner;
use crate::lists;
use crate::record::{self, Record};

use super::editor::{plan_json, Kind, Shared};
use super::{lists::to_saves, names::lock_save, WebMsgs, WebOut};

pub struct Gameobject;

fn kind_key(k: K) -> &'static str {
    match k {
        K::Num => "num",
        K::Bool => "bool",
        K::Lock => "lock",
        K::Spell => "spell",
        K::Quest => "quest",
        K::Event => "event",
        K::Object => "object",
        K::Creature => "creature",
        K::Loot => "loot",
        K::Gossip => "gossip",
        K::AutoClose => "autoclose",
        K::Secs => "secs",
        K::Yd => "yd",
        K::Page => "page",
        K::Condition => "condition",
    }
}

/// What `gameobject_template`'s numbers mean: `types` `[[type, name, about, fields]]` with
/// each field `[data, label, kind, help, rare]`, the loot and gossip columns per type, the
/// flags.
fn types() -> Value {
    let types: Vec<Value> = go_types::TYPES
        .iter()
        .map(|(t, name, about)| {
            let fields: Vec<Value> = go_types::fields(*t)
                .iter()
                .map(|f| json!([f.data, f.label, kind_key(f.kind), f.hover, f.rare]))
                .collect();
            json!({
                "type": t,
                "name": name,
                "about": about,
                "fields": fields,
                "loot": go_types::loot_column(*t),
                "gossip": go_types::gossip_column(*t),
            })
        })
        .collect();
    json!({
        "types": types,
        "flags": go_types::FLAGS.iter().map(|(_, b, n)| json!([b, n])).collect::<Vec<_>>(),
        "flag_help": go_types::FLAG_HELP,
    })
}

/// The type of the template row edited (`args.row`).
fn row_type(rec: &Record, row: usize) -> i64 {
    rec.rows(TEMPLATE).get(row).map_or(-1, |r| record::int(r, "type"))
}

impl Kind for Gameobject {
    const KEY: &'static str = "gameobject";
    type Loaded = GoRecord;

    fn id(loaded: &GoRecord) -> u32 {
        loaded.entry
    }

    fn record(loaded: &GoRecord) -> &Record {
        &loaded.record
    }

    /// The row the server uses, the quests it starts and ends, its event scripts' steps, and
    /// what makes a "Quest only" object usable.
    fn extra(rec: &GoRecord) -> Value {
        let scripts: serde_json::Map<String, Value> =
            rec.scripts.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        let loot: serde_json::Map<String, Value> = rec
            .quest_use
            .loot
            .iter()
            .map(|(k, v)| (k.to_string(), json!(v.iter().map(|(i, n)| json!([i, n])).collect::<Vec<_>>())))
            .collect();
        json!({
            "patch": rec.patch,
            "effective": rec.effective(),
            "starts": rec.starts,
            "ends": rec.ends,
            "scripts": scripts,
            "quest_use": { "loot": loot, "objective_of": rec.quest_use.objective_of },
        })
    }

    fn ask_catalog(db: &mut Db) {
        db.load_go_catalog();
    }

    fn catalog_stamp(db: &Db) -> usize {
        Arc::as_ptr(&db.gos) as usize
    }

    fn catalog(db: &Db) -> Value {
        let gos: Vec<Value> = db.gos.iter().map(|g| json!([g.entry, g.name, g.kind, g.display])).collect();
        json!({ "objects": gos, "types": types() })
    }

    fn load(db: &mut Db, id: u32) {
        db.load_go(id);
    }

    fn take_loaded(db: &mut Db) -> Option<Result<Box<GoRecord>, String>> {
        db.go.take()
    }

    /// `row`: the `gameobject_template` row edited (its patch); `lists`: its loot table and
    /// gossip menu as edited ([`super::lists`]), named by its type's columns; `lock`: its lock
    /// as edited.
    fn save(db: &mut Db, before: &GoRecord, after: Record, args: &Value, label: String, sh: &Shared) -> Result<(), String> {
        let row = args["row"].as_u64().unwrap_or(0) as usize;
        if row >= after.rows(TEMPLATE).len() {
            return Err("the patch row edited is gone".into());
        }
        let t = row_type(&after, row);
        let mut columns: Vec<(&'static str, &'static str)> = Vec::new();
        if let Some(c) = go_types::loot_column(t) {
            columns.push((lists::GO_LOOT.key, c));
        }
        if let Some(c) = go_types::gossip_column(t) {
            columns.push((lists::GOSSIP.key, c));
        }
        let lists = to_saves(sh.lists, args, Owner::Object, before.entry, row, &columns)?;
        let lock = lock_save(args, TEMPLATE, row)?;
        db.save_go(before.clone(), after, lists, lock, label);
        Ok(())
    }

    fn take_saved(db: &mut Db) -> Option<bool> {
        db.go_saved.take()
    }

    fn ask_next_id(db: &mut Db) {
        db.ask_next_go();
    }

    fn next_id(db: &Db) -> Option<u32> {
        db.next_go
    }

    /// The wizard's values: name, type, model, size, faction (the id is picked again by the
    /// worker).
    fn add(db: &mut Db, args: &Value, _open: Option<&GoRecord>) -> Result<(), String> {
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err("it needs a name".into());
        }
        let display = args["display"].as_i64().unwrap_or(0);
        if display == 0 {
            return Err("it needs a model".into());
        }
        db.add_go(NewGo {
            entry: 0,
            name,
            kind: args["type"].as_i64().unwrap_or(0),
            display,
            size: args["size"].as_f64().unwrap_or(1.0),
            faction: args["faction"].as_i64().unwrap_or(0),
        });
        Ok(())
    }

    fn take_added(db: &mut Db) -> Option<Result<u32, String>> {
        db.go_added.take()
    }

    fn plan_delete(db: &mut Db, id: u32) -> Result<(), String> {
        db.plan_go_delete(id);
        Ok(())
    }

    fn take_plan(db: &mut Db, _sh: &Shared) -> Option<Result<Value, String>> {
        let p = db.go_delete_plan.take()?;
        Some(p.map(|p| plan_json(&p)))
    }

    fn delete(db: &mut Db, id: u32, with_lists: bool) -> Result<(), String> {
        db.delete_go(id, with_lists);
        Ok(())
    }

    fn take_deleted(db: &mut Db) -> Option<Result<Vec<String>, String>> {
        db.go_deleted.take().map(|r| r.map(|(_, kept)| kept))
    }
}

/// What `names.go_displays` last sent: (watched, the stamp).
#[derive(Resource, Default)]
pub struct GoDisplayNames {
    open: bool,
    sent: Option<(usize, bool)>,
}

/// `names.go_displays`: every gameobject model as "Chest02 · Battered Chest", sent again when
/// the gameobjects change.
pub fn display_names(
    mut st: ResMut<GoDisplayNames>,
    db: Res<Db>,
    tables: Option<Res<crate::models::DisplayTables>>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
) {
    if msgs.ready() {
        *st = GoDisplayNames::default();
    }
    for m in &msgs.0 {
        if m["topic"] != "names.go_displays" {
            continue;
        }
        match m["t"].as_str() {
            Some("sub") => {
                st.open = true;
                st.sent = None;
            }
            Some("unsub") => st.open = false,
            _ => {}
        }
    }
    let Some(t) = tables else { return };
    let stamp = (Arc::as_ptr(&db.gos) as usize, true);
    if !st.open || st.sent == Some(stamp) {
        return;
    }
    st.sent = Some(stamp);
    let mut user: HashMap<u32, &str> = HashMap::new();
    for g in db.gos.iter() {
        user.entry(g.display).or_insert(&g.name);
    }
    let all: Vec<Value> = t
        .gameobjects
        .iter()
        .map(|(id, path)| {
            let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
            let model = file.split('.').next().unwrap_or(file).to_string();
            let name = match user.get(&id) {
                Some(u) if !u.is_empty() => format!("{model} · {u}"),
                _ => model,
            };
            json!([id, name])
        })
        .collect();
    out.push("names.go_displays", Value::Array(all));
}
