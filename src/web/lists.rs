//! Lists edited in place, for every web editor (an item's contents, a chest's loot, a
//! creature's drops…): the page reads a list, edits its rows beside the record, and sends them
//! back with the record's save, which writes both as one history entry.
//!
//! - `list.load {kind, id}` → `{kind, id, record, users, references, gossip}` (id 0: an empty
//!   list to fill; `gossip`: a menu's extras, [`gossip_json`]). forge keeps what it sent
//!   ([`WebLists`]): the save's "before".
//! - `list.index {kind}` → every list of the kind `[[id, rows, users, first user, names]]`, for
//!   "Shared…" and the shared drop lists a loot row can roll.
//! - `list.name {kind, id, name}`: name a shared list (topic `list.names` follows).
//! - `loot.suggest {item, rank, grouped}` → `{chance, why}` or null: Blizzard's usual chance
//!   ([`crate::records::lists::loot_suggest`]).
//!
//! [`to_saves`] turns the page's lists into [`AttachedSave`]s for a kind's save.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::Db;
use crate::records::lists::Owner;
use crate::records::lists::{self, AttachedSave, ListRecord, User};

use super::{wire, WebMsgs, WebOut};

/// The lists the page has read, as they were (by kind key and id), and the calls waiting.
#[derive(Resource, Default)]
pub struct WebLists {
    read: HashMap<(&'static str, u32), ListRecord>,
    /// `list.load` calls waiting: (call, kind key, id).
    loads: Vec<(u64, &'static str, u32)>,
    /// `list.index` calls waiting: (call, kind key).
    indexes: Vec<(u64, &'static str)>,
    /// `loot.suggest` calls waiting for Blizzard's chances to be read.
    suggests: Vec<(u64, Value)>,
    names_open: bool,
    names_sent: usize,
}

impl WebLists {
    /// A list as the page read it.
    pub fn read(&self, kind: &str, id: u32) -> Option<&ListRecord> {
        self.read.iter().find(|((k, i), _)| *k == kind && *i == id).map(|(_, l)| l)
    }
}

fn user_json(u: &User) -> Value {
    let (kind, id, name) = match u {
        User::Creature(e, n) => ("creature", *e, n.as_str()),
        User::Object(e, n) => ("object", *e, n.as_str()),
        User::Item(e, n) => ("item", *e, n.as_str()),
        User::List(k, i) => ("list", *i, *k),
    };
    json!({ "kind": kind, "id": id, "name": name, "text": u.text() })
}

/// A list as the page reads it.
pub fn list_json(l: &ListRecord) -> Value {
    let mut refs: Vec<(&u32, &lists::RefItems)> = l.references.iter().collect();
    refs.sort_by_key(|(id, _)| **id);
    json!({
        "kind": l.kind.key,
        "id": l.id,
        "record": wire::record(&l.record),
        "users": l.users.iter().map(user_json).collect::<Vec<_>>(),
        "references": refs.into_iter().map(|(id, items)| json!([id, items])).collect::<Vec<_>>(),
        "gossip": l.gossip.as_deref().map(gossip_json),
        // Script id → its steps as text (a spell list's and AI events' scripts, read only).
        "scripts": by_id(&l.scripts),
        "ai": l.ai.as_deref().map(|a| json!({ "conditions": by_id(&a.conditions), "free_ids": a.free_ids })),
    })
}

fn by_id<T: serde::Serialize>(m: &HashMap<u32, T>) -> Value {
    Value::Object(m.iter().map(|(k, v)| (k.to_string(), json!(v))).collect())
}

/// A gossip menu's extras: what its conditions check, its scripts' steps, the other menus
/// showing its greetings, how often its words are used elsewhere, map points' names, the next
/// free text ids; and what the layout names (option icons, what an option does, the services
/// it needs).
fn gossip_json(g: &lists::GossipInfo) -> Value {
    json!({
        "conditions": by_id(&g.conditions),
        "scripts": by_id(&g.scripts),
        "text_others": by_id(&g.text_others),
        "broadcast_others": by_id(&g.broadcast_others),
        "poi": by_id(&g.poi),
        "next_text": g.next_text,
        "next_broadcast": g.next_broadcast,
        "icons": crate::records::lists::gossip::ICONS.iter().map(|(v, n)| json!([v, n])).collect::<Vec<_>>(),
        "actions": crate::records::lists::gossip::ACTIONS.iter().map(|(k, n, flag, icon)| json!([k, n, flag, icon])).collect::<Vec<_>>(),
        "npc_flags": crate::records::creatures::NPC_FLAGS.iter().map(|(b, n)| json!([b, n])).collect::<Vec<_>>(),
    })
}

/// The page's lists of a save (`args.lists`: `[{kind, id, record, own, column, parent}]`) as
/// the worker's [`AttachedSave`]s, nested ones (`parent` = [kind, id]) first as it sent them.
/// `row` = the owner's template row naming them.
pub fn to_saves(
    web: &WebLists,
    args: &Value,
    owner: Owner,
    entry: u32,
    row: usize,
    columns: &[(&'static str, &'static str)],
) -> Result<Vec<AttachedSave>, String> {
    let mut out = Vec::new();
    for l in args["lists"].as_array().into_iter().flatten() {
        let key = l["kind"].as_str().ok_or("a list without its kind")?;
        let kind = lists::kind(key).ok_or_else(|| format!("no list kind {key}"))?;
        let id = l["id"].as_u64().unwrap_or(0) as u32;
        let before = web
            .read(key, id)
            .ok_or_else(|| format!("{} {id} wasn't read: open it again", kind.title))?
            .clone();
        let after = wire::to_record(&l["record"], &before.record)?;
        let parent = match l["parent"].as_array() {
            Some(p) => {
                let pk = p.first().and_then(Value::as_str).ok_or("a nested list without its parent")?;
                let pk = lists::kind(pk).ok_or_else(|| format!("no list kind {pk}"))?.key;
                Some((pk, p.get(1).and_then(Value::as_u64).unwrap_or(0) as u32))
            }
            None => None,
        };
        let column = if parent.is_some() {
            lists::BY_ENTRY
        } else {
            columns
                .iter()
                .find(|(k, _)| *k == kind.key)
                .map(|(_, c)| *c)
                .ok_or_else(|| format!("a {} doesn't have {}", owner_noun(owner), kind.title))?
        };
        out.push(AttachedSave {
            before,
            after,
            own: l["own"].as_bool().unwrap_or(false),
            row,
            column,
            owner,
            entry,
            parent,
        });
    }
    Ok(out)
}

fn owner_noun(o: Owner) -> &'static str {
    match o {
        Owner::Creature => "creature",
        Owner::Object => "gameobject",
        Owner::Item => "item",
    }
}

fn suggestion(db: &mut Db, args: &Value) -> Option<Value> {
    let stats = db.loot_stats()?;
    let item = args["item"].as_u64().unwrap_or(0) as u32;
    let rank = args["rank"].as_u64().map(|r| r.min(255) as u8);
    let s = stats.suggest(item, rank, args["grouped"].as_bool().unwrap_or(false));
    Some(s.map_or(Value::Null, |s| json!({ "chance": s.chance, "why": s.why })))
}

pub fn drive(mut st: ResMut<WebLists>, mut db: ResMut<Db>, msgs: Res<WebMsgs>, mut out: ResMut<WebOut>) {
    let st = &mut *st;
    if msgs.ready() {
        *st = WebLists::default();
    }
    for m in &msgs.0 {
        match (m["t"].as_str(), m["topic"].as_str()) {
            (Some("sub"), Some("list.names")) => {
                st.names_open = true;
                st.names_sent = 0;
            }
            (Some("unsub"), Some("list.names")) => st.names_open = false,
            _ => {}
        }
    }
    for c in msgs.calls("list.load") {
        let key = c.args["kind"].as_str().unwrap_or("");
        match lists::kind(key) {
            Some(kind) => {
                let id = c.args["id"].as_u64().unwrap_or(0) as u32;
                db.load_attached(kind.key, id);
                st.loads.push((c.id, kind.key, id));
            }
            None => out.reply(c.id, Err(format!("no list kind {key}"))),
        }
    }
    for c in msgs.calls("list.index") {
        let key = c.args["kind"].as_str().unwrap_or("");
        match lists::kind(key) {
            Some(kind) => st.indexes.push((c.id, kind.key)),
            None => out.reply(c.id, Err(format!("no list kind {key}"))),
        }
    }
    for c in msgs.calls("list.name") {
        match c.args["kind"].as_str().and_then(lists::kind) {
            Some(kind) => {
                let id = c.args["id"].as_u64().unwrap_or(0) as u32;
                db.set_list_name(kind.key, id, c.args["name"].as_str().unwrap_or("").trim().to_string());
                out.reply(c.id, Ok(Value::Null));
            }
            None => out.reply(c.id, Err("no such list kind".into())),
        }
    }
    for c in msgs.calls("loot.suggest") {
        st.suggests.push((c.id, c.args.clone()));
    }

    // Answers: only the lists the page asked for (nothing else is sent).
    if !st.loads.is_empty() {
        let mut rest = Vec::new();
        for (key, id, l) in std::mem::take(&mut db.attached) {
            match st.loads.iter().position(|w| (w.1, w.2) == (key, id)) {
                Some(at) => {
                    let (call, _, _) = st.loads.remove(at);
                    out.reply(
                        call,
                        l.map(|l| {
                            let j = list_json(&l);
                            st.read.insert((key, id), *l);
                            j
                        }),
                    );
                    // Asked twice for the same list: the others get it too.
                    while let Some(at) = st.loads.iter().position(|w| (w.1, w.2) == (key, id)) {
                        let (call, _, _) = st.loads.remove(at);
                        match st.read.get(&(key, id)) {
                            Some(l) => out.reply(call, Ok(list_json(l))),
                            None => out.reply(call, Err("couldn't read it".into())),
                        }
                    }
                }
                None => rest.push((key, id, l)),
            }
        }
        db.attached = rest;
    }
    st.indexes.retain(|&(call, key)| match db.list_index(key) {
        Some(all) => {
            let rows: Vec<Value> = all.iter().map(|s| json!([s.id, s.rows, s.users, s.first, s.names_lc])).collect();
            out.reply(call, Ok(Value::Array(rows)));
            false
        }
        None => true,
    });
    if !st.suggests.is_empty() {
        let mut waiting = Vec::new();
        for (call, args) in std::mem::take(&mut st.suggests) {
            match suggestion(&mut db, &args) {
                Some(v) => out.reply(call, Ok(v)),
                None if db.is_connected() => waiting.push((call, args)),
                None => out.reply(call, Ok(Value::Null)),
            }
        }
        st.suggests = waiting;
    }
    if st.names_open && db.is_connected() {
        let names = db.list_names();
        let at = Arc::as_ptr(&names) as usize;
        if db.list_names_ready() && at != st.names_sent {
            st.names_sent = at;
            let mut all: Vec<Value> = names.iter().map(|((k, id), n)| json!([k, id, n])).collect();
            all.sort_by_key(|v| (v[0].as_str().map(str::to_string), v[1].as_u64()));
            out.push("list.names", Value::Array(all));
        }
    }
}
