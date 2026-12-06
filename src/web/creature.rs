//! The creature editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s), and its displays' names.
//!
//! The catalog is every creature's effective row (the list and its hovers). A creature's
//! drops, weapons and gossip menu are read and edited beside the record ([`super::lists`]) and
//! saved with it as one entry.
//!
//! Topic `names.creature_displays`: every `CreatureDisplayInfo` id as "model · first creature
//! wearing it", with the size its model has (`[id, name, scale]`), from the sandbox's client
//! tables ([`crate::models::DisplayTables`]).

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::creatures::{CreatureRecord, NewCreature, TEMPLATE};
use crate::db::Db;
use crate::lists::Owner;
use crate::lists;
use crate::record::Record;

use super::editor::{plan_json, Kind, Shared};
use super::{lists::to_saves, WebMsgs, WebOut};

pub struct Creature;

impl Kind for Creature {
    const KEY: &'static str = "creature";
    type Loaded = CreatureRecord;

    fn id(loaded: &CreatureRecord) -> u32 {
        loaded.entry
    }

    fn record(loaded: &CreatureRecord) -> &Record {
        &loaded.record
    }

    /// The row the server uses and the quests it starts and ends.
    fn extra(rec: &CreatureRecord) -> Value {
        json!({
            "patch": rec.patch,
            "effective": rec.effective(),
            "starts": rec.starts,
            "ends": rec.ends,
        })
    }

    fn ask_catalog(db: &mut Db) {
        db.load_creature_catalog();
    }

    fn catalog_stamp(db: &Db) -> usize {
        Arc::as_ptr(&db.creatures) as usize
    }

    /// `[entry, name, subname, level_min, level_max, rank, type]` per creature.
    fn catalog(db: &Db) -> Value {
        let all: Vec<Value> = db
            .creatures
            .iter()
            .map(|c| json!([c.entry, c.name, c.subname, c.level_min, c.level_max, c.rank, c.kind]))
            .collect();
        json!({ "creatures": all })
    }

    fn load(db: &mut Db, id: u32) {
        db.load_creature(id);
    }

    fn take_loaded(db: &mut Db) -> Option<Result<Box<CreatureRecord>, String>> {
        db.creature.take()
    }

    /// `row`: the `creature_template` row edited (its patch); `lists`: every list it has as
    /// edited ([`super::lists`]), named by their template columns; `promote`: another
    /// creature's own rows to share (`[{shared, from}]`).
    fn save(db: &mut Db, before: &CreatureRecord, after: Record, args: &Value, label: String, sh: &Shared) -> Result<(), String> {
        let row = args["row"].as_u64().unwrap_or(0) as usize;
        if row >= after.rows(TEMPLATE).len() {
            return Err("the patch row edited is gone".into());
        }
        let lists = to_saves(sh.lists, args, Owner::Creature, before.entry, row, &lists::creature_columns())?;
        // "Shared…" with another creature's own vendor items or trainer spells: they become a
        // shared list both use.
        let mut promotes = Vec::new();
        for p in args["promote"].as_array().into_iter().flatten() {
            let (own, shared) = match p["shared"].as_str() {
                Some(k) if k == lists::VENDOR_TEMPLATE.key => (&lists::VENDOR, &lists::VENDOR_TEMPLATE),
                Some(k) if k == lists::TRAINER_TEMPLATE.key => (&lists::TRAINER, &lists::TRAINER_TEMPLATE),
                other => return Err(format!("no shared list kind {other:?}")),
            };
            let from = p["from"].as_u64().ok_or("a shared list without its creature")? as u32;
            promotes.push(lists::Promote { own, shared, from, row });
        }
        db.save_creature(before.clone(), after, lists, promotes, label);
        Ok(())
    }

    fn take_saved(db: &mut Db) -> Option<bool> {
        db.creature_saved.take()
    }

    fn ask_next_id(db: &mut Db) {
        db.ask_next_creature();
    }

    fn next_id(db: &Db) -> Option<u32> {
        db.next_creature
    }

