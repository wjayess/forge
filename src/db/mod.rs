//! The VMaNGOS world database, on a worker thread so a slow or remote server never stalls a frame.
//!
//! forge connects with the server's own MySQL login (mangosd.conf's, unless forge.toml names
//! another) and edits the world database directly. Every edit goes through [`crate::changes::history`]:
//! it is written into the changes folder (the truth, a small text file per changed record) and
//! then into the game, and can be undone for as long as forge runs. On connect the game is
//! made to match the changes folder.
//!
//! # How it is put together
//!
//! Two objects, one on each thread:
//!
//! - [`Db`] is the app's (a Bevy resource). Each of its methods asks the worker for something
//!   and returns at once.
//! - [`Session`] is the worker's: the login, and what is kept between jobs. Each `Db` method
//!   runs the `Session` method of the same name on the worker's thread.
//!
//! What the worker found comes back as [`DbEvent`]s, which [`drain_events`] moves into `Db`'s
//! fields once a frame; whoever asked reads them there.
//!
//! # Where things are
//!
//! - this file: `Db`, `DbEvent`, the plugin;
//! - `worker.rs`: the thread, and the [`Inbox`] jobs reach it through;
//! - `session.rs`: `Session`, and logging in;
//! - `kind.rs` and `kinds/`: the records the editors edit (quests, creatures, gameobjects,
//!   items, displays), one shape for all of them ([`RecordKind`]);
//! - `spawn_rows.rs`: spawns and templates, as the world view shows them;
//! - `lookups.rs`: what the editors look up beside their records (lists, locks, loot chances);
//! - `after_change.rs`: undo, redo, the changes folder, and what must be read again after a
//!   change;
//! - `outside.rs`: rows changed outside forge, and VMaNGOS updates.
//!
//! # Adding to it
//!
//! Something new to ask the database: a method on `Session` that does it and sends a
//! `DbEvent`, a method on `Db` that runs it (`self.inbox.ask(move |s| s.it(…))`), and an arm
//! in `drain_events` that stores the answer. A call of the page's that only reads needs none
//! of that: [`Db::answer`] runs a `Session` method on the worker and its reply goes straight
//! back to the page. A new kind of record: see `kind.rs`.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use mysql::prelude::Queryable;
use mysql::Conn;

use crate::changes::applied::Applied;
use crate::startup::config::DatabaseConfig;
use crate::changes::content::RecordSummary;
use crate::records::delete::DeletePlan;
use crate::records::spawns::{self, SpawnKind};
use crate::changes::folder::{self, ChangesFolder};
use crate::changes::history::{q, Clash, EntrySummary, History, HistoryError};
use crate::records::record::Record;
use crate::changes::snapshot;

mod after_change;
mod kind;
mod kinds;
mod lookups;
mod outside;
mod session;
mod spawn_rows;
mod worker;

pub use kind::{Added, Deleted, RecordKind, Records, Saved};
pub use kinds::{Attachments, Condition, Creature, CreatureSave, Display, Enchant, Faction, GameObject, Item, ItemSet, NewDisplay, NewScript, Quest, QuestSave, Script, Spell, Suffix};
pub use outside::{OutsideState, UpdatesState};
pub use session::Session;
pub use spawn_rows::{Entrance, EquipItem, FoundSpawn, Spawn, SpawnCounts, SpawnHit, TemplateEntry};
pub use worker::Inbox;

use after_change::*;
use session::*;
use spawn_rows::*;

