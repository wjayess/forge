//! Names every web editor looks ids up in, as topics the page follows:
//!
//! - `names.dbc`: the client's tables (spells, factions, skills, zones, item sets, quest
//!   categories and types, emotes, maps, sounds, flight paths, mail templates, random suffixes
//!   and the enchantments they give, weapon glows, cast times, durations, ranges, radii, spell
//!   icons, pet spell lists, blood, spell focuses, languages, auction houses, page looks), sent
//!   again when any of them is read again (factions, item sets, suffixes, enchantments,
//!   spells);
//! - `names.quests`, `names.creatures`: every quest's title, every creature's name (the worker's
//!   catalogs, asked for when first watched, sent again when they change);
//! - `lock.catalog`: the lock types and what opens each lock ([`crate::records::locks`]), following
//!   the game's `Lock.dbc`;
//! - `names.factions`: every faction template `[id, name, reaction, colour, faction]`, the
//!   reaction as the world colours a creature of it ([`crate::world::reaction::faction_tint`]),
//!   and the faction it is a template of (its ✏ opens that faction);
//! - `names.items`: every item's name (the item catalog, asked for when first watched);
//! - `names.objects`: every gameobject's name (the templates the world loaded).
//!
//! The call `names.world` → `{events, triggers}`: every game event and area trigger with its
//! name (the world database's: [`crate::records::names`]).
//!
//! And the lock box's call: `lock.load {id}` → `{row, missing, users, blank}`: the lock's row of
//! `Lock.dbc` (as typed cells), who else uses it (`[[what, entry, name]]`), and an empty lock row
//! for ✚ New lock.

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::client::catalog::{Catalogs, Lookup};
use crate::db::{Creature, Db, Item, Quest};
use crate::changes::history::Row;

use super::editor::stamp;
use super::{wire, WebMsgs, WebOut};

/// A topic's state: watched, and the stamp of what was last sent.
#[derive(Default)]
struct Topic {
    open: bool,
    sent: Option<(usize, usize)>,
}

impl Topic {
    /// Whether to send it now: it is watched and `stamp` isn't what was last sent (which it
    /// is from here on).
    fn due(&mut self, stamp: (usize, usize)) -> bool {
        let due = self.open && self.sent != Some(stamp);
        if due {
            self.sent = Some(stamp);
        }
        due
    }
}

#[derive(Resource, Default)]
pub struct WebNames {
    dbc: Topic,
    quests: Topic,
    creatures: Topic,
    locks: Topic,
    factions: Topic,
    items: Topic,
    objects: Topic,
    /// `lock.load` calls waiting for the table or the lock's users: (call, id).
    lock_loads: Vec<(u64, u32)>,
}

fn pairs(l: &Lookup) -> Value {
    Value::Array(l.all().iter().map(|(id, n)| json!([id, n])).collect())
}

/// A lock row with every field 0: ✚ New lock starts from it.
fn blank_lock() -> Row {
    crate::client::schemas::LOCK
        .fields
        .iter()
        .map(|(n, _)| (n.to_string(), mysql::Value::UInt(0)))
        .collect()
}

