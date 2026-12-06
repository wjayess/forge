//! Names every web editor looks ids up in, as topics the page follows:
//!
//! - `names.dbc`: the client's tables (spells, factions, skills, zones, item sets, quest
//!   categories and types, emotes), sent once;
//! - `names.quests`, `names.creatures`: every quest's title, every creature's name (the worker's
//!   catalogs, asked for when first watched, sent again when they change);
//! - `lock.catalog`: the lock types and what opens each lock ([`crate::lock_edit`]), following
//!   the sandbox's `Lock.dbc`;
//! - `names.factions`: every faction template `[id, name, reaction, colour]`, the reaction as
//!   the world colours a creature of it ([`crate::reaction::faction_tint`]);
//! - `names.items`: every item's name (the item catalog, asked for when first watched).
//!
//! And the lock box's call: `lock.load {id}` → `{row, missing, users, blank}`: the lock's row of
//! `Lock.dbc` (as typed cells), who else uses it (`[[what, entry, name]]`), and an empty lock row
//! for ✚ New lock.

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::catalog::{Catalogs, Lookup};
use crate::db::Db;
use crate::history::Row;

use super::{wire, WebMsgs, WebOut};

/// A topic's state: watched, and the stamp last sent.
#[derive(Default)]
struct Topic {
    open: bool,
    sent: Option<(usize, usize)>,
}

#[derive(Resource, Default)]
pub struct WebNames {
    dbc: Topic,
    quests: Topic,
    creatures: Topic,
    locks: Topic,
    factions: Topic,
    items: Topic,
    /// `lock.load` calls waiting for the table or the lock's users: (call, id).
    lock_loads: Vec<(u64, u32)>,
}

fn pairs(l: &Lookup) -> Value {
    Value::Array(l.all().iter().map(|(id, n)| json!([id, n])).collect())
}

fn ptr<T>(a: &std::sync::Arc<T>) -> usize {
    std::sync::Arc::as_ptr(a) as *const u8 as usize
}

/// A lock row with every field 0: ✚ New lock starts from it.
fn blank_lock() -> Row {
    crate::display_dbc::LOCK
        .fields
        .iter()
        .map(|(n, _)| (n.to_string(), mysql::Value::UInt(0)))
        .collect()
}

pub fn drive(
    mut st: ResMut<WebNames>,
    mut db: ResMut<Db>,
    cat: Res<Catalogs>,
    reactions: Option<Res<crate::reaction::Factions>>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
) {
    let st = &mut *st;
    if msgs.ready() {
        *st = WebNames::default();
    }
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
            _ => continue,
        };
        t.open = watch;
        t.sent = None;
        if watch {
            match m["topic"].as_str() {
                Some("names.quests") if db.quests.is_empty() => db.load_quest_catalog(),
                Some("names.creatures") if db.creatures.is_empty() => db.load_creature_catalog(),
                Some("lock.catalog" | "names.items") if db.item_list.is_empty() => db.load_item_catalog(),
                _ => {}
            }
        }
    }
    for c in msgs.calls("lock.load") {
        st.lock_loads.push((c.id, c.args["id"].as_u64().unwrap_or(0) as u32));
    }

    if st.dbc.open && st.dbc.sent.is_none() {
        st.dbc.sent = Some((0, 0));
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
            }),
        );
    }
    let stamp = (ptr(&db.quests), 0);
    if st.quests.open && st.quests.sent != Some(stamp) && !db.quests.is_empty() {
        st.quests.sent = Some(stamp);
        let all: Vec<Value> = db.quests.iter().map(|q| json!([q.entry, q.title])).collect();
        out.push("names.quests", Value::Array(all));
    }
    let stamp = (ptr(&db.creatures), 0);
    if st.creatures.open && st.creatures.sent != Some(stamp) && !db.creatures.is_empty() {
        st.creatures.sent = Some(stamp);
        let all: Vec<Value> = db.creatures.iter().map(|c| json!([c.entry, c.name])).collect();
        out.push("names.creatures", Value::Array(all));
    }
    let stamp = (ptr(&db.item_list), 0);
    if st.items.open && st.items.sent != Some(stamp) && !db.item_list.is_empty() {
        st.items.sent = Some(stamp);
        let all: Vec<Value> = db.item_list.iter().map(|i| json!([i.entry, i.name])).collect();
        out.push("names.items", Value::Array(all));
    }
    // The reactions need FactionTemplate.dbc read (it comes after startup).
    let stamp = (reactions.is_some() as usize, 0);
    if st.factions.open && st.factions.sent != Some(stamp) {
        st.factions.sent = Some(stamp);
        let all: Vec<Value> = cat
            .faction_templates
            .all()
            .iter()
            .map(|(id, n)| {
                use crate::reaction::Tint;
                let t = crate::reaction::faction_tint(*id, reactions.as_deref());
                let word = match t {
                    Tint::Hostile => "Hostile",
                    Tint::Unfriendly => "Unfriendly",
                    Tint::Neutral => "Neutral",
                    _ => "Friendly",
                };
                // The palette's bytes are authored raw (`reaction::Tint::color`).
                let c = t.color().to_linear();
                let hex = format!("#{:02x}{:02x}{:02x}", (c.red * 255.0) as u8, (c.green * 255.0) as u8, (c.blue * 255.0) as u8);
                json!([id, n, word, hex])
            })
            .collect();
        out.push("names.factions", Value::Array(all));
    }
    // What opens each lock names its keys: it follows the item names too.
    let stamp = (db.lock_gen as usize, ptr(&db.item_list));
    if st.locks.open && st.locks.sent != Some(stamp) && db.lock_table.is_some() {
        st.locks.sent = Some(stamp);
        let items = Lookup::new(db.item_list.iter().map(|i| (i.entry, i.name.clone())).collect());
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
pub fn lock_save(args: &Value, table: &'static str, at: usize) -> Result<Option<crate::lock_edit::LockSave>, String> {
    let l = &args["lock"];
    if l.is_null() {
        return Ok(None);
    }
    Ok(Some(crate::lock_edit::LockSave {
        row: wire::to_row(&l["row"])?,
        copy: l["copy"].as_bool().unwrap_or(false),
        table,
        at,
        column: l["column"].as_str().ok_or("a lock save without its column")?.to_string(),
    }))
}