/// What the worker tells the app.
pub enum DbEvent {
    Connected {
        server: String,
        creature_templates: usize,
        gameobject_templates: usize,
        entrances: Vec<Entrance>,
        templates: Arc<Vec<TemplateEntry>>,
    },
    /// The connection failed, or was lost.
    Failed(String),
    /// A map's spawns ([`Db::load_spawns`]).
    Spawns { map: u32, generation: u64, spawns: Vec<Spawn> },
    /// A draft for [`Db::draft`] (guid 0), or why there is none.
    Draft(Result<Spawn, String>),
    /// The template list again (a template changed).
    Templates(Arc<Vec<TemplateEntry>>),
    /// An answer about one kind of record: it puts itself into that kind's [`kind::Answers`].
    Record(Box<dyn FnOnce(&mut Records) + Send>),
    /// A list an editor shows in place (its kind's key, the id asked for, the list).
    Attached(&'static str, u32, Result<Box<crate::records::lists::ListRecord>, String>),
    /// The names of shared lists.
    ListNames(Arc<HashMap<(String, u32), String>>),
    /// Every list of a kind.
    ListIndex(&'static str, Arc<Vec<crate::records::lists::ListSummary>>),
    /// `Lock.dbc` as the game has it (on connect, and after a change to forge's client tables).
    LockTable(Arc<crate::client::dbc_table::DbcTable>),
    /// Who uses a lock.
    LockUsers(u32, crate::records::Users),
    /// The reply to one of the page's calls ([`Db::answer`]).
    Answer(u64, Result<serde_json::Value, String>),
    ItemDrops(Vec<crate::records::quests::DropSource>),
    LootStats(Arc<crate::records::lists::loot_suggest::LootStats>),
    SpawnCounts(SpawnCounts),
    FoundSpawn(Result<FoundSpawn, String>),
    /// Find spawn's answer, under its number.
    SpawnsFound(u64, Result<Vec<SpawnHit>, String>),
    /// The creature display tables changed (a save, undo, redo, the changes folder read again):
    /// the world's displays are read again from the client.
    DisplaysChanged,
    /// The faction tables changed (a save, undo, redo, the changes folder read again): the
    /// world's reactions and the faction names are read again from the client.
    FactionsChanged,
    /// The item set table changed (a save, undo, redo, the changes folder read again): the set
    /// names and the item tooltip's sets are read again from the client.
    ItemSetsChanged,
    /// The random suffix table changed (a save, undo, redo, the changes folder read again):
    /// the suffixes' names are read again from the client.
    SuffixesChanged,
    /// The enchantment table changed (a save, undo, redo, the changes folder read again): the
    /// enchantments' names, and the suffixes' made of them, are read again from the client.
    EnchantsChanged,
    /// The spell table changed (a save, undo, redo, the changes folder read again): the
    /// spells' names and descriptions are read again from the client.
    SpellsChanged,
    /// This session's changes, newest first.
    History(Vec<EntrySummary>),
    /// The world changed: these spawns are gone, these are as given now (any map), or
    /// (`reload`) the map's spawns need reading again. `message` is for the user (empty: none).
    Changed {
        removed: Vec<(SpawnKind, u32)>,
        updated: Vec<Spawn>,
        reload: bool,
        message: String,
    },
    /// An undo or redo that was refused.
    Conflict(Conflict),
    /// A message for the user.
    Notice(String),
    /// The changes in the folder (newest first) and the rows waiting for a decision.
    Changes { files: Vec<RecordSummary>, clashes: Vec<Clash> },
    /// A sync, restore, settle, keep or discard finished.
    FolderDone,
    /// The rows changed outside forge, and the snapshot.
    Outside(OutsideState),
    /// The VMaNGOS updates not run yet.
    Updates(UpdatesState),
    /// The game was written to outside the history (a VMaNGOS update): a server started
    /// before it hasn't read it.
    Wrote,
}

/// An undo or redo that was refused because later changes touched the same rows or files.
#[derive(Clone, Debug)]
pub struct Conflict {
    pub redo: bool,
    pub id: u64,
    pub label: String,
    pub message: String,
    /// The later changes in the way, newest first.
    pub blockers: Vec<(u64, String)>,
}

/// The connection's state, for the UI.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum DbState {
    #[default]
    Disconnected,
    Connecting,
    Connected {
        server: String,
        creature_templates: usize,
        gameobject_templates: usize,
    },
    Failed(String),
}

/// A list read for an editor: its kind's key, its id, and the list or why it couldn't be read.
pub type AttachedRead = (&'static str, u32, Result<Box<crate::records::lists::ListRecord>, String>);

/// Something read from the database the first time it is wanted, and kept.
struct Once<T> {
    value: Option<Arc<T>>,
    asked: bool,
}

impl<T> Default for Once<T> {
    fn default() -> Self {
        Once { value: None, asked: false }
    }
}

impl<T> Once<T> {
    /// What was read (`None` until it comes); the first time, `ask` is run.
    fn get(&mut self, ask: impl FnOnce()) -> Option<Arc<T>> {
        if self.value.is_none() && !std::mem::replace(&mut self.asked, true) {
            ask();
        }
        self.value.clone()
    }
}

/// The app's end of the worker.
#[derive(Resource)]
pub struct Db {
    /// The way to the worker.
    inbox: Inbox,
    /// What the worker says, drained once a frame.
    events: Mutex<Receiver<DbEvent>>,
    pub state: DbState,
    /// Where the changes folder is, set when forge leaves its start menu.
    pub folder: Option<ChangesFolder>,

    // The world view.
    /// Every instance entrance, by map then name; empty until connected.
    pub entrances: Vec<Entrance>,
    /// Every creature and gameobject template, by name; empty until connected.
    pub templates: Arc<Vec<TemplateEntry>>,
    /// The answer to the last [`Db::draft`], taken by [`crate::world::spawn_edit`].
    pub draft: Option<Result<Spawn, String>>,
    /// Spawns per template, once asked for ([`Db::ask_spawn_counts`]).
    pub spawn_counts: Option<SpawnCounts>,
    /// The answer to the last [`Db::find_spawn`], taken by whoever asked.
    pub found_spawn: Option<Result<FoundSpawn, String>>,
    /// The answer to the last [`Db::search_spawns`] (its number).
    pub spawns_found: Option<(u64, Result<Vec<SpawnHit>, String>)>,
    /// Counts changes to the display tables ([`DbEvent::DisplaysChanged`]).
    pub displays_gen: u64,
    /// Counts changes to the faction tables ([`DbEvent::FactionsChanged`]).
    pub factions_gen: u64,
    /// Counts changes to the item set table ([`DbEvent::ItemSetsChanged`]).
    pub item_sets_gen: u64,
    /// Counts changes to the random suffix table ([`DbEvent::SuffixesChanged`]).
    pub suffixes_gen: u64,
    /// Counts changes to the enchantment table ([`DbEvent::EnchantsChanged`]).
    pub enchants_gen: u64,
    /// Counts changes to the spell table ([`DbEvent::SpellsChanged`]).
    pub spells_gen: u64,

    // The editors.
    /// What the worker last said about each kind of record ([`Db::answers`]).
    records: Records,
    /// Lists the editors asked for ([`Db::load_attached`]), as they come.
    pub attached: Vec<AttachedRead>,
    /// Every list of a kind, once a list box asked (cleared when the history changes).
    list_index: HashMap<&'static str, Arc<Vec<crate::records::lists::ListSummary>>>,
    list_index_asked: HashSet<&'static str>,
    /// The names of shared lists, by (kind key, id) ([`Db::list_names`]).
    list_names: Once<HashMap<(String, u32), String>>,
    /// `Lock.dbc` as the game has it, for the lock boxes; `lock_gen` counts each new one.
    pub lock_table: Option<Arc<crate::client::dbc_table::DbcTable>>,
    pub lock_gen: u64,
    /// Who uses each lock asked for (cleared when the history moves).
    lock_users: HashMap<u32, crate::records::Users>,
    lock_users_asked: HashSet<u32>,
    /// Blizzard's usual loot chances ([`Db::loot_stats`]).
    loot_stats: Once<crate::records::lists::loot_suggest::LootStats>,
    /// The answer to the last [`Db::ask_item_drops`].
    pub item_drops: Option<Vec<crate::records::quests::DropSource>>,
    /// Replies to the page's calls ([`Db::answer`]), as they come: (call, reply), sent on by
    /// [`crate::web`].
    pub answers: Vec<(u64, Result<serde_json::Value, String>)>,

    // Changes.
    /// This session's changes, newest first (what Undo and Redo take).
    pub history: Vec<EntrySummary>,
    /// Counts history changes (each may have changed what an editor shows).
    pub history_gen: u64,
    /// Counts the changes forge made to the game (a server started before the last one hasn't
    /// read them all).
    pub edits: u64,
    /// An undo or redo waiting for the user's decision.
    pub conflict: Option<Conflict>,
    /// The changes in the folder, newest first.
    pub changes: Arc<Vec<RecordSummary>>,
    /// Rows forge changed that were changed outside forge too, waiting for a decision.
    pub clashes: Arc<Vec<Clash>>,
    /// Rows changed outside forge, and the snapshot.
    pub outside: Arc<OutsideState>,
    /// The VMaNGOS updates not run yet.
    pub updates: Arc<UpdatesState>,
    /// A sync, restore, settle, keep or discard is running.
    pub folder_busy: bool,
    /// Messages for the user, taken by the UI.
    pub notices: Vec<String>,
}

/// Connecting, and the world view. (The editors' records: `kind.rs`.)
impl Db {
    fn new(inbox: Inbox, events: Receiver<DbEvent>) -> Self {
        Db {
            inbox,
            events: Mutex::new(events),
            state: DbState::Disconnected,
            folder: None,
            entrances: Vec::new(),
            templates: Arc::default(),
            draft: None,
            spawn_counts: None,
            found_spawn: None,
            spawns_found: None,
            displays_gen: 0,
            factions_gen: 0,
            item_sets_gen: 0,
            suffixes_gen: 0,
            enchants_gen: 0,
            spells_gen: 0,
            records: kinds::all(),
            attached: Vec::new(),
            list_index: HashMap::new(),
            list_index_asked: HashSet::new(),
            list_names: Once::default(),
            lock_table: None,
            lock_gen: 0,
            lock_users: HashMap::new(),
            lock_users_asked: HashSet::new(),
            loot_stats: Once::default(),
            item_drops: None,
            answers: Vec::new(),
            history: Vec::new(),
            history_gen: 0,
            edits: 0,
            conflict: None,
            changes: Arc::default(),
            clashes: Arc::default(),
            outside: Arc::default(),
            updates: Arc::default(),
            folder_busy: false,
            notices: Vec::new(),
        }
    }

    pub fn connect(&mut self, cfg: DatabaseConfig) {
        let Some(folder) = self.folder.clone() else {
            self.state = DbState::Failed("the changes folder isn't known yet".into());
            return;
        };
        self.state = DbState::Connecting;
        self.inbox.connect(cfg, folder);
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.state, DbState::Connected { .. })
    }

    /// Read a map's spawns (they come as a [`SpawnsLoaded`] message, under `generation`).
    pub fn load_spawns(&self, map: u32, generation: u64) {
        self.inbox.load_spawns(map, generation);
    }

    /// Delete spawns (and everything hanging off them) as one change called `label`.
    pub fn delete_spawns(&self, kind: SpawnKind, guids: Vec<u32>, label: String) {
        self.inbox.ask(move |s| s.delete_spawns(kind, &guids, &label));
    }

    /// Move or turn a spawn (with `with_path`, a creature's waypoints too).
    pub fn move_spawn(&self, kind: SpawnKind, guid: u32, to: spawns::Placement, with_path: bool, label: String) {
        self.inbox.ask(move |s| s.move_spawn(kind, guid, &to, with_path, &label));
    }

    /// Build a not-yet-saved spawn of this template, to show while it is placed (the answer:
    /// [`Db::draft`]).
    pub fn draft(&mut self, kind: SpawnKind, entry: u32) {
        self.draft = None;
        self.inbox.ask(move |s| s.draft_spawn(kind, entry));
    }

    /// Add a spawn of this template.
    pub fn add_spawn(&self, kind: SpawnKind, entry: u32, map: u32, at: spawns::Placement) {
        self.inbox.ask(move |s| s.add_spawn(kind, entry, map, &at));
    }

    /// Count the spawns of every template (the answer: [`Db::spawn_counts`]).
    pub fn ask_spawn_counts(&self) {
        self.inbox.ask(|s| s.spawn_counts());
    }

    /// Find the spawn of this template to go to (the answer: [`Db::found_spawn`]).
    pub fn find_spawn(&mut self, kind: SpawnKind, entry: u32, map: u32, pos: [f32; 3]) {
        self.found_spawn = None;
        self.inbox.ask(move |s| s.find_spawn(kind, entry, map, pos));
    }

    /// Every spawn, on every map, of these templates or with this guid or entry (the answer:
    /// [`Db::spawns_found`], under `seq`).
    pub fn search_spawns(&mut self, seq: u64, creatures: Vec<u32>, objects: Vec<u32>, number: Option<u32>) {
        self.inbox.ask(move |s| s.search_spawns(seq, &creatures, &objects, number));
    }
}

/// What the editors look up beside their records.
impl Db {
    /// Read a list an editor shows in place (it comes in [`Db::attached`]).
    pub fn load_attached(&mut self, kind: &'static str, id: u32) {
        self.inbox.ask(move |s| s.load_attached(kind, id));
    }

