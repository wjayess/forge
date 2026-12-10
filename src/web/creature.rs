//! The creature editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s), and its displays' names.
//!
//! The call `creature.stats` → what its Combat rows work its stats out from
//! ([`crate::records::creatures::stats`]).
//!
//! The catalog is every creature's effective row (the list and its hovers). A creature's
//! drops, weapons and gossip menu are read and edited beside the record ([`super::lists`]) and
//! saved with it as one entry.
//!
//! Topic `names.creature_displays`: every `CreatureDisplayInfo` id as "model · first creature
//! wearing it", with the size its model has (`[id, name, scale]`), from the client
//! tables ([`crate::world::models::DisplayTables`]).

use std::collections::HashMap;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::records::creatures::{CreatureRecord, NewCreature, TEMPLATE};
use crate::db::{Creature, CreatureSave, Db};
use crate::records::lists::Owner;
use crate::records::lists;
use crate::records::record::Record;
use crate::world::models::PreviewModel;

use super::editor::{stamp, Kind, Shared};
use super::{lists::to_saves, WebMsgs, WebOut};

impl Kind for Creature {
    const ALSO: &'static [&'static str] = &["stats"];

    /// The row the server uses and the quests it starts and ends.
    fn extra(rec: &CreatureRecord) -> Value {
        json!({
            "patch": rec.patch,
            "effective": rec.effective(),
            "starts": rec.starts,
            "ends": rec.ends,
            "objective_of": rec.objective_of,
        })
    }

    /// `[entry, name, subname, level_min, level_max, rank, type]` per creature.
    fn catalog_json(db: &Db) -> Value {
        let all: Vec<Value> = db
            .catalog::<Creature>()
            .iter()
            .map(|c| json!([c.entry, c.name, c.subname, c.level_min, c.level_max, c.rank, c.kind]))
            .collect();
        json!({ "creatures": all })
    }

    /// `row`: the `creature_template` row edited (its patch); `lists`: every list it has as
    /// edited ([`super::lists`]), named by their template columns; `promote`: another
    /// creature's own rows to share (`[{shared, from}]`).
    fn to_save(before: &CreatureRecord, after: &Record, args: &Value, sh: &Shared) -> Result<CreatureSave, String> {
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
        Ok(CreatureSave { lists, promotes, scripts: super::script::scripts_save(args)? })
    }

    /// The wizard's values: name, subname, levels, faction, display, weapons, rank, type,
    /// class, NPC flags, and the usual health and damage multipliers for that rank and level
    /// (the id is picked again by the worker).
    fn to_new(args: &Value, _open: Option<&CreatureRecord>) -> Result<NewCreature, String> {
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err("it needs a name".into());
        }
        let display = args["display"].as_i64().unwrap_or(0);
        if display <= 0 {
            return Err("it needs a display (its look)".into());
        }
        let class = args["class"].as_i64().unwrap_or(1);
        if !crate::records::creatures::CLASSES.iter().any(|(c, _)| *c == class) {
            return Err("its class must be Warrior, Paladin, Rogue or Mage".into());
        }
        let level_min = args["level_min"].as_i64().unwrap_or(1).clamp(1, 255);
        Ok(NewCreature {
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
            health_multiplier: multiplier(&args["health_multiplier"]),
            damage_multiplier: multiplier(&args["damage_multiplier"]),
        })
    }

    /// The display the page picked (`look`: its id, one of the creature's displays), from the
    /// tables the world draws creatures with.
    fn preview(_db: &Db, _rec: &Record, look: &Value, sh: &Shared) -> Option<Option<PreviewModel>> {
        let tables = sh.tables?;
        let id = look.as_u64().unwrap_or(0) as u32;
        Some((id != 0).then(|| tables.creatures.model(id)).flatten().filter(|m| m.scale > 0.0).map(|m| {
            let own = tables.creatures.display_scale(id).unwrap_or(1.0);
            PreviewModel::of(m, own)
        }))
    }
}

/// A multiplier the wizard sent: 1 when it sent none, or one no creature could have.
fn multiplier(v: &Value) -> f64 {
    v.as_f64().filter(|x| x.is_finite() && *x >= 0.0).unwrap_or(1.0)
}

/// `creature.stats`: answered by the worker, which reads the classes' base stats.
pub fn stats(mut db: ResMut<Db>, msgs: Res<WebMsgs>) {
    for c in msgs.calls("creature.stats") {
        db.answer(c.id, |s| s.creature_stats().map_err(|e| format!("Reading the classes' base stats: {e}")));
    }
}

/// What `names.creature_displays` last sent: (watched, the stamp).
#[derive(Resource, Default)]
pub struct CreatureDisplayNames {
    open: bool,
    sent: Option<(usize, u64)>,
}

/// `names.creature_displays`: every creature display as "Gnoll · Hogger" with its model's size,
/// sent again when the creatures or the display tables change.
pub fn display_names(
    mut st: ResMut<CreatureDisplayNames>,
    db: Res<Db>,
    tables: Option<Res<crate::world::models::DisplayTables>>,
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
    let creatures = db.catalog::<Creature>();
    let at = (stamp(&creatures), t.gen);
    if !st.open || st.sent == Some(at) {
        return;
    }
    st.sent = Some(at);
    let mut wearer: HashMap<u32, &str> = HashMap::new();
    for c in creatures.iter() {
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
