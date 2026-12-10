//! One shape for every kind of record the editors edit: a quest, a creature, a gameobject,
//! an item, a creature display.
//!
//! A kind is a type with `impl RecordKind` (one file each, in `kinds/`): how the worker lists,
//! reads, saves, makes and deletes its records. Everything else is written once, here:
//!
//! - the app's side, on [`Db`]: `ask_catalog`, `load`, `save`, `ask_next_id`, `add`,
//!   `plan_delete`, `delete`, each for any kind (`db.load::<Quest>(176)`);
//! - where the answers land: one [`Answers`] per kind, read with `db.answers::<Quest>()`;
//! - the worker's side, on [`Session`]: what each of those calls does, in what order, and
//!   what it sends back.
//!
//! A new kind of record: a type with `impl RecordKind`, and a line in `kinds::all`. The page's
//! side of it is `crate::web::editor::Kind`.

use std::any::{Any, TypeId};

use super::*;
use crate::records::delete::DeletePlan;
use crate::changes::history::Item;

/// One kind of record the editors edit, as the worker handles it. Every function runs on the
/// worker's thread with its [`Session`].
pub trait RecordKind: Sized + Send + Sync + 'static {
    /// What one is called, in messages and in the page's calls: "quest".
    const NAME: &'static str;
    /// What several are called: "quests".
    const PLURAL: &'static str;
    /// What one is called where a person reads it, when that isn't [`Self::NAME`]: "item set".
    const NOUN: &'static str = Self::NAME;
    /// A record as read: its rows, and what its editor shows beside them.
    type Loaded: Send + Sync + 'static;
    /// Every record of the kind: the editor's list, and the names other editors look up.
    type Catalog: Default + Send + Sync + 'static;
    /// What a save carries besides the record's rows (its lists, its lock…).
    type Save: Send + 'static;
    /// What the ✚ New … wizard asks for.
    type New: Send + 'static;

    fn id(loaded: &Self::Loaded) -> u32;
    /// The rows the editor edits.
    fn record(loaded: &Self::Loaded) -> &Record;

    fn catalog(s: &mut Session) -> Result<Self::Catalog, HistoryError>;
    fn load(s: &mut Session, id: u32) -> Result<Self::Loaded, HistoryError>;

    /// Write `after` over `before` as one change called `label`.
    fn save(s: &mut Session, before: &Self::Loaded, after: &Record, with: &Self::Save, label: &str) -> Result<Saved, HistoryError>;
    /// What the world view must follow after a save, and what the user is told. (The kind's
    /// catalog is sent again after every save, add and delete: that is written once.)
    fn after_save(s: &mut Session, saved: &Saved, with: &Self::Save, label: &str);

    /// The id the next new record gets.
    fn next_id(s: &mut Session) -> Result<u32, HistoryError>;
    /// Make a new record as one change. Its id is picked now (the wizard's may be taken).
    fn add(s: &mut Session, new: &mut Self::New) -> Result<Added, HistoryError>;
    /// What the world must follow after an add, and what the user is told.
    fn after_add(s: &mut Session, added: &Added, new: &Self::New);

    /// What deleting record `id` would do. Kinds that can't be deleted leave these three be.
    fn plan_delete(_s: &mut Session, _id: u32) -> Result<DeletePlan, HistoryError> {
        Err(cant_delete::<Self>())
    }
    /// Delete it as one change (the plan read again now); with `fix`, what the red Confirm
    /// takes away too.
    fn delete(_s: &mut Session, _id: u32, _fix: bool) -> Result<Deleted, HistoryError> {
        Err(cant_delete::<Self>())
    }
    /// What the world must follow after a delete, and what the user is told.
    fn after_delete(_s: &mut Session, _id: u32, _deleted: &Deleted) {}
}

fn cant_delete<K: RecordKind>() -> HistoryError {
    HistoryError::Other(format!("a {} can't be deleted here", K::NOUN))
}

/// What a save did.
pub struct Saved {
    /// How many rows it changed (0: nothing was different).
    pub rows: usize,
    /// The record to read again (a copy saved under a new id is that one).
    pub id: u32,
}

impl Saved {
    /// What the user is told.
    pub fn message(&self, label: &str) -> String {
        match self.rows {
            0 => format!("{label}: nothing changed."),
            n => format!("{label} ({n} rows)."),
        }
    }
}

/// What an add made.
pub struct Added {
    pub id: u32,
    /// The change's name: "Add quest Hogger (176)".
    pub label: String,
}

/// What a delete did.
pub struct Deleted {
    /// The change's name: "Delete creature Hogger (448)".
    pub label: String,
    /// Lists kept because something else uses them, each as a sentence.
    pub kept: Vec<String>,
    /// The spawns that went with it, to drop from the view.
    pub spawns: Vec<(SpawnKind, u32)>,
    /// Quests went with it (it was their only objective).
    pub quests: bool,
}

