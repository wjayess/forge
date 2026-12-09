//! What every web editor needs from forge, written once. An editor's back end is one
//! [`Kind`]: a kind of record the worker handles ([`RecordKind`]), and what the page says and
//! hears about it. [`add`] gives it the calls and the topic the page's `RecordEditor` uses:
//!
//! - topic `<name>.catalog`: the list and the names, sent again whenever they change;
//! - `<name>.load {id}` → `{id, record, …extra}`;
//! - `<name>.save {id, record, label, …}` → `{saved, record}` (the record as it now is);
//! - `<name>.next_id` → the next free id; `<name>.add {…}` → the new record's id;
//! - `<name>.preview {record}`: the edited copy, for the live model preview (kinds with one);
//! - `<name>.plan_delete {id}` → what deleting it would do, `<name>.delete {id, fix}` →
//!   `{kept}` (kinds that can be deleted).
//!
//! The page edits a copy of the record and sends it whole to save; forge keeps the record as
//! it was loaded (Save's "before", and the new rows' defaults and number ranges).
//!
//! A new editor: its kind of record (`impl RecordKind`, in `db/kinds/`), `impl Kind` for it
//! in a file here, and `editor::add::<It>(app)` in [`super::WebPlugin`]. [`super::display`] is
//! the worked example.

use std::collections::hash_map::DefaultHasher;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::client::catalog::Catalogs;
use crate::records::delete::DeletePlan;
use crate::db::{Db, RecordKind};
use crate::records::record::Record;

use super::preview::{Model, WebPreview};
use super::lists::WebLists;
use super::{wire, WebCalls, WebMsgs, WebOut};

/// What a save, a delete plan or an add may read besides the worker: the client's names, the
/// lists the page has open (as they were read: a list's save needs its "before").
pub struct Shared<'a> {
    pub cat: &'a Catalogs,
    pub lists: &'a WebLists,
    /// The client's creature display tables as the world uses them.
    pub tables: Option<&'a crate::world::models::DisplayTables>,
}

/// One kind of record the page edits: a [`RecordKind`] (how the worker lists, reads, saves,
/// makes and deletes them), and here what the page says and hears about it. Its calls are
/// `<NAME>.load`…, its topic `<NAME>.catalog`.
pub trait Kind: RecordKind {
    /// Calls named `<NAME>.<this>` that a system of the kind's own answers (`quest.drops`):
    /// the editor leaves them alone.
    const ALSO: &'static [&'static str] = &[];

    /// What the page gets with a record beside its id and rows (who uses it, next free ids…):
    /// a JSON object.
    fn extra(_loaded: &Self::Loaded) -> Value {
        json!({})
    }

    /// The list and the names as the page reads them.
    fn catalog_json(db: &Db) -> Value;
    /// Changes whenever what [`Kind::catalog_json`] reads does (the catalog is sent to the
    /// page again then): the kind's own catalog, unless it reads more.
    fn catalog_stamp(db: &Db) -> usize {
        stamp(&db.catalog::<Self>())
    }

    /// What a save carries besides the record's rows, read from the page's call (`args`: all
    /// of it): how to save a shared record, its lists…
    fn to_save(before: &Self::Loaded, after: &Record, args: &Value, sh: &Shared) -> Result<Self::Save, String>;
    /// The new record the wizard's `args` ask for (`open`: the record the editor has open, to
    /// start from). Its id is picked by the worker.
    fn to_new(args: &Value, open: Option<&Self::Loaded>) -> Result<Self::New, String>;

    /// The model to show beside the record (`Some(None)`: there is none to show), for kinds
    /// with a live preview. `look`: what the page picked to show when the record alone doesn't
    /// say (a creature's display); `sig` changes with the record, the look and the catalog.
    fn preview(_db: &Db, _record: &Record, _look: &Value, _sig: u64, _sh: &Shared) -> Option<Option<(benilla_formats::CreatureModel, f32)>> {
        None
    }

    /// What only forge's client side knows about a delete, added to the worker's plan.
    fn finish_plan(_plan: &mut DeletePlan, _sh: &Shared) {}
}

