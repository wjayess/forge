//! The item tooltip's questions: what only the client's files know of it
//! ([`crate::client::tooltip`]).
//!
//! - `item.words {keys}` → `{strings: {KEY: text}, kinds: [[class, subclass, name, hidden]]}`:
//!   the game's own lines of text by their GlobalStrings keys (a key the client lacks is left
//!   out), and each kind of item's name on the slot and type line;
//! - `item.spell_lines {spells: [id]}` → `[[id, text | null]]`: what each spell does, as a
//!   Use / Equip / Chance on hit line says it (null: it has no description, so no line);
//! - `item.set {id}` → `{name, items: [entry], bonuses: [[pieces, text]], skill, skill_rank}`
//!   or null;
//! - `item.spell_as {id, row}` → `{text | null, range: [least, most] | null, melee, cast}`:
//!   a spell's description, range (yd) and cast time (ms) as this row of the server's
//!   `spell_template` would make them read (the spell editor's, as it is edited).
//!
//! The tables are read once, the first time the page asks, on a thread (Spell.dbc is large);
//! the calls that came meanwhile are answered when they are in. The item sets are read again
//! whenever forge changes them ([`crate::db::Db::item_sets_gen`]) and the spells whenever it
//! changes one ([`crate::db::Db::spells_gen`]; on a thread again), and the page is told
//! (`{t: "item.sets"}`, `{t: "item.spells"}`) so it asks again for the ones it shows.

use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task};
use benilla_assets::LockRecover;
use serde_json::{json, Map, Value};

use crate::changes::folder::ChangesFolder;
use crate::client::tooltip::TooltipTables;
use crate::db::Db;

use super::{tex, Served, WebMsgs, WebOut};

/// The calls answered here (after `item.`).
pub const CALLS: &[&str] = &["words", "spell_lines", "set", "spell_as"];

/// A call waiting for the tables.
struct Asked {
    id: u64,
    what: String,
    args: Value,
}

#[derive(Resource, Default)]
pub struct WebTooltip {
    tables: Option<TooltipTables>,
    reading: Option<Task<Result<TooltipTables, String>>>,
    /// They couldn't be read: every call is answered with why.
    failed: Option<String>,
    waiting: Vec<Asked>,
    /// [`Db::item_sets_gen`] as of the sets in `tables`.
    sets_as_of: u64,
    /// [`Db::spells_gen`] as of the spells in `tables`.
    spells_as_of: u64,
    /// The spells read again on a thread, to take the place of the ones in `tables`.
    rereading: Option<Task<Result<benilla_formats::SpellCatalog, String>>>,
}

impl WebTooltip {
    /// Start reading the tables, unless that is under way or done.
    fn read(&mut self, served: &Served) {
        if self.tables.is_some() || self.reading.is_some() || self.failed.is_some() {
            return;
        }
        match tex::chain(&served.archives) {
            Ok(chain) => {
                self.reading = Some(AsyncComputeTaskPool::get().spawn(async move {
                    TooltipTables::read(&mut chain.lock_recover()).map_err(|e| format!("Reading the tooltip's tables: {e:#}"))
                }));
            }
            Err(e) => self.failed = Some(e),
        }
    }

    /// Take the tables once the thread has them.
    fn land(&mut self) {
        let Some(done) = self.reading.as_mut().and_then(|task| block_on(future::poll_once(task))) else { return };
        self.reading = None;
        match done {
            Ok(tables) => self.tables = Some(tables),
            Err(e) => {
                warn!("forge: {e}");
                self.failed = Some(e);
            }
        }
    }
}

impl WebTooltip {
    /// The sets as forge last left them: the engine's archives were opened before any change
    /// made since, so they are read from the client's files as they are now. Says whether
    /// they were read again.
    fn follow_sets(&mut self, db: &Db, folder: Option<&ChangesFolder>) -> bool {
        let (Some(tables), Some(folder)) = (&mut self.tables, folder) else { return false };
        if self.sets_as_of == db.item_sets_gen {
            return false;
        }
        self.sets_as_of = db.item_sets_gen;
        let read = folder.client().chain().and_then(|mut chain| tables.read_sets(&mut chain));
        if let Err(e) = read {
            warn!("forge: reading the item sets again: {e:#}");
        }
        true
    }
}