impl Deleted {
    /// A delete done by `plan`, recorded as `label`.
    pub(super) fn by(plan: &DeletePlan, label: String) -> Self {
        Deleted { label, kept: plan.kept(), spawns: spawns_taken(plan), quests: !plan.quests.is_empty() }
    }
}

/// The spawns a delete took (`also`'s spawn rows).
fn spawns_taken(plan: &DeletePlan) -> Vec<(SpawnKind, u32)> {
    plan.also
        .iter()
        .filter_map(|it| {
            let kind = SpawnKind::of_table(&it.table)?;
            let guid = crate::records::delete::int(crate::records::delete::cell(it.before.as_ref()?, "guid"));
            Some((kind, guid as u32))
        })
        .collect()
}

/// What the worker last said about one kind of record. Each answer waits here until whoever
/// asked takes it (`.take()`); the catalog stays.
pub struct Answers<K: RecordKind> {
    /// Every record of the kind; empty until first asked for.
    pub catalog: Arc<K::Catalog>,
    /// The last record read (also the record as it is after a save).
    pub loaded: Option<Result<Arc<K::Loaded>, String>>,
    /// Whether the last save was written (it comes just before the record read again).
    pub saved: Option<bool>,
    pub next_id: Option<u32>,
    /// The new record's id.
    pub added: Option<Result<u32, String>>,
    pub delete_plan: Option<Result<Box<DeletePlan>, String>>,
    /// What the delete kept because others use it.
    pub deleted: Option<Result<Vec<String>, String>>,
}

impl<K: RecordKind> Default for Answers<K> {
    fn default() -> Self {
        Answers { catalog: Arc::default(), loaded: None, saved: None, next_id: None, added: None, delete_plan: None, deleted: None }
    }
}

/// Every kind's [`Answers`], found by the kind's type.
#[derive(Default)]
pub struct Records(HashMap<TypeId, Box<dyn Any + Send + Sync>>);

impl Records {
    /// With a place for kind `K`'s answers (`kinds::all` lists every kind).
    pub(super) fn with<K: RecordKind>(mut self) -> Self {
        self.0.insert(TypeId::of::<K>(), Box::new(Answers::<K>::default()));
        self
    }

    fn of<K: RecordKind>(&self) -> &Answers<K> {
        self.0.get(&TypeId::of::<K>()).and_then(|a| a.downcast_ref()).unwrap_or_else(|| unlisted::<K>())
    }

    fn of_mut<K: RecordKind>(&mut self) -> &mut Answers<K> {
        self.0.get_mut(&TypeId::of::<K>()).and_then(|a| a.downcast_mut()).unwrap_or_else(|| unlisted::<K>())
    }
}

fn unlisted<K: RecordKind>() -> ! {
    panic!("the {} kind isn't listed in db/kinds.rs `all`", K::NAME)
}

/// The app's side: the same calls for every kind of record.
impl Db {
    /// What the worker last said about kind `K`.
    pub fn answers<K: RecordKind>(&mut self) -> &mut Answers<K> {
        self.records.of_mut::<K>()
    }

    /// Every record of kind `K`, as last read (empty until [`Db::ask_catalog`]'s answer).
    pub fn catalog<K: RecordKind>(&self) -> Arc<K::Catalog> {
        self.records.of::<K>().catalog.clone()
    }

    /// Read every record of kind `K` (again).
    pub fn ask_catalog<K: RecordKind>(&self) {
        self.inbox.ask(|s| s.send_catalog::<K>());
    }

    /// Read record `id` (the answer: [`Answers::loaded`]).
    pub fn load<K: RecordKind>(&mut self, id: u32) {
        self.answers::<K>().loaded = None;
        self.inbox.ask(move |s| s.load_record::<K>(id));
    }

    /// Save `after` over `before` as one change called `label` (the answers:
    /// [`Answers::saved`], then the record as it now is in [`Answers::loaded`]).
    pub fn save<K: RecordKind>(&mut self, before: Arc<K::Loaded>, after: Record, with: K::Save, label: String) {
        // Nothing left over from before may pass for this save's answer.
        let answers = self.answers::<K>();
        (answers.saved, answers.loaded) = (None, None);
        self.inbox.ask(move |s| s.save_record::<K>(&before, &after, &with, &label));
    }

    /// Read the id the next new record gets (the answer: [`Answers::next_id`]).
    pub fn ask_next_id<K: RecordKind>(&mut self) {
        self.answers::<K>().next_id = None;
        self.inbox.ask(|s| s.next_record_id::<K>());
    }