pub fn drive(
    mut st: ResMut<WebNames>,
    mut db: ResMut<Db>,
    cat: Res<Catalogs>,
    reactions: Option<Res<crate::world::reaction::Factions>>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
) {
    let st = &mut *st;
    if msgs.ready() {
        *st = WebNames::default();
    }
    let (quests, creatures, items) = (db.catalog::<Quest>(), db.catalog::<Creature>(), db.catalog::<Item>());
    for m in &msgs.0 {
        let watch = match m["t"].as_str() {
            Some("sub") => true,
            Some("unsub") => false,
            _ => continue,
        };
        let t = match m["topic"].as_str() {
            Some("names.dbc") => &mut st.dbc,
            Some("names.quests") => &mut st.quests,
            Some("names.creatures") => &mut st.creatures,
            Some("lock.catalog") => &mut st.locks,
            Some("names.factions") => &mut st.factions,
            Some("names.items") => &mut st.items,
            Some("names.objects") => &mut st.objects,
            _ => continue,
        };
        t.open = watch;
        t.sent = None;
        if watch {
            match m["topic"].as_str() {
                Some("names.quests") if quests.is_empty() => db.ask_catalog::<Quest>(),
                Some("names.creatures") if creatures.is_empty() => db.ask_catalog::<Creature>(),
                Some("lock.catalog" | "names.items") if items.items.is_empty() => db.ask_catalog::<Item>(),
                _ => {}
            }
        }
    }
    for c in msgs.calls("names.world") {
        db.answer(c.id, |s| s.world_names().map_err(|e| format!("Reading game events and area triggers: {e}")));
    }
    for c in msgs.calls("lock.load") {
        st.lock_loads.push((c.id, c.args["id"].as_u64().unwrap_or(0) as u32));
    }

    // The faction names follow the faction tables ([`crate::world::reaction::follow_factions`]
    // reads them again): sent again whenever the names change.
    if st.dbc.due((cat.last_changed().get() as usize, 0)) {
        out.push(
            "names.dbc",
            json!({
                "spells": pairs(&cat.spells),
                "factions": pairs(&cat.factions),
                "skills": pairs(&cat.skills),
                "zones": pairs(&cat.zones),
                "item_sets": pairs(&cat.item_sets),
                "quest_sorts": pairs(&cat.quest_sorts),
                "quest_types": pairs(&cat.quest_types),
                "emotes": pairs(&cat.emotes),
                "maps": pairs(&cat.maps),
                "sounds": pairs(&cat.sounds),
                "taxi_paths": pairs(&cat.taxi_paths),
                "mails": pairs(&cat.mails),
                "suffixes": pairs(&cat.suffixes),
                "enchants": pairs(&cat.enchants),
                "glows": pairs(&cat.glows),
                "cast_times": pairs(&cat.cast_times),
                "durations": pairs(&cat.durations),
                "ranges": pairs(&cat.ranges),
                "radii": pairs(&cat.radii),
                "spell_icons": pairs(&cat.spell_icons),
                "pet_spells": pairs(&cat.pet_spells),
                "bloods": pairs(&cat.bloods),
                "spell_focus": pairs(&cat.spell_focus),
                "languages": pairs(&cat.languages),
                "auction_houses": pairs(&cat.auction_houses),
                "page_looks": pairs(&cat.page_looks),
            }),
        );
    }
    if !quests.is_empty() && st.quests.due((stamp(&quests), 0)) {
        let all: Vec<Value> = quests.iter().map(|q| json!([q.entry, q.title])).collect();
        out.push("names.quests", Value::Array(all));
    }
    if !creatures.is_empty() && st.creatures.due((stamp(&creatures), 0)) {
        let all: Vec<Value> = creatures.iter().map(|c| json!([c.entry, c.name])).collect();
        out.push("names.creatures", Value::Array(all));
    }
    if !items.items.is_empty() && st.items.due((stamp(&items), 0)) {
        let all: Vec<Value> = items.items.iter().map(|i| json!([i.entry, i.name])).collect();
        out.push("names.items", Value::Array(all));
    }
    if !db.templates.is_empty() && st.objects.due((stamp(&db.templates), 0)) {
        let all: Vec<Value> = db
            .templates
            .iter()
            .filter(|t| t.kind == crate::records::spawns::SpawnKind::GameObject)
            .map(|t| json!([t.entry, t.name]))
            .collect();
        out.push("names.objects", Value::Array(all));
    }
    // The reactions need FactionTemplate.dbc read (it comes after startup, and again after the
    // faction tables change).
    let read = reactions.as_ref().map_or(0, |r| r.last_changed().get() as usize + 1);
    if st.factions.due((read, cat.last_changed().get() as usize)) {
        let all: Vec<Value> = cat
            .faction_templates
            .all()
            .iter()
            .map(|(id, n)| {
                use crate::world::reaction::Tint;
                let t = crate::world::reaction::faction_tint(*id, reactions.as_deref());
                let word = match t {
                    Tint::Hostile => "Hostile",
                    Tint::Unfriendly => "Unfriendly",
                    Tint::Neutral => "Neutral",
                    _ => "Friendly",
                };
                // The palette's bytes are authored raw (`reaction::Tint::color`).
                let c = t.color().to_linear();
                let hex = format!("#{:02x}{:02x}{:02x}", (c.red * 255.0) as u8, (c.green * 255.0) as u8, (c.blue * 255.0) as u8);
                let faction = reactions.as_ref().and_then(|r| r.0.template(*id)).map_or(0, |t| t.faction);
                json!([id, n, word, hex, faction])
            })
            .collect();
        out.push("names.factions", Value::Array(all));
    }
    // What opens each lock names its keys: it follows the item names too.
    if db.lock_table.is_some() && st.locks.due((db.lock_gen as usize, stamp(&items))) {
        let items = Lookup::new(items.items.iter().map(|i| (i.entry, i.name.clone())).collect());
        let mut ids: Vec<u32> = cat.locks.keys().copied().collect();
        ids.sort_unstable();
        let locks: Vec<Value> =
            ids.into_iter().filter_map(|id| Some(json!([id, cat.lock_text(id, &items)?]))).collect();
        let types: Vec<Value> = cat
            .lock_types
            .all()
            .iter()
            .map(|(id, n)| json!([id, n.trim_end_matches(" (DND)")]))
            .collect();
        out.push("lock.catalog", json!({ "types": types, "locks": locks }));
    }

    // A lock: once the table is read, and who uses it.
    if !st.lock_loads.is_empty() && db.is_connected() {
        let mut waiting = Vec::new();
        for (call, id) in std::mem::take(&mut st.lock_loads) {
            let Some(table) = db.lock_table.clone() else {
                waiting.push((call, id));
                continue;
            };
            let users = if id == 0 { Some(Vec::new()) } else { db.lock_users(id) };
            let Some(users) = users else {
                waiting.push((call, id));
                continue;
            };
            let row = (id != 0).then(|| table.find(id).cloned()).flatten();
            out.reply(
                call,
                Ok(json!({
                    "missing": id != 0 && row.is_none(),
                    "row": row.as_ref().map(wire::row),
                    "blank": wire::row(&blank_lock()),
                    "users": users.iter().map(|(k, e, n)| json!([k, e, n])).collect::<Vec<_>>(),
                })),
            );
        }
        st.lock_loads = waiting;
    }
}

/// The page's lock save (`args.lock`: `{row, copy, column}`) for the record's `table` row `at`.
pub fn lock_save(args: &Value, table: &'static str, at: usize) -> Result<Option<crate::records::locks::LockSave>, String> {
    let l = &args["lock"];
    if l.is_null() {
        return Ok(None);
    }
    Ok(Some(crate::records::locks::LockSave {
        row: wire::to_row(&l["row"])?,
        copy: l["copy"].as_bool().unwrap_or(false),
        table,
        at,
        column: l["column"].as_str().ok_or("a lock save without its column")?.to_string(),
    }))
}
