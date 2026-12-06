//! What every web editor needs from forge, written once. An editor's back end is one
//! [`Kind`]: where its list, its records and its saves come from. [`add`] gives it the calls
//! and the topic the page's `RecordEditor` uses:
//!
//! - topic `<key>.catalog`: the list and the names, sent again whenever they change;
//! - `<key>.load {id}` → `{id, record, …extra}`;
//! - `<key>.save {id, record, label, …}` → `{saved, record}` (the record as it now is);
//! - `<key>.next_id` → the next free id; `<key>.add {…}` → the new record's id;
//! - `<key>.preview {record}`: the edited copy, for the live model preview (kinds with one);
//! - `<key>.plan_delete {id}` → what deleting it would do, `<key>.delete {id, with_lists}` →
//!   `{kept}` (kinds that can be deleted).
//!
//! The page edits a copy of the record and sends it whole to save; forge keeps the record as
//! it was loaded (Save's "before", and the new rows' defaults and number ranges).
//!
//! A new editor: a type with `impl Kind`, and `editor::add::<It>(app)` in [`super::WebPlugin`].
//! [`super::display`] is the worked example.

use std::collections::hash_map::DefaultHasher;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::catalog::Catalogs;
use crate::db::Db;
use crate::record::Record;

use super::preview::{Model, WebPreview};
use super::lists::WebLists;
use super::{wire, WebCalls, WebMsgs, WebOut};

/// What a save, a delete plan or an add may read besides the worker: the client's names, the
/// lists the page has open (as they were read: a list's save needs its "before").
pub struct Shared<'a> {
    pub cat: &'a Catalogs,
    pub lists: &'a WebLists,
    /// The client's creature display tables as the world uses them (the sandbox's once it exists).
    pub tables: Option<&'a crate::models::DisplayTables>,
}

/// One kind of record the page edits (a display, an item, a quest…): how forge's database
/// worker ([`Db`]) lists, loads, saves and makes them.
pub trait Kind: Send + Sync + 'static {
    /// The page's name for the kind: its calls are `<KEY>.load`…, its topic `<KEY>.catalog`.
    const KEY: &'static str;
    /// Calls named `<KEY>.<this>` that a system of the kind's own answers (`quest.drops`):
    /// the editor leaves them alone.
    const ALSO: &'static [&'static str] = &[];
    /// A record as the worker loads it.
    type Loaded: Clone + Send + Sync + 'static;
    fn id(loaded: &Self::Loaded) -> u32;
    fn record(loaded: &Self::Loaded) -> &Record;
    /// What the page gets with a record beside its id and rows (who uses it, next free ids…):
    /// a JSON object.
    fn extra(_loaded: &Self::Loaded) -> Value {
        json!({})
    }

    /// Ask the worker for the list and names.
    fn ask_catalog(db: &mut Db);
    /// Read the list again after the history moved (an undo or redo may add or remove a
    /// record): the whole catalog unless the kind has a lighter way.
    fn refresh_catalog(db: &mut Db) {
        Self::ask_catalog(db);
    }
    /// Changes whenever the catalog does (its address); it is sent to the page again then.
    fn catalog_stamp(db: &Db) -> usize;
    fn catalog(db: &Db) -> Value;

    /// Ask the worker for a record…
    fn load(db: &mut Db, id: u32);
    /// …and take its answer (also the record as it is after a save).
    fn take_loaded(db: &mut Db) -> Option<Result<Box<Self::Loaded>, String>>;
    /// Save `after` over `before` as one history entry called `label`. `args` is the page's
    /// whole call, for what a kind adds to it (how to save a shared record, its lists…).
    fn save(db: &mut Db, before: &Self::Loaded, after: Record, args: &Value, label: String, sh: &Shared) -> Result<(), String>;
    /// Whether the save was written (comes with the record's answer).
    fn take_saved(db: &mut Db) -> Option<bool>;

    /// Ask for the next free id, and read it once known.
    fn ask_next_id(db: &mut Db);
    fn next_id(db: &Db) -> Option<u32>;
    /// Make a new record from the wizard's `args` (`open`: the record the editor has open, to
    /// start from)…
    fn add(db: &mut Db, args: &Value, open: Option<&Self::Loaded>) -> Result<(), String>;
    /// …and take the new record's id.
    fn take_added(db: &mut Db) -> Option<Result<u32, String>>;

    /// The model to show beside the record (`Some(None)`: there is none to show), for kinds
    /// with a live preview. `look`: what the page picked to show when the record alone doesn't
    /// say (a creature's display); `sig` changes with the record, the look and the catalog.
    fn preview(_db: &Db, _record: &Record, _look: &Value, _sig: u64, _sh: &Shared) -> Option<Option<(benilla_formats::CreatureModel, f32)>> {
        None
    }

    /// Ask what deleting record `id` would do (kinds that can't be deleted refuse)…
    fn plan_delete(_db: &mut Db, _id: u32) -> Result<(), String> {
        Err(format!("a {} can't be deleted here", Self::KEY))
    }
    /// …and take the answer: `{entry, name, blockers, just_blockers, always, notes, lists}`
    /// ([`plan_json`]).
    fn take_plan(_db: &mut Db, _sh: &Shared) -> Option<Result<Value, String>> {
        None
    }
    /// Delete it (with its lists only nothing else uses, when `with_lists`)…
    fn delete(_db: &mut Db, _id: u32, _with_lists: bool) -> Result<(), String> {
        Err(format!("a {} can't be deleted here", Self::KEY))
    }
    /// …and take the answer: what was kept because others use it.
    fn take_deleted(_db: &mut Db) -> Option<Result<Vec<String>, String>> {
        None
    }
}