    /// The wizard's values: name, subname, levels, faction, display, weapons, rank, type,
    /// class, NPC flags (the id is picked again by the worker).
    fn add(db: &mut Db, args: &Value, _open: Option<&CreatureRecord>) -> Result<(), String> {
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err("it needs a name".into());
        }
        let display = args["display"].as_i64().unwrap_or(0);
        if display <= 0 {
            return Err("it needs a display (its look)".into());
        }
        let class = args["class"].as_i64().unwrap_or(1);
        if !crate::creatures::CLASSES.iter().any(|(c, _)| *c == class) {
            return Err("its class must be Warrior, Paladin, Rogue or Mage".into());
        }
        let level_min = args["level_min"].as_i64().unwrap_or(1).clamp(1, 255);
        db.add_creature(NewCreature {
            entry: 0,
            name,
            subname: args["subname"].as_str().unwrap_or("").trim().to_string(),
            level_min,
            level_max: args["level_max"].as_i64().unwrap_or(level_min).clamp(level_min, 255),
            faction: args["faction"].as_i64().unwrap_or(0),
            display,
            equipment: args["equipment"].as_i64().unwrap_or(0),
            rank: args["rank"].as_i64().unwrap_or(0),
            kind: args["type"].as_i64().unwrap_or(7),
            class,
            npc_flags: args["npc_flags"].as_i64().unwrap_or(0),
        });
        Ok(())
    }

    fn take_added(db: &mut Db) -> Option<Result<u32, String>> {
        db.creature_added.take()
    }

    /// The display the page picked (`look`: its id, one of the creature's displays), from the
    /// tables the world draws creatures with.
    fn preview(_db: &Db, _rec: &Record, look: &Value, _sig: u64, sh: &Shared) -> Option<Option<(benilla_formats::CreatureModel, f32)>> {
        let tables = sh.tables?;
        let id = look.as_u64().unwrap_or(0) as u32;
        Some((id != 0).then(|| tables.creatures.model(id)).flatten().filter(|m| m.scale > 0.0).map(|m| {
            let own = tables.creatures.display_scale(id).unwrap_or(1.0);
            (m, own)
        }))
    }

    fn plan_delete(db: &mut Db, id: u32) -> Result<(), String> {
        db.plan_creature_delete(id);
        Ok(())
    }

    fn take_plan(db: &mut Db, _sh: &Shared) -> Option<Result<Value, String>> {
        let p = db.creature_delete_plan.take()?;
        Some(p.map(|p| plan_json(&p)))
    }

    fn delete(db: &mut Db, id: u32, with_lists: bool) -> Result<(), String> {
        db.delete_creature(id, with_lists);
        Ok(())
    }

    fn take_deleted(db: &mut Db) -> Option<Result<Vec<String>, String>> {
        db.creature_deleted.take().map(|r| r.map(|(_, kept)| kept))
    }
}

/// What `names.creature_displays` last sent: (watched, the stamp).
#[derive(Resource, Default)]
pub struct CreatureDisplayNames {
    open: bool,
    sent: Option<(usize, u64)>,
}

/// `names.creature_displays`: every creature display as "Gnoll · Hogger" with its model's size,
/// sent again when the creatures or the sandbox's display tables change.
pub fn display_names(
    mut st: ResMut<CreatureDisplayNames>,
    db: Res<Db>,
    tables: Option<Res<crate::models::DisplayTables>>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
) {
    if msgs.ready() {
        *st = CreatureDisplayNames::default();
    }
    for m in &msgs.0 {
        if m["topic"] != "names.creature_displays" {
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
    let stamp = (Arc::as_ptr(&db.creatures) as usize, t.gen);
    if !st.open || st.sent == Some(stamp) {
        return;
    }
    st.sent = Some(stamp);
    let mut wearer: HashMap<u32, &str> = HashMap::new();
    for c in db.creatures.iter() {
        wearer.entry(c.display).or_insert(&c.name);
    }
    let all: Vec<Value> = t
        .creatures
        .display_models()
        .filter_map(|(id, _)| {
            let m = t.creatures.model(id)?;
            let path = &m.model_path;
            let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
            let model = file.split('.').next().unwrap_or(file).to_string();
            let name = match wearer.get(&id) {
                Some(w) if !w.is_empty() => format!("{model} · {w}"),
                _ => model,
            };
            Some(json!([id, name, m.scale]))
        })
        .collect();
    out.push("names.creature_displays", Value::Array(all));
}