/// A stamp for [`Kind::catalog_stamp`]: where `shared` is, which changes when it is read again.
pub fn stamp<T>(shared: &Arc<T>) -> usize {
    Arc::as_ptr(shared) as usize
}

/// A delete plan as the page's prompt reads it.
fn plan_json(p: &DeletePlan) -> Value {
    json!({
        "entry": p.entry,
        "name": p.name,
        "spawns": p.spawns,
        "blockers": p.blockers,
        "fixable": p.fixable,
        "always": p.always,
        "notes": p.notes,
        "lists": p.lists.iter().map(|l| json!({"title": l.title, "shared_with": l.shared_with})).collect::<Vec<_>>(),
        // Quests deleted with it (it was their only objective): what each takes and changes.
        "quests": p.quests.iter().map(|q| json!({"entry": q.entry, "name": q.name, "always": q.always, "fixable": q.fixable, "notes": q.notes})).collect::<Vec<_>>(),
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

/// The page's editor of kind `K`, as forge sees it between frames: what the page waits for,
/// and the record it has open.
#[derive(Resource)]
pub struct Port<K: Kind> {
    /// The page's editor is open (it watches the catalog).
    open: bool,
    asked_catalog: bool,
    /// [`Db::history_gen`] when the catalog was last asked for.
    catalog_history: u64,
    /// The stamp of the catalog last sent.
    sent_catalog: usize,
    /// `load` and `save` calls waiting their turn, oldest first.
    jobs: VecDeque<Job>,
    /// The first of them is with the worker.
    asked: bool,
    /// The calls waiting for each of the worker's other answers.
    next_id: Vec<u64>,
    add: Option<u64>,
    plan: Option<u64>,
    delete: Option<u64>,
    /// The record as last loaded: Save's "before".
    loaded: Option<Arc<K::Loaded>>,
    /// The page's edited copy, for the preview (and what it hashes to).
    edit: Option<(u64, Record)>,
    /// What the page picked to show in the preview (`<name>.preview`'s `look`).
    look: Value,
    /// This port set [`WebPreview::model`] (and clears it when its editor closes).
    previewing: bool,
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
    app.world_mut().resource_mut::<WebCalls>().0.push(K::NAME);
}

/// One frame of an editor: what the page asked, what the worker answered, what the page is
/// told.
fn drive<K: Kind>(
    mut port: ResMut<Port<K>>,
    mut db: ResMut<Db>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
    mut preview: ResMut<WebPreview>,
    (cat, lists, tables): (Res<Catalogs>, Res<WebLists>, Option<Res<crate::world::models::DisplayTables>>),
) {
    let sh = Shared { cat: &cat, lists: &lists, tables: tables.as_deref() };
    if msgs.ready() {
        port.restart(&mut preview);
    }
    port.hear(&msgs, &mut db, &mut out, &mut preview);
    port.follow_catalog(&mut db, &mut out);
    port.run_jobs(&mut db, &mut out, &sh);
    port.pass_answers(&mut db, &mut out, &sh);
    port.show_preview(&db, &mut preview, &sh);
}

impl<K: Kind> Port<K> {
    /// The page started again: nothing it asked before is waited for.
    fn restart(&mut self, preview: &mut WebPreview) {
        self.stop_preview(preview);
        *self = Port::default();
    }

    fn stop_preview(&mut self, preview: &mut WebPreview) {
        if std::mem::take(&mut self.previewing) {
            preview.model = None;
        }
    }

    /// The page's messages and calls: reads and saves join the queue, the rest goes to the
    /// worker at once.
    fn hear(&mut self, msgs: &WebMsgs, db: &mut Db, out: &mut WebOut, preview: &mut WebPreview) {
        let topic = catalog_topic::<K>();
        for m in &msgs.0 {
            let t = m["t"].as_str().unwrap_or("");
            if t == "sub" && m["topic"] == *topic {
                self.open = true;
                self.sent_catalog = 0;
            } else if t == "unsub" && m["topic"] == *topic {
                // The page's editor closed: no preview. The record stays (Save's "before"): the
                // page opens on it again without reading it when nothing has changed since.
                self.open = false;
                self.edit = None;
                self.stop_preview(preview);
            } else if t.strip_suffix(".preview") == Some(K::NAME) {
                self.look = m.get("look").cloned().unwrap_or(Value::Null);
                self.edit = match (&self.loaded, m.get("record").filter(|r| !r.is_null())) {
                    (Some(loaded), Some(r)) => wire::to_record(r, K::record(loaded)).ok().map(|rec| {
                        let mut h = DefaultHasher::new();
                        r.to_string().hash(&mut h);
                        (h.finish(), rec)
                    }),
                    _ => None,
                };
            }
        }
        let prefix = format!("{}.", K::NAME);
        let id_of = |args: &Value| args["id"].as_u64().unwrap_or(0) as u32;
        for c in msgs.calls(&prefix) {
            match &c.name[prefix.len()..] {
                "load" => self.jobs.push_back(Job::Load { call: c.id, id: id_of(c.args) }),
                "save" => self.jobs.push_back(Job::Save { call: c.id, args: c.args.clone() }),
                "next_id" => {
                    db.ask_next_id::<K>();
                    self.next_id.push(c.id);
                }
                "add" => match K::to_new(c.args, self.loaded.as_deref()) {
                    Ok(new) => {
                        db.add::<K>(new);
                        self.add = Some(c.id);
                    }
                    Err(e) => out.reply(c.id, Err(e)),
                },
                "plan_delete" => {
                    db.plan_delete::<K>(id_of(c.args));
                    self.plan = Some(c.id);
                }
                "delete" => {
                    db.delete::<K>(id_of(c.args), c.args["fix"].as_bool().unwrap_or(false));
                    self.delete = Some(c.id);
                }
                other if K::ALSO.contains(&other) => {}
                other => out.reply(c.id, Err(format!("forge has no \"{}.{other}\"", K::NAME))),
            }
        }
    }

    /// The catalog, read when the editor opens and again whenever the history moves (an undo
    /// or redo may add or remove a record), and sent to the page whenever it changed.
    fn follow_catalog(&mut self, db: &mut Db, out: &mut WebOut) {
        if !self.open || !db.is_connected() {
            return;
        }
        if !self.asked_catalog || self.catalog_history != db.history_gen {
            self.asked_catalog = true;
            self.catalog_history = db.history_gen;
            db.ask_catalog::<K>();
        }
        let at = K::catalog_stamp(db);
        if self.sent_catalog != at {
            self.sent_catalog = at;
            out.push(&catalog_topic::<K>(), K::catalog_json(db));
        }
    }

    /// Reads and saves, one at a time: the first in the queue goes to the worker, and its
    /// answer (the record) goes to the page.
    fn run_jobs(&mut self, db: &mut Db, out: &mut WebOut, sh: &Shared) {
        loop {
            if !self.asked {
                match self.jobs.front() {
                    None => break,
                    Some(Job::Load { id, .. }) => db.load::<K>(*id),
                    Some(Job::Save { call, args }) => {
                        if let Err(e) = self.save(db, args, sh) {
                            out.reply(*call, Err(e));
                            self.jobs.pop_front();
                            continue;
                        }
                    }
                }
                self.asked = true;
            }
            let answers = db.answers::<K>();
            let Some(answer) = answers.loaded.take() else { break };
            let saved = answers.saved.take();
            // Another record's answer (asked before the page started again): not this read's.
            if let (Some(Job::Load { id, .. }), Ok(rec)) = (self.jobs.front(), &answer) {
                if K::id(rec) != *id {
                    continue;
                }
            }
            let record = answer.map(|rec| {
                let json = record_json::<K>(&rec);
                self.loaded = Some(rec);
                self.edit = None;
                json
            });
            self.asked = false;
            match self.jobs.pop_front() {
                Some(Job::Save { call, .. }) => out.reply(call, record.map(|r| json!({"saved": saved.unwrap_or(false), "record": r}))),
                Some(Job::Load { call, id }) => {
                    out.reply(call, record.clone());
                    // The same record asked for again meanwhile: this answer is theirs too.
                    while matches!(self.jobs.front(), Some(Job::Load { id: next, .. }) if *next == id) {
                        if let Some(Job::Load { call, .. }) = self.jobs.pop_front() {
                            out.reply(call, record.clone());
                        }
                    }
                }
                None => {}
            }
        }
    }

    /// Sends the page's edited copy of the loaded record to the worker to save.
    fn save(&self, db: &mut Db, args: &Value, sh: &Shared) -> Result<(), String> {
        let loaded = self.loaded.as_ref().ok_or("no record is loaded")?;
        if args["id"].as_u64() != Some(u64::from(K::id(loaded))) {
            return Err("that record isn't the one loaded".into());
        }
        let after = wire::to_record(&args["record"], K::record(loaded))?;
        let label = args["label"].as_str().ok_or("a save needs its history label")?.to_string();
        let with = K::to_save(loaded, &after, args, sh)?;
        db.save::<K>(loaded.clone(), after, with, label);
        Ok(())
    }

    /// The worker's other answers (a next id, an add, a delete plan, a delete), each to the
    /// call waiting for it.
    fn pass_answers(&mut self, db: &mut Db, out: &mut WebOut, sh: &Shared) {
        let answers = db.answers::<K>();
        if let Some(id) = answers.next_id {
            for call in self.next_id.drain(..) {
                out.reply(call, Ok(json!(id)));
            }
        }
        if let Some((call, added)) = waited(&mut self.add, &mut answers.added) {
            out.reply(call, added.map(|id| json!(id)));
        }
        if let Some((call, plan)) = waited(&mut self.plan, &mut answers.delete_plan) {
            out.reply(call, plan.map(|mut plan| {
                K::finish_plan(&mut plan, sh);
                plan_json(&plan)
            }));
        }
        if let Some((call, deleted)) = waited(&mut self.delete, &mut answers.deleted) {
            if deleted.is_ok() {
                self.loaded = None;
            }
            out.reply(call, deleted.map(|kept| json!({ "kept": kept })));
        }
    }

    /// The live model preview: the page's edited copy, else the record as loaded.
    fn show_preview(&mut self, db: &Db, preview: &mut WebPreview, sh: &Shared) {
        let (true, Some(loaded)) = (self.open, &self.loaded) else {
            return self.stop_preview(preview);
        };
        let (edit_sig, rec) = match &self.edit {
            Some((sig, rec)) => (*sig, rec),
            None => (u64::from(K::id(loaded)), K::record(loaded)),
        };
        let mut h = DefaultHasher::new();
        (edit_sig, self.look.to_string(), K::catalog_stamp(db), sh.tables.map(|t| t.gen)).hash(&mut h);
        let sig = h.finish();
        // What is shown: this record and the display the page picked (another one recenters).
        let mut h = DefaultHasher::new();
        (K::NAME, K::id(loaded), self.look.to_string()).hash(&mut h);
        let who = h.finish();
        if let Some(model) = K::preview(db, rec, &self.look, sig, sh) {
            preview.model = Some(Model { sig, who, model });
            self.previewing = true;
        }
    }
}

/// The answer a call waits for, once it is in: the call and the answer, each taken.
fn waited<T>(call: &mut Option<u64>, answer: &mut Option<T>) -> Option<(u64, T)> {
    let answer = call.and(answer.take())?;
    Some((call.take()?, answer))
}

fn catalog_topic<K: Kind>() -> String {
    format!("{}.catalog", K::NAME)
}

/// A record as the page reads it: `{id, record, …extra}`.
fn record_json<K: Kind>(rec: &K::Loaded) -> Value {
    let mut json = K::extra(rec);
    if !json.is_object() {
        json = json!({});
    }
    json["id"] = json!(K::id(rec));
    json["record"] = wire::record(K::record(rec));
    json
}