/// A delete plan as the page's prompt reads it.
pub fn plan_json(p: &crate::creature_delete::DeletePlan) -> Value {
    json!({
        "entry": p.entry,
        "name": p.name,
        "spawns": p.spawns,
        "blockers": p.blockers,
        "just_blockers": p.just_blockers,
        "always": p.always,
        "notes": p.notes,
        "lists": p.lists.iter().map(|l| json!({"title": l.title, "shared_with": l.shared_with})).collect::<Vec<_>>(),
    })
}

/// A read or a save the page waits for. They go to the worker one at a time, in the order
/// they were asked: the worker's answers carry no name, so two under way at once could not
/// be told apart (and one asked while an answer was coming in used to lose it, leaving the
/// page on "Loading…" for good).
enum Job {
    Load { call: u64, id: u32 },
    Save { call: u64, args: Value },
}

/// A kind's state between frames: what the page waits for, and the record it has open.
#[derive(Resource)]
pub struct Port<K: Kind> {
    /// The page's editor is open (it watches the catalog).
    open: bool,
    asked_catalog: bool,
    /// [`Db::history_gen`] when the catalog was last asked for.
    catalog_history: u64,
    /// The catalog last sent.
    sent_catalog: usize,
    /// `load` and `save` calls waiting their turn, oldest first.
    jobs: VecDeque<Job>,
    /// The first of them is with the worker.
    asked: bool,
    next_id: Vec<u64>,
    add: Option<u64>,
    plan: Option<u64>,
    delete: Option<u64>,
    /// The record as last loaded: Save's "before".
    loaded: Option<Box<K::Loaded>>,
    /// The page's edited copy, for the preview (and what it hashes to, with the look).
    edit: Option<(u64, Record)>,
    /// What the page picked to show in the preview (`<key>.preview`'s `look`).
    look: Value,
    /// This port set [`WebPreview::model`] (and clears it when its editor closes).
    previewing: bool,
    kind: PhantomData<fn() -> K>,
}

impl<K: Kind> Default for Port<K> {
    fn default() -> Self {
        Self {
            open: false,
            asked_catalog: false,
            catalog_history: 0,
            sent_catalog: 0,
            jobs: VecDeque::new(),
            asked: false,
            next_id: Vec::new(),
            add: None,
            plan: None,
            delete: None,
            loaded: None,
            edit: None,
            look: Value::Null,
            previewing: false,
            kind: PhantomData,
        }
    }
}

/// Every editor's system runs here: after the page's messages are in, before the preview and
/// the answers go out.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct WebEditors;

/// The editors' own systems (inside [`WebEditors`]), after the lists they save with are read.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Saves;