    /// Every list of a kind, asked for the first time it's wanted (`None` until it comes).
    pub fn list_index(&mut self, kind: &'static str) -> Option<Arc<Vec<crate::records::lists::ListSummary>>> {
        if !self.list_index.contains_key(kind) && self.list_index_asked.insert(kind) {
            self.inbox.ask(move |s| s.list_index(kind));
        }
        self.list_index.get(kind).cloned()
    }

    /// The names of shared lists, asked for the first time they're wanted (empty until they
    /// come).
    pub fn list_names(&mut self) -> Arc<HashMap<(String, u32), String>> {
        let inbox = &self.inbox;
        self.list_names.get(|| inbox.ask(|s| s.send_list_names())).unwrap_or_default()
    }

    /// Whether the names of shared lists have come (after [`Db::list_names`] asked).
    pub fn list_names_ready(&self) -> bool {
        self.list_names.value.is_some()
    }

    /// Name a shared list (empty: no name); the names are sent again.
    pub fn set_list_name(&mut self, kind: &'static str, id: u32, name: String) {
        self.inbox.ask(move |s| s.set_list_name(kind, id, &name));
    }

    /// Who uses a lock, once read (asked the first time).
    pub fn lock_users(&mut self, id: u32) -> Option<crate::records::Users> {
        if let Some(users) = self.lock_users.get(&id) {
            return Some(users.clone());
        }
        if self.is_connected() && self.lock_users_asked.insert(id) {
            self.inbox.ask(move |s| s.lock_users(id));
        }
        None
    }

