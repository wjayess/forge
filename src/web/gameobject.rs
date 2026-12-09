//! The gameobject editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s), and its models' names.
//!
//! The catalog carries every gameobject (for the list and the names) and what
//! `gameobject_template`'s numbers mean ([`crate::records::gameobjects::types`]: the types, what each type's
//! `data0` … `data23` hold, the flags), so the page draws a type's settings from data. Its
//! loot table, gossip menu and lock are edited beside the record and saved with it.
//!
//! Topic `names.go_displays`: every `GameObjectDisplayInfo` id as "model · first object using
//! it" (the client's table, read by [`crate::world::models::DisplayTables`]).

use std::collections::HashMap;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::{Attachments, Db, GameObject};
use crate::records::gameobjects::{GoRecord, NewGo, TEMPLATE};
use crate::records::gameobjects::types::{self as go_types, K};
use crate::records::lists::Owner;
use crate::records::lists;
use crate::records::record::{self, Record};

use super::editor::{stamp, Kind, Shared};
use super::{lists::to_saves, names::lock_save, pages::pages_save, WebMsgs, WebOut};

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
        K::Map => "map",
        K::Zone => "zone",
        K::Focus => "spell_focus",
        K::Language => "language",
        K::PageLook => "page_look",
        K::AuctionHouse => "auction_house",
        K::TaxiPath => "taxi_path",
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

impl Kind for GameObject {
    /// The row the server uses, the quests it starts and ends, and what makes a "Quest only"
    /// object usable.
    fn extra(rec: &GoRecord) -> Value {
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
            "quest_use": { "loot": loot, "objective_of": rec.quest_use.objective_of },
            "objective_of": rec.objective_of,
        })
    }

    /// `objects`: `[entry, name, type, model]` per gameobject; `types`: what the numbers mean.
    fn catalog_json(db: &Db) -> Value {
        let objects: Vec<Value> = db.catalog::<GameObject>().iter().map(|g| json!([g.entry, g.name, g.kind, g.display])).collect();
        json!({ "objects": objects, "types": types() })
    }

    /// `row`: the `gameobject_template` row edited (its patch); `lists`: its loot table and
    /// gossip menu as edited ([`super::lists`]), named by its type's columns; `lock`: its lock
    /// as edited.
    fn to_save(before: &GoRecord, after: &Record, args: &Value, sh: &Shared) -> Result<Attachments, String> {
        let row = args["row"].as_u64().unwrap_or(0) as usize;
        if row >= after.rows(TEMPLATE).len() {
            return Err("the patch row edited is gone".into());
        }
        let t = row_type(after, row);
        let mut columns: Vec<(&'static str, &'static str)> = Vec::new();
        if let Some(c) = go_types::loot_column(t) {
            columns.push((lists::GO_LOOT.key, c));
        }
        if let Some(c) = go_types::gossip_column(t) {
            columns.push((lists::GOSSIP.key, c));
        }
        let lists = to_saves(sh.lists, args, Owner::Object, before.entry, row, &columns)?;
        Ok(Attachments { lists, lock: lock_save(args, TEMPLATE, row)?, pages: pages_save(args, TEMPLATE, row)?, scripts: super::script::scripts_save(args)? })
    }

    /// The wizard's values: name, type, model, size, faction (the id is picked again by the
    /// worker).
    fn to_new(args: &Value, _open: Option<&GoRecord>) -> Result<NewGo, String> {
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err("it needs a name".into());
        }
        let display = args["display"].as_i64().unwrap_or(0);
        if display == 0 {
            return Err("it needs a model".into());
        }
        Ok(NewGo {
            entry: 0,
            name,
            kind: args["type"].as_i64().unwrap_or(0),
            display,
            size: args["size"].as_f64().unwrap_or(1.0),
            faction: args["faction"].as_i64().unwrap_or(0),
        })
    }
}

/// What `names.go_displays` last sent: (watched, the gameobjects' stamp).
#[derive(Resource, Default)]
pub struct GoDisplayNames {
    open: bool,
    sent: Option<usize>,
}

/// `names.go_displays`: every gameobject model as "Chest02 · Battered Chest", sent again when
/// the gameobjects change.
pub fn display_names(
    mut st: ResMut<GoDisplayNames>,
    db: Res<Db>,
    tables: Option<Res<crate::world::models::DisplayTables>>,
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
    let objects = db.catalog::<GameObject>();
    let at = stamp(&objects);
    if !st.open || st.sent == Some(at) {
        return;
    }
    st.sent = Some(at);
    let mut user: HashMap<u32, &str> = HashMap::new();
    for g in objects.iter() {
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