/// Give the page an editor of kind `K`.
pub fn add<K: Kind>(app: &mut App) {
    app.init_resource::<Port<K>>().add_systems(Update, drive::<K>.in_set(WebEditors).in_set(Saves));
    app.world_mut().resource_mut::<WebCalls>().0.push(K::KEY);
}

fn drive<K: Kind>(
    mut st: ResMut<Port<K>>,
    mut db: ResMut<Db>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
    mut preview: ResMut<WebPreview>,
    (cat, lists, tables): (Res<Catalogs>, Res<WebLists>, Option<Res<crate::models::DisplayTables>>),
) {
    let st = &mut *st;
    let sh = Shared { cat: &cat, lists: &lists, tables: tables.as_deref() };
    let topic = format!("{}.catalog", K::KEY);
    if msgs.ready() {
        // The page started again: nothing it asked before is waited for.
        let previewing = st.previewing;
        *st = Port::default();
        if previewing {
            preview.model = None;
        }
    }
    for m in &msgs.0 {
        let t = m["t"].as_str().unwrap_or("");
        if t == "sub" && m["topic"] == *topic {
            st.open = true;
            st.sent_catalog = 0;
        } else if t == "unsub" && m["topic"] == *topic {
            // The page's editor closed: no preview. The record stays (Save's "before"): the
            // page opens on it again without reading it when nothing has changed since.
            st.open = false;
            st.edit = None;
            if std::mem::take(&mut st.previewing) {
                preview.model = None;
            }
        } else if t.strip_suffix(".preview") == Some(K::KEY) {
            st.look = m.get("look").cloned().unwrap_or(Value::Null);
            st.edit = match (&st.loaded, m.get("record").filter(|r| !r.is_null())) {
                (Some(loaded), Some(r)) => wire::to_record(r, K::record(loaded)).ok().map(|rec| {
                    let mut h = DefaultHasher::new();
                    r.to_string().hash(&mut h);
                    (h.finish(), rec)
                }),
                _ => None,
            };
        }
    }
    let prefix = format!("{}.", K::KEY);
    for c in msgs.calls(&prefix) {
        match &c.name[prefix.len()..] {
            "load" => st.jobs.push_back(Job::Load { call: c.id, id: c.args["id"].as_u64().unwrap_or(0) as u32 }),
            "save" => st.jobs.push_back(Job::Save { call: c.id, args: c.args.clone() }),
            "next_id" => {
                K::ask_next_id(&mut db);
                st.next_id.push(c.id);
            }
            "add" => match K::add(&mut db, c.args, st.loaded.as_deref()) {
                Ok(()) => st.add = Some(c.id),
                Err(e) => out.reply(c.id, Err(e)),
            },
            "plan_delete" => match K::plan_delete(&mut db, c.args["id"].as_u64().unwrap_or(0) as u32) {
                Ok(()) => st.plan = Some(c.id),
                Err(e) => out.reply(c.id, Err(e)),
            },
            "delete" => {
                let id = c.args["id"].as_u64().unwrap_or(0) as u32;
                match K::delete(&mut db, id, c.args["with_lists"].as_bool().unwrap_or(false)) {
                    Ok(()) => st.delete = Some(c.id),
                    Err(e) => out.reply(c.id, Err(e)),
                }
            }
            other if K::ALSO.contains(&other) => {}
            other => out.reply(c.id, Err(format!("forge has no \"{}.{other}\"", K::KEY))),
        }
    }

    // The catalog, again whenever a new one is read.
    if st.open && db.is_connected() {
        if !st.asked_catalog {
            K::ask_catalog(&mut db);
            st.asked_catalog = true;
            st.catalog_history = db.history_gen;
        } else if st.catalog_history != db.history_gen {
            // An undo or redo may have added or removed a record: the list follows.
            st.catalog_history = db.history_gen;
            K::refresh_catalog(&mut db);
        }
        let at = K::catalog_stamp(&db);
        if st.sent_catalog != at {
            st.sent_catalog = at;
            out.push(&topic, K::catalog(&db));
        }
    }

    // Reads and saves, one at a time.
    loop {
        if !st.asked {
            match st.jobs.front() {
                None => break,
                Some(Job::Load { id, .. }) => {
                    K::load(&mut db, *id);
                    st.asked = true;
                }
                Some(Job::Save { call, args }) => {
                    // Nothing left over from before may pass for this save's answer.
                    let _ = (K::take_loaded(&mut db), K::take_saved(&mut db));
                    match save::<K>(st, &mut db, args, &sh) {
                        Ok(()) => st.asked = true,
                        Err(e) => {
                            out.reply(*call, Err(e));
                            st.jobs.pop_front();
                            continue;
                        }
                    }
                }
            }
        }
        let Some(answer) = K::take_loaded(&mut db) else { break };
        let saved = K::take_saved(&mut db);
        // Another record's answer (asked before the page started again): not this read's.
        if let (Some(Job::Load { id, .. }), Ok(rec)) = (st.jobs.front(), &answer) {
            if K::id(rec) != *id {
                continue;
            }
        }
        let record = answer.map(|rec| {
            let j = record_json::<K>(&rec);
            st.loaded = Some(rec);
            st.edit = None;
            j
        });
        st.asked = false;
        match st.jobs.pop_front() {
            Some(Job::Save { call, .. }) => out.reply(call, record.map(|r| json!({"saved": saved.unwrap_or(false), "record": r}))),
            Some(Job::Load { call, id }) => {
                out.reply(call, record.clone());
                // The same record asked for again meanwhile: this answer is theirs too.
                while matches!(st.jobs.front(), Some(Job::Load { id: next, .. }) if *next == id) {
                    if let Some(Job::Load { call, .. }) = st.jobs.pop_front() {
                        out.reply(call, record.clone());
                    }
                }
            }
            None => {}
        }
    }
    if let (Some(id), false) = (K::next_id(&db), st.next_id.is_empty()) {
        for call in st.next_id.drain(..) {
            out.reply(call, Ok(json!(id)));
        }
    }
    if let Some(call) = st.add {
        if let Some(r) = K::take_added(&mut db) {
            st.add = None;
            out.reply(call, r.map(|id| json!(id)));
        }
    }
    if let Some(call) = st.plan {
        if let Some(r) = K::take_plan(&mut db, &sh) {
            st.plan = None;
            out.reply(call, r);
        }
    }
    if let Some(call) = st.delete {
        if let Some(r) = K::take_deleted(&mut db) {
            st.delete = None;
            if r.is_ok() {
                st.loaded = None;
            }
            out.reply(call, r.map(|kept| json!({ "kept": kept })));
        }
    }

    // The preview: the page's edited copy, else the record as loaded.
    if let (true, Some(loaded)) = (st.open, &st.loaded) {
        let (edit_sig, rec) = match &st.edit {
            Some((sig, rec)) => (*sig, rec),
            None => (u64::from(K::id(loaded)), K::record(loaded)),
        };
        let mut h = DefaultHasher::new();
        (edit_sig, st.look.to_string(), K::catalog_stamp(&db), sh.tables.map(|t| t.gen)).hash(&mut h);
        let sig = h.finish();
        if let Some(model) = K::preview(&db, rec, &st.look, sig, &sh) {
            preview.model = Some(Model { sig, model });
            st.previewing = true;
        }
    } else if std::mem::take(&mut st.previewing) {
        preview.model = None;
    }
}

fn save<K: Kind>(st: &Port<K>, db: &mut Db, args: &Value, sh: &Shared) -> Result<(), String> {
    let loaded = st.loaded.as_ref().ok_or("no record is loaded")?;
    if args["id"].as_u64() != Some(u64::from(K::id(loaded))) {
        return Err("that record isn't the one loaded".into());
    }
    let after = wire::to_record(&args["record"], K::record(loaded))?;
    let label = args["label"].as_str().ok_or("a save needs its history label")?.to_string();
    K::save(db, loaded, after, args, label, sh)
}

fn record_json<K: Kind>(rec: &K::Loaded) -> Value {
    let mut j = K::extra(rec);
    if !j.is_object() {
        j = json!({});
    }
    j["id"] = json!(K::id(rec));
    j["record"] = wire::record(K::record(rec));
    j
}