    /// Blizzard's usual loot chances, asked for the first time they're wanted (`None` until
    /// they come).
    pub fn loot_stats(&mut self) -> Option<Arc<crate::records::lists::loot_suggest::LootStats>> {
        if !self.is_connected() {
            return self.loot_stats.value.clone();
        }
        let inbox = &self.inbox;
        self.loot_stats.get(|| inbox.ask(|s| s.loot_stats()))
    }

    /// Answer the page's call `call` on the worker: `job` reads what it needs and gives the
    /// reply ([`Db::answers`]). Not connected: it is refused at once.
    pub fn answer(&mut self, call: u64, job: impl FnOnce(&mut Session) -> Result<serde_json::Value, String> + Send + 'static) {
        if !self.is_connected() {
            self.answers.push((call, Err("Not connected to the database".into())));
            return;
        }
        self.inbox.ask(move |s| {
            let reply = job(s);
            s.send(DbEvent::Answer(call, reply));
        });
    }

    /// Read where these items drop (the answer: [`Db::item_drops`]).
    pub fn ask_item_drops(&mut self, items: Vec<u32>) {
        self.item_drops = None;
        self.inbox.ask(move |s| s.item_drops(&items));
    }
}

/// Undo, redo, the changes folder, rows changed outside forge.
impl Db {
    /// Undo these changes, in this order.
    pub fn undo(&self, ids: Vec<u64>) {
        self.inbox.ask(move |s| s.turn(&ids, false));
    }