    /// Make a new record (the answer: [`Answers::added`]).
    pub fn add<K: RecordKind>(&mut self, new: K::New) {
        self.answers::<K>().added = None;
        let mut new = Box::new(new);
        self.inbox.ask(move |s| s.add_record::<K>(&mut new));
    }

    /// Read what deleting record `id` would do (the answer: [`Answers::delete_plan`]).
    pub fn plan_delete<K: RecordKind>(&mut self, id: u32) {
        self.answers::<K>().delete_plan = None;
        self.inbox.ask(move |s| s.plan_record_delete::<K>(id));
    }

    /// Delete record `id` (the answer: [`Answers::deleted`]).
    pub fn delete<K: RecordKind>(&mut self, id: u32, fix: bool) {
        self.answers::<K>().deleted = None;
        self.inbox.ask(move |s| s.delete_record::<K>(id, fix));
    }
}

/// The worker's side: what each of those calls does.
impl Session {
    /// Hands the app an answer about kind `K`: `put` runs on the app's thread with the
    /// kind's [`Answers`].
    fn answer<K: RecordKind>(&self, put: impl FnOnce(&mut Answers<K>) + Send + 'static) {
        self.send(DbEvent::Record(Box::new(move |records| put(records.of_mut::<K>()))));
    }

    /// Every record of kind `K`, to the app.
    pub(super) fn send_catalog<K: RecordKind>(&mut self) {
        match K::catalog(self) {
            Ok(catalog) => self.answer::<K>(move |a| a.catalog = Arc::new(catalog)),
            Err(e) => self.notice(format!("Reading the {}: {e}", K::PLURAL)),
        }
    }

    fn load_record<K: RecordKind>(&mut self, id: u32) {
        let loaded = K::load(self, id).map(Arc::new).map_err(|e| e.to_string());
        self.answer::<K>(move |a| a.loaded = Some(loaded));
    }

    fn save_record<K: RecordKind>(&mut self, before: &K::Loaded, after: &Record, with: &K::Save, label: &str) {
        let said = K::save(self, before, after, with, label);
        let ok = said.is_ok();
        self.answer::<K>(move |a| a.saved = Some(ok));
        // Read it again: the editor shows what the game has now (or, after a failed save,
        // keeps its edits).
        self.load_record::<K>(said.as_ref().map_or(K::id(before), |saved| saved.id));
        match said {
            Ok(saved) => {
                K::after_save(self, &saved, with, label);
                self.send_catalog::<K>();
            }
            Err(e) => self.notice(format!("{label}: not saved. {e}")),
        }
        self.send_history();
    }

    /// Writes a save's rows as one change; says how many there were (0: nothing to write).
    pub(super) fn record_save<K: RecordKind>(&mut self, label: &str, items: &[Item]) -> Result<usize, HistoryError> {
        if items.is_empty() {
            return Ok(0);
        }
        self.history.record(&mut self.conn, label, items).map_err(|e| match e {
            HistoryError::Other(m) if m.contains("changed while") => HistoryError::Other(format!(
                "the {} changed since it was opened (an undo or redo?). Revert to read it again.",
                K::NOUN
            )),
            e => e,
        })?;
        Ok(items.len())
    }

    fn next_record_id<K: RecordKind>(&mut self) {
        match K::next_id(self) {
            Ok(id) => self.answer::<K>(move |a| a.next_id = Some(id)),
            Err(e) => self.notice(format!("Next {} id: {e}", K::NOUN)),
        }
    }

    fn add_record<K: RecordKind>(&mut self, new: &mut K::New) {
        let said = K::add(self, new);
        let id = said.as_ref().map(|added| added.id).map_err(|e| e.to_string());
        self.answer::<K>(move |a| a.added = Some(id));
        if let Ok(added) = said {
            K::after_add(self, &added, new);
            self.send_catalog::<K>();
        }
        self.send_history();
    }

    fn plan_record_delete<K: RecordKind>(&mut self, id: u32) {
        let plan = K::plan_delete(self, id).map(Box::new).map_err(|e| e.to_string());
        self.answer::<K>(move |a| a.delete_plan = Some(plan));
    }

    fn delete_record<K: RecordKind>(&mut self, id: u32, fix: bool) {
        let said = K::delete(self, id, fix);
        let kept = said.as_ref().map(|deleted| deleted.kept.clone()).map_err(|e| e.to_string());
        self.answer::<K>(move |a| a.deleted = Some(kept));
        if let Ok(deleted) = said {
            K::after_delete(self, id, &deleted);
            self.send_catalog::<K>();
            // The quests that went with it leave the names other editors look up.
            if deleted.quests {
                self.send_catalog::<Quest>();
            }
        }
        self.send_history();
    }
}