impl WebTooltip {
    /// The spells as forge last left them, read on a thread from the client's files as they
    /// are now. Says whether new ones just came in.
    fn follow_spells(&mut self, db: &Db, folder: Option<&ChangesFolder>) -> bool {
        if self.spells_as_of != db.spells_gen && self.tables.is_some() {
            let Some(folder) = folder else { return false };
            self.spells_as_of = db.spells_gen;
            let client = folder.client();
            self.rereading = Some(AsyncComputeTaskPool::get().spawn(async move {
                let mut chain = client.chain().map_err(|e| format!("{e:#}"))?;
                benilla_formats::load_spell_catalog(&mut chain).map_err(|e| format!("{e:#}"))
            }));
        }
        let Some(done) = self.rereading.as_mut().and_then(|task| block_on(future::poll_once(task))) else { return false };
        self.rereading = None;
        match (done, &mut self.tables) {
            (Ok(spells), Some(tables)) => {
                tables.put_spells(spells);
                true
            }
            (Err(e), _) => {
                warn!("forge: reading the spells again: {e}");
                false
            }
            _ => false,
        }
    }
}

pub fn drive(
    mut tip: ResMut<WebTooltip>,
    served: Res<Served>,
    db: Res<Db>,
    folder: Option<Res<ChangesFolder>>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
) {
    for c in msgs.calls("item.") {
        let what = &c.name["item.".len()..];
        if CALLS.contains(&what) {
            tip.waiting.push(Asked { id: c.id, what: what.to_string(), args: c.args.clone() });
        }
    }
    tip.land();
    if tip.follow_sets(&db, folder.as_deref()) {
        out.msgs.push(json!({ "t": "item.sets" }));
    }
    if tip.follow_spells(&db, folder.as_deref()) {
        out.msgs.push(json!({ "t": "item.spells" }));
    }
    if tip.waiting.is_empty() {
        return;
    }
    tip.read(&served);
    let tip = &mut *tip;
    if let Some(tables) = &tip.tables {
        for a in tip.waiting.drain(..) {
            out.reply(a.id, Ok(answer(tables, &a.what, &a.args)));
        }
    } else if let Some(why) = &tip.failed {
        for a in tip.waiting.drain(..) {
            out.reply(a.id, Err(why.clone()));
        }
    }
}

fn answer(t: &TooltipTables, what: &str, args: &Value) -> Value {
    let ids = |v: &Value| v.as_array().into_iter().flatten().filter_map(Value::as_u64).map(|n| n as u32).collect::<Vec<_>>();
    match what {
        "words" => {
            let strings: Map<String, Value> = args["keys"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|key| Some((key.to_string(), json!(t.word(key)?))))
                .collect();
            let kinds: Vec<Value> = t.kinds().iter().map(|k| json!([k.class, k.subclass, k.name, k.hidden])).collect();
            json!({ "strings": strings, "kinds": kinds })
        }
        "spell_lines" => ids(&args["spells"]).into_iter().map(|id| json!([id, t.spell_text(id)])).collect(),
        "spell_as" => {
            let said = t.spell_as(args["id"].as_u64().unwrap_or(0) as u32, &super::wire::to_row(&args["row"]).unwrap_or_default());
            json!({ "text": said.text, "range": said.range.map(|(least, most)| [least, most]), "melee": said.melee, "cast": said.cast_ms })
        }
        _ => match t.set(args["id"].as_u64().unwrap_or(0) as u32) {
            Some(set) => json!({
                "name": set.name,
                "items": set.items,
                "bonuses": set.bonuses.iter().map(|(pieces, text)| json!([pieces, text])).collect::<Vec<_>>(),
                "skill": set.skill,
                "skill_rank": set.skill_rank,
            }),
            None => Value::Null,
        },
    }
}