    /// Redo these changes, in this order.
    pub fn redo(&self, ids: Vec<u64>) {
        self.inbox.ask(move |s| s.turn(&ids, true));
    }

    pub fn undo_latest(&self) {
        self.inbox.ask(|s| s.turn_latest(false));
    }

    pub fn redo_latest(&self) {
        self.inbox.ask(|s| s.turn_latest(true));
    }

    /// A job on the changes folder: [`Db::folder_busy`] until its [`DbEvent::FolderDone`].
    fn folder_job(&mut self, job: impl FnOnce(&mut Session) + Send + 'static) {
        self.folder_busy = true;
        self.inbox.ask(job);
    }

    /// Read the changes folder again and make the game match it.
    pub fn sync(&mut self) {
        self.folder_job(|s| s.sync());
    }

    /// Take back changes of the changes folder (their ids), as one change called `label`.
    pub fn restore(&mut self, ids: Vec<String>, label: String) {
        self.folder_job(move |s| s.restore(ids, &label));
    }

    /// Settle a row forge changed that was changed outside forge too: `mine` = what the
    /// changes folder says, else what's there.
    pub fn settle(&mut self, token: String, mine: bool) {
        self.folder_job(move |s| s.settle(&token, mine));
    }

    /// Keep a row changed outside forge: it becomes one of forge's changes.
    pub fn keep_outside(&mut self, token: String) {
        self.folder_job(move |s| s.keep_outside(&token));
    }

    /// Discard a row changed outside forge: it is written back to what the snapshot has.
    pub fn discard_outside(&mut self, token: String) {
        self.folder_job(move |s| s.discard_outside(&token));
    }

    /// Look for rows changed outside forge.
    pub fn check_outside(&self) {
        self.inbox.ask(|s| s.scan(false, true));
    }

    /// Take a new snapshot: everything changed outside forge is accepted as it is.
    pub fn new_snapshot(&self) {
        self.inbox.ask(|s| s.scan(true, true));
    }

    /// List the VMaNGOS updates not run yet, every database's (`None`: no folder was found).
    pub fn list_updates(&self, updates: Option<crate::changes::updates::Updates>) {
        self.inbox.ask(move |s| s.updates_in(updates));
    }

    /// Run the VMaNGOS updates not run yet, every database's, then take a new snapshot.
    pub fn import_updates(&self, updates: crate::changes::updates::Updates) {
        self.inbox.ask(move |s| s.import(updates));
    }
}

/// A map's spawns, read ([`Db::load_spawns`]).
#[derive(Message)]
pub struct SpawnsLoaded {
    pub map: u32,
    pub generation: u64,
    pub spawns: Vec<Spawn>,
}

/// Fired when a connection comes up, so the current map's spawns are (re)requested.
#[derive(Message)]
pub struct DbConnected;

/// The world changed under the viewer: drop these spawns, take these as they are now (any
/// map: one that left the viewed map goes), or read the map's again.
#[derive(Message)]
pub struct SpawnsEdited {
    pub removed: Vec<(SpawnKind, u32)>,
    pub updated: Vec<Spawn>,
    pub reload: bool,
}

pub struct DbPlugin;

impl Plugin for DbPlugin {
    fn build(&self, app: &mut App) {
        let (inbox, events) = worker::Worker::start();
        app.insert_resource(Db::new(inbox, events))
            .add_message::<SpawnsLoaded>()
            .add_message::<DbConnected>()
            .add_message::<SpawnsEdited>()
            .add_systems(PreUpdate, drain_events);
    }
}

/// Moves what the worker said since the last frame into [`Db`].
fn drain_events(
    mut db: ResMut<Db>,
    mut loaded: MessageWriter<SpawnsLoaded>,
    mut connected: MessageWriter<DbConnected>,
    mut edited: MessageWriter<SpawnsEdited>,
) {
    let events: Vec<DbEvent> = {
        let rx = db.events.lock().unwrap_or_else(|p| p.into_inner());
        rx.try_iter().collect()
    };
    for event in events {
        match event {
            DbEvent::Connected { server, creature_templates, gameobject_templates, entrances, templates } => {
                db.entrances = entrances;
                db.templates = templates;
                info!("forge: database connected ({server}; {creature_templates} creature and {gameobject_templates} gameobject templates)");
                db.state = DbState::Connected { server, creature_templates, gameobject_templates };
                connected.write(DbConnected);
            }
            DbEvent::Failed(e) => {
                warn!("forge: database: {e}");
                db.state = DbState::Failed(e);
            }
            DbEvent::Spawns { map, generation, spawns } => {
                loaded.write(SpawnsLoaded { map, generation, spawns });
            }
            DbEvent::Draft(draft) => db.draft = Some(draft),
            DbEvent::Templates(templates) => db.templates = templates,
            DbEvent::Record(put) => put(&mut db.records),
            DbEvent::Attached(kind, id, list) => db.attached.push((kind, id, list)),
            DbEvent::ListNames(names) => db.list_names.value = Some(names),
            DbEvent::ListIndex(kind, lists) => {
                db.list_index.insert(kind, lists);
            }
            DbEvent::LockTable(table) => {
                db.lock_table = Some(table);
                db.lock_gen += 1;
            }
            DbEvent::LockUsers(id, users) => {
                db.lock_users.insert(id, users);
            }
            DbEvent::Answer(call, reply) => db.answers.push((call, reply)),
            DbEvent::ItemDrops(drops) => db.item_drops = Some(drops),
            DbEvent::LootStats(stats) => db.loot_stats.value = Some(stats),
            DbEvent::SpawnCounts(counts) => db.spawn_counts = Some(counts),
            DbEvent::FoundSpawn(found) => db.found_spawn = Some(found),
            DbEvent::SpawnsFound(seq, found) => db.spawns_found = Some((seq, found)),
            DbEvent::DisplaysChanged => db.displays_gen += 1,
            DbEvent::FactionsChanged => db.factions_gen += 1,
            DbEvent::ItemSetsChanged => db.item_sets_gen += 1,
            DbEvent::SuffixesChanged => db.suffixes_gen += 1,
            DbEvent::EnchantsChanged => db.enchants_gen += 1,
            DbEvent::SpellsChanged => db.spells_gen += 1,
            DbEvent::History(list) => {
                // Something was made, undone or made again since the list was last sent.
                let stands = |l: &[EntrySummary]| l.iter().map(|e| (e.id, e.applied)).collect::<Vec<_>>();
                if stands(&list) != stands(&db.history) {
                    db.edits += 1;
                }
                db.history = list;
                // Any change may have touched a list or a lock's users: they are read again
                // when next wanted.
                db.list_index.clear();
                db.list_index_asked.clear();
                db.lock_users.clear();
                db.lock_users_asked.clear();
                db.history_gen += 1;
            }
            DbEvent::Changed { removed, updated, reload, message } => {
                if !message.is_empty() {
                    info!("forge: {message}");
                    db.notices.push(message);
                }
                edited.write(SpawnsEdited { removed, updated, reload });
            }
            DbEvent::Conflict(conflict) => db.conflict = Some(conflict),
            DbEvent::Notice(text) => {
                info!("forge: {text}");
                db.notices.push(text);
            }
            DbEvent::Changes { files, clashes } => {
                db.changes = Arc::new(files);
                db.clashes = Arc::new(clashes);
            }
            DbEvent::FolderDone => db.folder_busy = false,
            DbEvent::Outside(state) => db.outside = Arc::new(state),
            DbEvent::Updates(state) => db.updates = Arc::new(state),
            DbEvent::Wrote => db.edits += 1,
        }
    }
}
