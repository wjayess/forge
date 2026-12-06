//! The VMaNGOS world database, on a worker thread so a slow or remote server never stalls a frame.
//!
//! The app sends [`DbCommand`]s and drains [`DbEvent`]s once a frame. On connect the worker reads
//! the creature and gameobject templates once (the newest row per entry at or below the configured
//! patch, as mangosd picks them); a map's spawns are read whenever the viewer enters that map,
//! filtered to the patch the same way (`patch_min <= patch <= patch_max`).
//!
//! forge connects with its own MySQL login (`[sandbox] db_user`), which can only write to
//! `forge_*` databases. With the sandbox built ([`crate::sandbox`]) it reads and edits the cloned
//! `forge_world`; before that it shows the real world database, read only. Every edit goes
//! through the history ([`crate::history`]), so it can be undone.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use mysql::prelude::Queryable;
use mysql::Conn;

use crate::config::DatabaseConfig;
use crate::edits;
use crate::history::{q, EntrySummary, History, HistoryError};
use crate::publish::PendingInfo;
use crate::quests::{QuestRecord, QuestSummary};
use crate::record::Record;
use crate::sandbox::{self, Progress, SandboxSetup};

/// What a spawn is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpawnKind {
    Creature,
    GameObject,
}

/// One row of `creature` or `gameobject`, joined to its template's display fields.
#[derive(Clone, Debug)]
pub struct Spawn {
    pub kind: SpawnKind,
    pub guid: u32,
    pub entry: u32,
    pub map: u32,
    /// WoW world coordinates.
    pub pos: [f32; 3],
    pub orientation: f32,
    pub name: String,
    /// Creature subname (`<Innkeeper>`); gameobjects have none.
    pub subname: String,
    /// Creature level range; gameobjects carry (0, 0).
    pub level: (u32, u32),
    /// `display_id1` for creatures, `displayId` for gameobjects.
    pub display_id: u32,
    /// Creature `rank` (0 normal … 3 boss) or gameobject `type`.
    pub type_or_rank: u32,
    /// Read for the coming creature / gameobject editors (the info card no longer shows them).
    #[allow(dead_code)]
    pub respawn_secs: u32,
    /// Creature `wander_distance`; gameobjects 0.
    #[allow(dead_code)]
    pub wander: f32,
    /// The template's size: creature `display_scale1` (0 = the DBC's scale, as vmangos falls
    /// back), gameobject `size`.
    pub scale: f32,
    /// A gameobject's `rotation0..3` quaternion (x, y, z, w) in WoW space; creatures `None`.
    pub rotation: Option<[f32; 4]>,
    /// A creature's held items: main hand, off hand, ranged (`creature_equip_template`).
    pub equip: [EquipItem; 3],
    /// The `CreatureDisplayInfo` id a creature rides, 0 for none.
    pub mount_display: u32,
    /// `UNIT_STAND_STATE`: 0 stand, 1 sit, 3 sleep, 8 kneel, … (`creature_addon`).
    pub stand_state: u8,
    /// `SHEATH_STATE`: 0 unarmed (sheathed), 1 melee drawn, 2 ranged drawn. vmangos' default
    /// without an addon row is 1.
    pub sheath_state: u8,
    /// The template's `FactionTemplate.dbc` id, which colours its ring and name; 0 for none.
    pub faction: u32,
    /// Lowercased name, for search.
    pub name_lc: String,
}

/// A template, as the Add spawn picker lists it.
#[derive(Clone, Debug)]
pub struct TemplateEntry {
    pub kind: SpawnKind,
    pub entry: u32,
    pub name: String,
    /// Creature subname, or empty.
    pub subname: String,
    /// "Level 10–12" or the gameobject's type number.
    pub level: (u32, u32),
    pub go_type: u32,
    /// A creature's `npc_flags` (as loaded at connect).
    pub npc_flags: u32,
    /// Lowercased name, for search.
    pub name_lc: String,
}

/// One held item: what it looks like and how it hangs.
#[derive(Clone, Copy, Debug, Default)]
pub struct EquipItem {
    /// `ItemDisplayInfo` id, 0 for an empty slot.
    pub display: u32,
    /// The item's entry (for the coming creature editor).
    #[allow(dead_code)]
    pub entry: u32,
    /// `item_template.inventory_type` (14 shield, 15 ranged, …).
    pub inv_type: u8,
    /// `item_template.sheath`: where it rests when not drawn.
    pub sheath: u8,
}

/// Work for the worker thread.
pub enum DbCommand {
    Connect(DatabaseConfig, SandboxSetup),
    LoadSpawns {
        map: u32,
        generation: u64,
    },
    /// Create the sandbox, or rebuild it from the real data (replaying the history on top).
    /// `fresh` = start over: clear the history first.
    BuildSandbox { fresh: bool },
    /// Delete spawns (and everything hanging off them) from the sandbox.
    Delete {
        kind: SpawnKind,
        guids: Vec<u32>,
        label: String,
    },
    /// Move or turn a spawn in the sandbox (with `with_path`, a creature's waypoints too).
    MoveSpawn {
        kind: SpawnKind,
        guid: u32,
        to: edits::Placement,
        with_path: bool,
        label: String,
    },
    /// Build a not-yet-saved spawn of this template, to show while it is placed.
    Draft { kind: SpawnKind, entry: u32 },
    /// Add a spawn of this template to the sandbox.
    AddSpawn {
        kind: SpawnKind,
        entry: u32,
        map: u32,
        at: edits::Placement,
    },
    /// Read every quest's summary and every item's name, for the quest editor.
    LoadQuestCatalog,
    /// Read one quest with its linked rows.
    LoadQuest(u32),
    /// Save an edited quest (and its item-starter list) to the sandbox.
    SaveQuest {
        before: Box<QuestRecord>,
        after: Record,
        starters: Vec<u32>,
        label: String,
    },
    /// The next free quest id (sandbox and real world DB), for the New quest wizard.
    NextQuestEntry,
    /// Where these items drop, for the New quest wizard.
    ItemDrops(Vec<u32>),
    /// Add a quest from the New quest wizard to the sandbox.
    AddQuest(Box<crate::quests::NewQuest>),
    /// What deleting this quest would do ([`crate::quest_delete::plan`]).
    PlanQuestDelete(u32),
    DeleteQuest(u32),
    /// Read every creature's summary, for the creature editor.
    LoadCreatureCatalog,
    /// Read one creature with its rows.
    LoadCreature(u32),
    /// What deleting this creature would do ([`crate::creature_delete::plan`]).
    PlanCreatureDelete(u32),
    /// Delete this creature (and, `with_lists`, the lists only it uses).
    DeleteCreature { entry: u32, with_lists: bool },
    /// Save an edited creature to the sandbox.
    SaveCreature {
        before: Box<crate::creatures::CreatureRecord>,
        after: Record,
        /// The lists edited with it (drops, weapons), saved in the same entry.
        lists: Vec<crate::creatures::AttachedSave>,
        /// Other creatures' own vendor/trainer rows made shared lists in the same entry.
        promotes: Vec<crate::lists::Promote>,
        label: String,
    },
    /// Read a list the creature editor shows inline (kind key, id; 0 = an empty one to fill).
    LoadAttached(&'static str, u32),
    /// Read the names forge gives shared lists.
    ListNames,
    /// Name a shared list (kind key, id, name; empty = no name).
    SetListName(&'static str, u32, String),
    /// Every list of a kind ([`crate::lists`]), for the list editor.
    ListIndex(&'static str),
    /// The next free creature entry, for the New creature wizard.
    NextCreatureEntry,
    /// Add a creature from the New creature wizard to the sandbox.
    AddCreature(Box<crate::creatures::NewCreature>),
    /// Read every gameobject's summary, for the gameobject editor.
    LoadGoCatalog,
    /// Read one gameobject with its rows.
    LoadGo(u32),
    /// Save an edited gameobject to the sandbox.
    SaveGo {
        before: Box<crate::gameobjects::GoRecord>,
        after: Record,
        /// Its loot edited in place, saved in the same entry.
        lists: Vec<crate::lists::AttachedSave>,
        /// Its lock edited in place (`Lock.dbc`), saved in the same entry.
        lock: Option<crate::lock_edit::LockSave>,
        label: String,
    },
    /// Who uses this lock (items and gameobjects), for the lock box.
    LockUsers(u32),
    /// The next free gameobject entry, for the New object wizard.
    NextGoEntry,
    /// Add a gameobject from the New object wizard to the sandbox.
    AddGo(Box<crate::gameobjects::NewGo>),
    /// What deleting this gameobject would do ([`crate::go_delete::plan`]).
    PlanGoDelete(u32),
    /// Delete this gameobject (and, `with_lists`, the lists only it uses).
    DeleteGo { entry: u32, with_lists: bool },
    /// Read every item's summary and the display icons, for the item editor.
    LoadItemCatalog,
    /// Read every item's summary again (not the icons), after the history moved.
    ReloadItemCatalog,
    /// Read one item with its rows and where it comes from.
    LoadItem(u32),
    /// Save an edited item to the sandbox.
    SaveItem {
        before: Box<crate::items::ItemRecord>,
        after: Record,
        /// Its lists edited in place (contents, disenchant table).
        lists: Vec<crate::lists::AttachedSave>,
        /// Its lock edited in place (`Lock.dbc`), saved in the same entry.
        lock: Option<crate::lock_edit::LockSave>,
        label: String,
    },
    /// The next free item entry, for the New item wizard.
    NextItemEntry,
    /// Add an item from the New item wizard to the sandbox.
    AddItem(Box<crate::items::NewItem>),
    /// What deleting this item would do ([`crate::item_delete::plan`]).
    PlanItemDelete(u32),
    /// Delete this item (and, `with_lists`, a disenchant table only it uses).
    DeleteItem { entry: u32, with_lists: bool },
    /// Read every creature display and what names them, for the display editor.
    LoadDisplayCatalog,
    /// Read one display with its rows and who wears it.
    LoadDisplay(u32),
    /// Save an edited display to the sandbox (client tables as files, addon rows).
    SaveDisplay {
        before: Box<crate::displays::DisplayRecord>,
        after: Record,
        how: crate::displays::SaveAs,
        label: String,
    },
    /// The next free display id, for the New display wizard.
    NextDisplayId,
    /// Add a display: a copy of `base` (0 = a plain one) on `model` (0 = the base's).
    AddDisplay { base: u32, model: u32, model_label: String },
    /// How many spawns each creature and gameobject template has (the editors' Go to).
    SpawnCounts,
    /// Blizzard's usual loot chances (the loot boxes' Suggest).
    LootStats,
    /// The spawn of this template to go to: the nearest to `pos` on `map`, else the first.
    FindSpawn {
        kind: SpawnKind,
        entry: u32,
        map: u32,
        pos: [f32; 3],
    },
    /// Undo these changes, in this order.
    Undo(Vec<u64>),
    /// Redo these changes, in this order.
    Redo(Vec<u64>),
    UndoLatest,
    RedoLatest,
    RefreshHistory,
    /// Get the test realm ready: find its row, and copy the characters (always, with
    /// `reset_characters`, else only the first time) and logs databases.
    PrepareTestRealm {
        reset_characters: bool,
        then_start: bool,
    },
    /// Compare the sandbox with the real world database ([`crate::publish`]).
    CheckPublish,
    /// Publish these records (conflicting ones only when in `overwrite`), files to `sql_folder`.
    Publish {
        sql_folder: PathBuf,
        picks: HashSet<String>,
        overwrite: HashSet<String>,
    },
    /// Put a publish back.
    Unpublish {
        sql_folder: PathBuf,
        id: u64,
    },
    RefreshPublished,
}

/// The test realm's row in `realmd.realmlist`, ready to start.
#[derive(Clone, Copy, Debug)]
pub struct RealmRow {
    pub id: u32,
    pub port: u16,
    /// Whether the test server should start now (false after a characters reset alone).
    pub then_start: bool,
}

/// Why the test realm couldn't be prepared.
#[derive(Clone, Debug)]
pub enum PrepError {
    /// No `realmlist` row of that name (or forge can't read the table).
    NoRealm(String),
    Failed(String),
}

/// Results from the worker thread.
pub enum DbEvent {
    Connected {
        server: String,
        creature_templates: usize,
        gameobject_templates: usize,
        entrances: Vec<Entrance>,
        templates: Arc<Vec<TemplateEntry>>,
    },
    /// A draft for [`DbCommand::Draft`] (guid 0), or why there is none.
    Draft(Result<Spawn, String>),
    QuestCatalog {
        quests: Arc<Vec<QuestSummary>>,
        items: Arc<Vec<(u32, String)>>,
    },
    /// The answer to [`DbCommand::LoadQuest`] (or the reload after a save).
    Quest(Result<Box<QuestRecord>, String>),
    /// Whether the last [`DbCommand::SaveQuest`] was written (sent before its re-read).
    QuestSaved(bool),
    NextQuestEntry(u32),
    ItemDrops(Vec<crate::quests::DropSource>),
    SpawnCounts(SpawnCounts),
    LootStats(Arc<crate::loot_suggest::LootStats>),
    FoundSpawn(Result<FoundSpawn, String>),
    /// The template list again (a quest-giver flag changed).
    Templates(Arc<Vec<TemplateEntry>>),
    /// The answer to [`DbCommand::AddQuest`]: the new quest's id, or why not.
    QuestAdded(Result<u32, String>),
    /// The answer to [`DbCommand::PlanQuestDelete`].
    QuestDeletePlan(Result<Box<crate::creature_delete::DeletePlan>, String>),
    /// The answer to [`DbCommand::DeleteQuest`]: the quest's id, or why not.
    QuestDeleted(Result<u32, String>),
    CreatureCatalog(Arc<Vec<crate::creatures::CreatureSummary>>),
    /// The answer to [`DbCommand::LoadCreature`] (or the reload after a save).
    Creature(Result<Box<crate::creatures::CreatureRecord>, String>),
    /// Whether the last [`DbCommand::SaveCreature`] was written (sent before its re-read).
    CreatureSaved(bool),
    /// The answer to [`DbCommand::LoadAttached`] (kind key, id asked for, the list).
    Attached(&'static str, u32, Result<Box<crate::lists::ListRecord>, String>),
    /// The names of shared lists ([`DbCommand::ListNames`]).
    ListNames(Arc<HashMap<(String, u32), String>>),
    NextCreatureEntry(u32),
    /// The answer to [`DbCommand::PlanCreatureDelete`].
    CreatureDeletePlan(Result<Box<crate::creature_delete::DeletePlan>, String>),
    /// The answer to [`DbCommand::DeleteCreature`]: the entry and the shared lists kept, or why not.
    CreatureDeleted(Result<(u32, Vec<String>), String>),
    /// The answer to [`DbCommand::AddCreature`]: the new creature's entry, or why not.
    CreatureAdded(Result<u32, String>),
    GoCatalog(Arc<Vec<crate::gameobjects::GoSummary>>),
    /// The answer to [`DbCommand::LoadGo`] (or the reload after a save).
    Go(Result<Box<crate::gameobjects::GoRecord>, String>),
    /// Whether the last [`DbCommand::SaveGo`] was written (sent before its re-read).
    GoSaved(bool),
    NextGoEntry(u32),
    /// The answer to [`DbCommand::AddGo`]: the new gameobject's entry, or why not.
    GoAdded(Result<u32, String>),
    /// The answer to [`DbCommand::PlanGoDelete`].
    GoDeletePlan(Result<Box<crate::creature_delete::DeletePlan>, String>),
    /// The answer to [`DbCommand::DeleteGo`]: the entry and the shared lists kept, or why not.
    GoDeleted(Result<(u32, Vec<String>), String>),
    ItemCatalog {
        items: Arc<Vec<crate::items::ItemSummary>>,
        displays: Arc<Vec<(u32, String)>>,
    },
    /// The answer to [`DbCommand::LoadItem`] (or the reload after a save).
    Item(Result<Box<crate::items::ItemRecord>, String>),
    /// Whether the last [`DbCommand::SaveItem`] was written (sent before its re-read).
    ItemSaved(bool),
    NextItemEntry(u32),
    /// The answer to [`DbCommand::AddItem`]: the new item's entry, or why not.
    ItemAdded(Result<u32, String>),
    /// The answer to [`DbCommand::PlanItemDelete`].
    ItemDeletePlan(Result<Box<crate::creature_delete::DeletePlan>, String>),
    /// The answer to [`DbCommand::DeleteItem`]: the entry and the shared lists kept, or why not.
    ItemDeleted(Result<(u32, Vec<String>), String>),
    DisplayCatalog(Arc<crate::displays::DisplayCatalog>),
    /// The answer to [`DbCommand::LoadDisplay`] (or the reload after a save).
    Display(Result<Box<crate::displays::DisplayRecord>, String>),
    /// Whether the last [`DbCommand::SaveDisplay`] was written (sent before its re-read).
    DisplaySaved(bool),
    NextDisplayId(u32),
    /// The answer to [`DbCommand::AddDisplay`]: the new display's id, or why not.
    DisplayAdded(Result<u32, String>),
    /// The sandbox's creature display tables changed (a save, undo, redo, rebuild): the world's
    /// displays are read again from its client.
    DisplaysChanged,
    /// The sandbox's `Lock.dbc` (on connect, and after a change to forge's client tables).
    LockTable(Arc<crate::dbc_table::DbcTable>),
    /// Who uses a lock.
    LockUsers(u32, crate::lock_edit::Users),
    ListIndex(&'static str, Arc<Vec<crate::lists::ListSummary>>),
    Failed(String),
    Spawns {
        map: u32,
        generation: u64,
        spawns: Vec<Spawn>,
    },
    Sandbox(SandboxState),
    Progress(Progress),
    History(Vec<EntrySummary>),
    /// The sandbox changed: these spawns are gone, these are as given now (any map), or
    /// (`reload`) the map's spawns need reading again.
    Changed {
        removed: Vec<(SpawnKind, u32)>,
        updated: Vec<Spawn>,
        reload: bool,
        message: String,
    },
    Conflict(Conflict),
    /// A message for the user.
    Notice(String),
    TestRealm(Result<RealmRow, PrepError>),
    /// What's waiting to be published.
    Pending(Result<PendingInfo, String>),
    /// The publishes, newest first.
    Published(Vec<EntrySummary>),
}

/// Whether forge is reading the sandbox or the real database.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum SandboxState {
    /// Not connected yet.
    #[default]
    Unknown,
    /// No sandbox yet: forge shows the real world database, read only.
    Missing,
    Building,
    Ready {
        built: String,
    },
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

/// Where a dungeon or other instance map is entered: an `areatrigger_teleport` row's target, the
/// spot the server puts a player who walks through that entrance.
#[derive(Clone, Debug)]
pub struct Entrance {
    /// "Scarlet Monastery Armory - Entrance".
    pub name: String,
    pub map: u32,
    /// WoW coordinates.
    pub pos: [f32; 3],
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

/// The app's end of the worker.
#[derive(Resource)]
pub struct Db {
    tx: Sender<DbCommand>,
    rx: Mutex<Receiver<DbEvent>>,
    pub state: DbState,
    /// Every instance entrance, by map then name; empty until connected.
    pub entrances: Vec<Entrance>,
    /// Every creature and gameobject template, by name; empty until connected.
    pub templates: Arc<Vec<TemplateEntry>>,
    /// The answer to the last [`Db::draft`], taken by [`crate::spawn_edit`].
    pub draft: Option<Result<Spawn, String>>,
    /// Every quest (effective rows) and item name; empty until the quest editor asks.
    pub quests: Arc<Vec<QuestSummary>>,
    pub items: Arc<Vec<(u32, String)>>,
    /// The last quest read, taken by the quest editor (`web/quest.rs`).
    pub quest: Option<Result<Box<QuestRecord>, String>>,
    /// Whether the last quest save was written, taken with the re-read that follows it.
    pub quest_saved: Option<bool>,
    /// A quest save is running.
    pub quest_busy: bool,
    /// Record reads asked for and not answered yet, per editor (the loading cover).
    pub reads: Reads,
    pub next_quest: Option<u32>,
    pub item_drops: Option<Vec<crate::quests::DropSource>>,
    pub quest_added: Option<Result<u32, String>>,
    pub quest_delete_plan: Option<Result<Box<crate::creature_delete::DeletePlan>, String>>,
    pub quest_deleted: Option<Result<u32, String>>,
    /// Every creature (effective rows); empty until the creature editor asks.
    pub creatures: Arc<Vec<crate::creatures::CreatureSummary>>,
    /// The last creature read, taken by [`crate::creature_editor`].
    pub creature: Option<Result<Box<crate::creatures::CreatureRecord>, String>>,
    /// Whether the last creature save was written, taken with the re-read that follows it.
    pub creature_saved: Option<bool>,
    /// A creature save or add is running.
    pub creature_busy: bool,
    pub next_creature: Option<u32>,
    pub creature_delete_plan: Option<Result<Box<crate::creature_delete::DeletePlan>, String>>,
    pub creature_deleted: Option<Result<(u32, Vec<String>), String>>,
    pub creature_added: Option<Result<u32, String>>,
    /// Every gameobject (effective rows); empty until the gameobject editor asks.
    pub gos: Arc<Vec<crate::gameobjects::GoSummary>>,
    /// The last gameobject read, taken by [`crate::go_editor`].
    pub go: Option<Result<Box<crate::gameobjects::GoRecord>, String>>,
    /// Whether the last gameobject save was written, taken with the re-read that follows it.
    pub go_saved: Option<bool>,
    /// A gameobject save or add is running.
    pub go_busy: bool,
    pub next_go: Option<u32>,
    pub go_added: Option<Result<u32, String>>,
    pub go_delete_plan: Option<Result<Box<crate::creature_delete::DeletePlan>, String>>,
    pub go_deleted: Option<Result<(u32, Vec<String>), String>>,
    /// Every item (effective rows); empty until the item editor asks.
    pub item_list: Arc<Vec<crate::items::ItemSummary>>,
    /// `item_display_info`: display id → icon name.
    pub item_displays: Arc<Vec<(u32, String)>>,
    /// The last item read, taken by [`crate::item_editor`].
    pub item: Option<Result<Box<crate::items::ItemRecord>, String>>,
    /// Whether the last item save was written, taken with the re-read that follows it.
    pub item_saved: Option<bool>,
    /// An item save or add is running.
    pub item_busy: bool,
    pub next_item: Option<u32>,
    pub item_added: Option<Result<u32, String>>,
    pub item_delete_plan: Option<Result<Box<crate::creature_delete::DeletePlan>, String>>,
    pub item_deleted: Option<Result<(u32, Vec<String>), String>>,
    /// The display editor's names (empty until it asks).
    pub display_catalog: Arc<crate::displays::DisplayCatalog>,
    /// The sandbox's `Lock.dbc`, for the lock boxes; `lock_gen` counts each new one.
    pub lock_table: Option<Arc<crate::dbc_table::DbcTable>>,
    pub lock_gen: u64,
    /// Who uses each lock asked for (cleared when the history moves).
    lock_users: HashMap<u32, crate::lock_edit::Users>,
    lock_users_asked: std::collections::HashSet<u32>,
    /// The last display read, taken by [`crate::display_editor`].
    pub display: Option<Result<Box<crate::displays::DisplayRecord>, String>>,
    pub display_saved: Option<bool>,
    /// A display save or add is running.
    pub display_busy: bool,
    pub next_display: Option<u32>,
    pub display_added: Option<Result<u32, String>>,
    /// Counts changes to the sandbox's display tables ([`DbEvent::DisplaysChanged`]).
    pub displays_gen: u64,
    /// Every list of a kind, once the list editor asked (cleared when the history changes).
    list_index: HashMap<&'static str, Arc<Vec<crate::lists::ListSummary>>>,
    list_index_asked: HashSet<&'static str>,
    /// Lists the creature editor asked for ([`DbCommand::LoadAttached`]), as they come.
    pub attached: Vec<(&'static str, u32, Result<Box<crate::lists::ListRecord>, String>)>,
    /// The names of shared lists, by (kind key, id) ([`Db::list_names`]).
    list_names: Option<Arc<HashMap<(String, u32), String>>>,
    list_names_asked: bool,
    /// Counts history changes (each may have changed a list someone shows).
    pub history_gen: u64,
    /// Spawns per template, once asked for ([`Db::ask_spawn_counts`]).
    pub spawn_counts: Option<SpawnCounts>,
    /// Blizzard's usual loot chances ([`Db::loot_stats`]).
    loot_stats: Option<Arc<crate::loot_suggest::LootStats>>,
    loot_stats_asked: bool,
    /// The answer to the last [`Db::find_spawn`], taken by whoever asked.
    pub found_spawn: Option<Result<FoundSpawn, String>>,
    /// Where the sandbox lives, set at startup.
    pub setup: Option<SandboxSetup>,
    /// Publish's SQL folder, as forge.toml says now.
    pub sql_folder: Option<PathBuf>,
    pub sandbox: SandboxState,
    /// The sandbox build's progress, while it runs.
    pub progress: Option<Progress>,
    /// The newest history entries.
    pub history: Vec<EntrySummary>,
    /// Messages for the user, taken by the UI.
    pub notices: Vec<String>,
    /// An undo or redo waiting for the user's decision.
    pub conflict: Option<Conflict>,
    /// The answer to the last [`DbCommand::PrepareTestRealm`], for [`crate::testrealm`].
    pub test_prep: Option<Result<RealmRow, PrepError>>,
    /// What's waiting to be published; `None` while it's being worked out.
    pub pending: Option<Result<Arc<PendingInfo>, String>>,
    /// A publish or unpublish is running.
    pub publish_busy: bool,
    /// The publishes, newest first.
    pub published: Vec<EntrySummary>,
}

impl Db {
    pub fn connect(&mut self, cfg: DatabaseConfig) {
        let Some(setup) = self.setup.clone() else {
            self.state = DbState::Failed("the sandbox folders aren't known yet".into());
            return;
        };
        self.state = DbState::Connecting;
        self.sandbox = SandboxState::Unknown;
        let _ = self.tx.send(DbCommand::Connect(cfg, setup));
    }

    pub fn sandbox_ready(&self) -> bool {
        self.is_connected() && matches!(self.sandbox, SandboxState::Ready { .. })
    }

    /// Build the sandbox again from the real data; `fresh` forgets the history first.
    pub fn build_sandbox(&mut self, fresh: bool) {
        self.sandbox = SandboxState::Building;
        self.progress = None;
        let _ = self.tx.send(DbCommand::BuildSandbox { fresh });
    }

    pub fn delete(&self, kind: SpawnKind, guids: Vec<u32>, label: String) {
        let _ = self.tx.send(DbCommand::Delete { kind, guids, label });
    }

    pub fn move_spawn(
        &self,
        kind: SpawnKind,
        guid: u32,
        to: edits::Placement,
        with_path: bool,
        label: String,
    ) {
        let _ = self.tx.send(DbCommand::MoveSpawn {
            kind,
            guid,
            to,
            with_path,
            label,
        });
    }

    pub fn draft(&mut self, kind: SpawnKind, entry: u32) {
        self.draft = None;
        let _ = self.tx.send(DbCommand::Draft { kind, entry });
    }

    pub fn add_spawn(&self, kind: SpawnKind, entry: u32, map: u32, at: edits::Placement) {
        let _ = self.tx.send(DbCommand::AddSpawn {
            kind,
            entry,
            map,
            at,
        });
    }

    pub fn load_quest_catalog(&self) {
        let _ = self.tx.send(DbCommand::LoadQuestCatalog);
    }

    pub fn load_quest(&mut self, entry: u32) {
        self.reads.quest += 1;
        self.quest = None;
        let _ = self.tx.send(DbCommand::LoadQuest(entry));
    }

    pub fn save_quest(&mut self, before: QuestRecord, after: Record, starters: Vec<u32>, label: String) {
        self.quest_busy = true;
        let _ = self.tx.send(DbCommand::SaveQuest {
            before: Box::new(before),
            after,
            starters,
            label,
        });
    }

    pub fn ask_next_quest(&mut self) {
        self.next_quest = None;
        let _ = self.tx.send(DbCommand::NextQuestEntry);
    }

    pub fn ask_item_drops(&self, items: Vec<u32>) {
        let _ = self.tx.send(DbCommand::ItemDrops(items));
    }

    pub fn load_creature_catalog(&self) {
        let _ = self.tx.send(DbCommand::LoadCreatureCatalog);
    }

    pub fn load_creature(&mut self, entry: u32) {
        self.reads.creature += 1;
        self.creature = None;
        let _ = self.tx.send(DbCommand::LoadCreature(entry));
    }

    pub fn save_creature(
        &mut self,
        before: crate::creatures::CreatureRecord,
        after: Record,
        lists: Vec<crate::creatures::AttachedSave>,
        promotes: Vec<crate::lists::Promote>,
        label: String,
    ) {
        self.creature_busy = true;
        let _ = self.tx.send(DbCommand::SaveCreature {
            before: Box::new(before),
            after,
            lists,
            promotes,
            label,
        });
    }

    /// Read a list for the creature editor (it comes in [`Db::attached`]).
    pub fn load_attached(&mut self, kind: &'static str, id: u32) {
        let _ = self.tx.send(DbCommand::LoadAttached(kind, id));
    }

    /// The names of shared lists, asked for the first time they're wanted (empty until they
    /// come).
    pub fn list_names(&mut self) -> Arc<HashMap<(String, u32), String>> {
        if self.list_names.is_none() && !self.list_names_asked {
            self.list_names_asked = true;
            let _ = self.tx.send(DbCommand::ListNames);
        }
        self.list_names.clone().unwrap_or_default()
    }

    /// Whether the names of shared lists have come (after [`Db::list_names`] asked).
    pub fn list_names_ready(&self) -> bool {
        self.list_names.is_some()
    }

    /// Name a shared list (empty: no name); the names are sent again.
    pub fn set_list_name(&mut self, kind: &'static str, id: u32, name: String) {
        let _ = self.tx.send(DbCommand::SetListName(kind, id, name));
    }

    /// Every list of a kind, asked for the first time it's wanted (`None` until it comes).
    pub fn list_index(
        &mut self,
        kind: &'static str,
    ) -> Option<Arc<Vec<crate::lists::ListSummary>>> {
        if !self.list_index.contains_key(kind) && self.list_index_asked.insert(kind) {
            let _ = self.tx.send(DbCommand::ListIndex(kind));
        }
        self.list_index.get(kind).cloned()
    }

    pub fn plan_creature_delete(&mut self, entry: u32) {
        self.creature_delete_plan = None;
        let _ = self.tx.send(DbCommand::PlanCreatureDelete(entry));
    }

    pub fn delete_creature(&mut self, entry: u32, with_lists: bool) {
        self.creature_busy = true;
        self.creature_deleted = None;
        let _ = self.tx.send(DbCommand::DeleteCreature { entry, with_lists });
    }

    pub fn ask_next_creature(&mut self) {
        self.next_creature = None;
        let _ = self.tx.send(DbCommand::NextCreatureEntry);
    }

    pub fn add_creature(&mut self, nc: crate::creatures::NewCreature) {
        self.creature_busy = true;
        self.creature_added = None;
        let _ = self.tx.send(DbCommand::AddCreature(Box::new(nc)));
    }

    pub fn load_go_catalog(&self) {
        let _ = self.tx.send(DbCommand::LoadGoCatalog);
    }

    pub fn load_go(&mut self, entry: u32) {
        self.reads.go += 1;
        self.go = None;
        let _ = self.tx.send(DbCommand::LoadGo(entry));
    }

    pub fn save_go(
        &mut self,
        before: crate::gameobjects::GoRecord,
        after: Record,
        lists: Vec<crate::lists::AttachedSave>,
        lock: Option<crate::lock_edit::LockSave>,
        label: String,
    ) {
        self.go_busy = true;
        let _ = self.tx.send(DbCommand::SaveGo {
            before: Box::new(before),
            after,
            lists,
            lock,
            label,
        });
    }

    /// Who uses a lock, once read (asked the first time).
    pub fn lock_users(&mut self, id: u32) -> Option<crate::lock_edit::Users> {
        if let Some(u) = self.lock_users.get(&id) {
            return Some(u.clone());
        }
        if self.is_connected() && self.lock_users_asked.insert(id) {
            let _ = self.tx.send(DbCommand::LockUsers(id));
        }
        None
    }

    pub fn ask_next_go(&mut self) {
        self.next_go = None;
        let _ = self.tx.send(DbCommand::NextGoEntry);
    }

    pub fn add_go(&mut self, ng: crate::gameobjects::NewGo) {
        self.go_busy = true;
        self.go_added = None;
        let _ = self.tx.send(DbCommand::AddGo(Box::new(ng)));
    }

    pub fn plan_quest_delete(&mut self, entry: u32) {
        self.quest_delete_plan = None;
        let _ = self.tx.send(DbCommand::PlanQuestDelete(entry));
    }

    pub fn delete_quest(&mut self, entry: u32) {
        self.quest_busy = true;
        self.quest_deleted = None;
        let _ = self.tx.send(DbCommand::DeleteQuest(entry));
    }

    pub fn plan_go_delete(&mut self, entry: u32) {
        self.go_delete_plan = None;
        let _ = self.tx.send(DbCommand::PlanGoDelete(entry));
    }

    pub fn delete_go(&mut self, entry: u32, with_lists: bool) {
        self.go_busy = true;
        self.go_deleted = None;
        let _ = self.tx.send(DbCommand::DeleteGo { entry, with_lists });
    }

    pub fn load_item_catalog(&self) {
        let _ = self.tx.send(DbCommand::LoadItemCatalog);
    }

    pub fn reload_item_catalog(&self) {
        let _ = self.tx.send(DbCommand::ReloadItemCatalog);
    }

    pub fn load_item(&mut self, entry: u32) {
        self.reads.item += 1;
        self.item = None;
        let _ = self.tx.send(DbCommand::LoadItem(entry));
    }

    pub fn save_item(
        &mut self,
        before: crate::items::ItemRecord,
        after: Record,
        lists: Vec<crate::lists::AttachedSave>,
        lock: Option<crate::lock_edit::LockSave>,
        label: String,
    ) {
        self.item_busy = true;
        let _ = self.tx.send(DbCommand::SaveItem {
            before: Box::new(before),
            after,
            lists,
            lock,
            label,
        });
    }

    pub fn ask_next_item(&mut self) {
        self.next_item = None;
        let _ = self.tx.send(DbCommand::NextItemEntry);
    }

    pub fn add_item(&mut self, ni: crate::items::NewItem) {
        self.item_busy = true;
        self.item_added = None;
        let _ = self.tx.send(DbCommand::AddItem(Box::new(ni)));
    }

    pub fn load_display_catalog(&self) {
        let _ = self.tx.send(DbCommand::LoadDisplayCatalog);
    }

    pub fn load_display(&mut self, id: u32) {
        self.reads.display += 1;
        self.display = None;
        let _ = self.tx.send(DbCommand::LoadDisplay(id));
    }

    pub fn save_display(
        &mut self,
        before: crate::displays::DisplayRecord,
        after: Record,
        how: crate::displays::SaveAs,
        label: String,
    ) {
        self.display_busy = true;
        let _ = self.tx.send(DbCommand::SaveDisplay {
            before: Box::new(before),
            after,
            how,
            label,
        });
    }

    pub fn ask_next_display(&mut self) {
        self.next_display = None;
        let _ = self.tx.send(DbCommand::NextDisplayId);
    }

    pub fn add_display(&mut self, base: u32, model: u32, model_label: String) {
        self.display_busy = true;
        self.display_added = None;
        let _ = self.tx.send(DbCommand::AddDisplay {
            base,
            model,
            model_label,
        });
    }

    pub fn plan_item_delete(&mut self, entry: u32) {
        self.item_delete_plan = None;
        let _ = self.tx.send(DbCommand::PlanItemDelete(entry));
    }

    pub fn delete_item(&mut self, entry: u32, with_lists: bool) {
        self.item_busy = true;
        self.item_deleted = None;
        let _ = self.tx.send(DbCommand::DeleteItem { entry, with_lists });
    }

    /// Blizzard's usual loot chances, asked for the first time they're wanted (`None` until
    /// they come; read once from the real world DB).
    pub fn loot_stats(&mut self) -> Option<Arc<crate::loot_suggest::LootStats>> {
        if self.loot_stats.is_none() && !self.loot_stats_asked && self.is_connected() {
            self.loot_stats_asked = true;
            let _ = self.tx.send(DbCommand::LootStats);
        }
        self.loot_stats.clone()
    }

    pub fn ask_spawn_counts(&self) {
        let _ = self.tx.send(DbCommand::SpawnCounts);
    }

    /// Find the spawn of this template to go to (answer in [`Db::found_spawn`]).
    pub fn find_spawn(&mut self, kind: SpawnKind, entry: u32, map: u32, pos: [f32; 3]) {
        self.found_spawn = None;
        let _ = self.tx.send(DbCommand::FindSpawn {
            kind,
            entry,
            map,
            pos,
        });
    }

    pub fn add_quest(&mut self, nq: crate::quests::NewQuest) {
        self.quest_busy = true;
        self.quest_added = None;
        let _ = self.tx.send(DbCommand::AddQuest(Box::new(nq)));
    }

    pub fn undo(&self, ids: Vec<u64>) {
        let _ = self.tx.send(DbCommand::Undo(ids));
    }

    pub fn redo(&self, ids: Vec<u64>) {
        let _ = self.tx.send(DbCommand::Redo(ids));
    }

    pub fn undo_latest(&self) {
        let _ = self.tx.send(DbCommand::UndoLatest);
    }

    pub fn redo_latest(&self) {
        let _ = self.tx.send(DbCommand::RedoLatest);
    }

    pub fn refresh_history(&self) {
        let _ = self.tx.send(DbCommand::RefreshHistory);
    }

    pub fn prepare_test_realm(&mut self, reset_characters: bool, then_start: bool) {
        self.test_prep = None;
        self.progress = None;
        let _ = self.tx.send(DbCommand::PrepareTestRealm {
            reset_characters,
            then_start,
        });
    }

    pub fn check_publish(&mut self) {
        self.pending = None;
        let _ = self.tx.send(DbCommand::CheckPublish);
    }

    pub fn publish(&mut self, picks: HashSet<String>, overwrite: HashSet<String>) {
        let Some(sql_folder) = self.sql_folder.clone() else {
            return;
        };
        self.publish_busy = true;
        let _ = self.tx.send(DbCommand::Publish {
            sql_folder,
            picks,
            overwrite,
        });
    }

    pub fn unpublish(&mut self, id: u64) {
        let Some(sql_folder) = self.sql_folder.clone() else {
            return;
        };
        self.publish_busy = true;
        let _ = self.tx.send(DbCommand::Unpublish { sql_folder, id });
    }

    pub fn refresh_published(&self) {
        let _ = self.tx.send(DbCommand::RefreshPublished);
    }

    pub fn load_spawns(&self, map: u32, generation: u64) {
        let _ = self.tx.send(DbCommand::LoadSpawns { map, generation });
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.state, DbState::Connected { .. })
    }
}

/// A [`DbEvent`] re-sent inside the app for the systems that consume it.
#[derive(Message)]
pub struct SpawnsLoaded {
    pub map: u32,
    pub generation: u64,
    pub spawns: Vec<Spawn>,
}

/// Fired when a connection comes up, so the current map's spawns are (re)requested.
#[derive(Message)]
pub struct DbConnected;

/// The sandbox changed under the viewer: drop these spawns, take these as they are now (any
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
        let (tx, worker_rx) = channel::<DbCommand>();
        let (worker_tx, rx) = channel::<DbEvent>();
        std::thread::Builder::new()
            .name("forge-db".into())
            .spawn(move || worker(worker_rx, worker_tx))
            .expect("spawn the database thread");

        app.insert_resource(Db {
            tx,
            rx: Mutex::new(rx),
            state: DbState::Disconnected,
            entrances: Vec::new(),
            templates: Arc::new(Vec::new()),
            draft: None,
            quests: Arc::new(Vec::new()),
            items: Arc::new(Vec::new()),
            quest: None,
            quest_saved: None,
            quest_busy: false,
            reads: Reads::default(),
            next_quest: None,
            item_drops: None,
            quest_added: None,
            quest_delete_plan: None,
            quest_deleted: None,
            creatures: Arc::new(Vec::new()),
            creature: None,
            creature_saved: None,
            creature_busy: false,
            next_creature: None,
            creature_delete_plan: None,
            creature_deleted: None,
            creature_added: None,
            gos: Arc::new(Vec::new()),
            go: None,
            go_saved: None,
            go_busy: false,
            next_go: None,
            go_added: None,
            go_delete_plan: None,
            go_deleted: None,
            item_list: Arc::new(Vec::new()),
            item_displays: Arc::new(Vec::new()),
            item: None,
            item_saved: None,
            item_busy: false,
            next_item: None,
            item_added: None,
            item_delete_plan: None,
            item_deleted: None,
            display_catalog: Arc::default(),
            lock_table: None,
            lock_gen: 0,
            lock_users: HashMap::new(),
            lock_users_asked: Default::default(),
            display: None,
            display_saved: None,
            display_busy: false,
            next_display: None,
            display_added: None,
            displays_gen: 0,
            list_index: HashMap::new(),
            list_index_asked: HashSet::new(),
            attached: Vec::new(),
            list_names: None,
            list_names_asked: false,
            history_gen: 0,
            spawn_counts: None,
            loot_stats: None,
            loot_stats_asked: false,
            found_spawn: None,
            setup: None,
            sandbox: SandboxState::Unknown,
            progress: None,
            history: Vec::new(),
            notices: Vec::new(),
            conflict: None,
            test_prep: None,
            pending: None,
            publish_busy: false,
            published: Vec::new(),
            sql_folder: None,
        })
        .add_message::<SpawnsLoaded>()
        .add_message::<DbConnected>()
        .add_message::<SpawnsEdited>()
        .add_systems(PreUpdate, drain_events);
    }
}

fn drain_events(
    mut db: ResMut<Db>,
    mut loaded: MessageWriter<SpawnsLoaded>,
    mut connected: MessageWriter<DbConnected>,
    mut edited: MessageWriter<SpawnsEdited>,
) {
    let events: Vec<DbEvent> = {
        let rx = db.rx.lock().unwrap_or_else(|p| p.into_inner());
        rx.try_iter().collect()
    };
    for ev in events {
        match ev {
            DbEvent::Connected {
                server,
                creature_templates,
                gameobject_templates,
                entrances,
                templates,
            } => {
                db.reads = Reads::default();
                db.entrances = entrances;
                db.templates = templates;
                info!(
                    "forge: database connected ({server}; {creature_templates} creature and \
                     {gameobject_templates} gameobject templates)"
                );
                db.state = DbState::Connected {
                    server,
                    creature_templates,
                    gameobject_templates,
                };
                connected.write(DbConnected);
            }
            DbEvent::Failed(e) => {
                db.reads = Reads::default();
                warn!("forge: database: {e}");
                db.state = DbState::Failed(e);
            }
            DbEvent::Sandbox(state) => {
                if !matches!(state, SandboxState::Building) {
                    db.progress = None;
                }
                // Connected to a sandbox, or rebuilt: the world's displays come from its client.
                if matches!(state, SandboxState::Ready { .. }) {
                    db.displays_gen += 1;
                }
                db.sandbox = state;
            }
            DbEvent::Progress(p) => db.progress = Some(p),
            DbEvent::History(list) => {
                db.history = list;
                // Any change may have touched a list: read them again when next wanted.
                db.list_index.clear();
                db.list_index_asked.clear();
                db.lock_users.clear();
                db.lock_users_asked.clear();
                db.history_gen += 1;
            }
            DbEvent::Changed {
                removed,
                updated,
                reload,
                message,
            } => {
                info!("forge: {message}");
                db.notices.push(message);
                edited.write(SpawnsEdited {
                    removed,
                    updated,
                    reload,
                });
            }
            DbEvent::Conflict(c) => db.conflict = Some(c),
            DbEvent::Pending(p) => {
                db.publish_busy = false;
                db.pending = Some(p.map(Arc::new));
            }
            DbEvent::Published(list) => db.published = list,
            DbEvent::Draft(d) => db.draft = Some(d),
            DbEvent::QuestCatalog { quests, items } => {
                db.quests = quests;
                db.items = items;
            }
            DbEvent::Quest(q) => {
                db.reads.quest = db.reads.quest.saturating_sub(1);
                db.quest_busy = false;
                db.quest = Some(q);
            }
            DbEvent::QuestSaved(ok) => db.quest_saved = Some(ok),
            DbEvent::NextQuestEntry(e) => db.next_quest = Some(e),
            DbEvent::ItemDrops(d) => db.item_drops = Some(d),
            DbEvent::SpawnCounts(c) => db.spawn_counts = Some(c),
            DbEvent::LootStats(l) => db.loot_stats = Some(l),
            DbEvent::FoundSpawn(f) => db.found_spawn = Some(f),
            DbEvent::Templates(t) => db.templates = t,
            DbEvent::QuestDeletePlan(p) => db.quest_delete_plan = Some(p),
            DbEvent::QuestDeleted(r) => {
                db.quest_busy = false;
                db.quest_deleted = Some(r);
            }
            DbEvent::QuestAdded(r) => {
                db.quest_busy = false;
                db.quest_added = Some(r);
            }
            DbEvent::CreatureCatalog(c) => db.creatures = c,
            DbEvent::Creature(c) => {
                db.reads.creature = db.reads.creature.saturating_sub(1);
                db.creature_busy = false;
                db.creature = Some(c);
            }
            DbEvent::CreatureSaved(ok) => db.creature_saved = Some(ok),
            DbEvent::Attached(kind, id, l) => db.attached.push((kind, id, l)),
            DbEvent::ListNames(n) => db.list_names = Some(n),
            DbEvent::NextCreatureEntry(e) => db.next_creature = Some(e),
            DbEvent::CreatureDeletePlan(p) => db.creature_delete_plan = Some(p),
            DbEvent::CreatureDeleted(r) => {
                db.creature_busy = false;
                db.creature_deleted = Some(r);
            }
            DbEvent::CreatureAdded(r) => {
                db.creature_busy = false;
                db.creature_added = Some(r);
            }
            DbEvent::GoCatalog(c) => db.gos = c,
            DbEvent::Go(g) => {
                db.reads.go = db.reads.go.saturating_sub(1);
                db.go_busy = false;
                db.go = Some(g);
            }
            DbEvent::GoSaved(ok) => db.go_saved = Some(ok),
            DbEvent::NextGoEntry(e) => db.next_go = Some(e),
            DbEvent::GoAdded(r) => {
                db.go_busy = false;
                db.go_added = Some(r);
            }
            DbEvent::GoDeletePlan(p) => db.go_delete_plan = Some(p),
            DbEvent::GoDeleted(r) => {
                db.go_busy = false;
                db.go_deleted = Some(r);
            }
            DbEvent::ItemCatalog { items, displays } => {
                db.item_list = items;
                if !displays.is_empty() {
                    db.item_displays = displays;
                }
            }
            DbEvent::Item(i) => {
                db.reads.item = db.reads.item.saturating_sub(1);
                db.item_busy = false;
                db.item = Some(i);
            }
            DbEvent::ItemSaved(ok) => db.item_saved = Some(ok),
            DbEvent::NextItemEntry(e) => db.next_item = Some(e),
            DbEvent::ItemAdded(r) => {
                db.item_busy = false;
                db.item_added = Some(r);
            }
            DbEvent::ItemDeletePlan(p) => db.item_delete_plan = Some(p),
            DbEvent::DisplayCatalog(c) => db.display_catalog = c,
            DbEvent::Display(d) => {
                db.reads.display = db.reads.display.saturating_sub(1);
                db.display_busy = false;
                db.display = Some(d);
            }
            DbEvent::DisplaySaved(ok) => db.display_saved = Some(ok),
            DbEvent::NextDisplayId(id) => db.next_display = Some(id),
            DbEvent::DisplayAdded(r) => {
                db.display_busy = false;
                db.display_added = Some(r);
            }
            DbEvent::DisplaysChanged => db.displays_gen += 1,
            DbEvent::LockTable(t) => {
                db.lock_table = Some(t);
                db.lock_gen += 1;
            }
            DbEvent::LockUsers(id, u) => {
                db.lock_users.insert(id, u);
            }
            DbEvent::ItemDeleted(r) => {
                db.item_busy = false;
                db.item_deleted = Some(r);
            }
            DbEvent::ListIndex(kind, list) => {
                db.list_index.insert(kind, list);
            }
            DbEvent::TestRealm(r) => {
                db.progress = None;
                db.test_prep = Some(r);
            }
            DbEvent::Notice(n) => {
                info!("forge: {n}");
                db.notices.push(n);
            }
            DbEvent::Spawns {
                map,
                generation,
                spawns,
            } => {
                loaded.write(SpawnsLoaded {
                    map,
                    generation,
                    spawns,
                });
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The worker thread.

#[derive(Clone)]
struct CreatureTemplate {
    name: String,
    subname: String,
    level_min: u32,
    level_max: u32,
    display_id: u32,
    rank: u32,
    display_scale: f32,
    equipment_id: u32,
    mount_display: u32,
    faction: u32,
    movement_type: u8,
    npc_flags: u32,
}

/// A spawn's `creature_addon` row: overrides of its template.
#[derive(Clone, Copy)]
struct Addon {
    display_id: u32,
    mount_display: i64,
    equipment_id: i64,
    stand_state: u8,
    sheath_state: u8,
}

#[derive(Clone)]
struct GameObjectTemplate {
    name: String,
    kind: u32,
    display_id: u32,
    size: f32,
}

struct Session {
    conn: Conn,
    patch: u32,
    /// The real world database (only read).
    source_db: String,
    setup: SandboxSetup,
    /// The history, once the sandbox is built; edits need it.
    history: Option<History>,
    /// The connection settings (forge's login).
    cfg: DatabaseConfig,
    /// What the connection status says.
    server: String,
    creatures: HashMap<u32, CreatureTemplate>,
    gameobjects: HashMap<u32, GameObjectTemplate>,
    /// `creature_equip_template`: equipment id → item entries (main, off, ranged).
    equipment: HashMap<u32, [u32; 3]>,
    /// `item_template`: entry → (display id, inventory type, sheath).
    items: HashMap<u32, (u32, u8, u8)>,
}

/// The history list's length.
const HISTORY_LIST: usize = 300;

fn worker(rx: Receiver<DbCommand>, tx: Sender<DbEvent>) {
    let mut session: Option<Session> = None;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            DbCommand::Connect(cfg, setup) => {
                session = None;
                match connect(&cfg, setup, &tx) {
                    Ok(s) => session = Some(s),
                    Err(e) => {
                        let _ = tx.send(DbEvent::Failed(e));
                    }
                }
            }
            DbCommand::LoadSpawns { map, generation } => {
                let Some(s) = session.as_mut() else { continue };
                match load_spawns(s, map) {
                    Ok(spawns) => {
                        let _ = tx.send(DbEvent::Spawns {
                            map,
                            generation,
                            spawns,
                        });
                    }
                    Err(e) => {
                        session = None;
                        let _ = tx.send(DbEvent::Failed(format!(
                            "reading map {map}'s spawns: {e} (disconnected; press Connect to retry)"
                        )));
                    }
                }
            }
            DbCommand::BuildSandbox { fresh } => {
                let Some(s) = session.as_mut() else {
                    let _ = tx.send(DbEvent::Notice("Connect to the database first.".into()));
                    continue;
                };
                if let Err(e) = build_sandbox(s, &tx, fresh) {
                    let _ = tx.send(DbEvent::Notice(format!("Building the sandbox failed: {e}")));
                    // A failed build leaves no usable sandbox; forge keeps showing the real data.
                    s.history = None;
                    let _ = tx.send(DbEvent::Sandbox(SandboxState::Missing));
                }
            }
            DbCommand::Delete { kind, guids, label } => {
                let Some(s) = session.as_mut() else { continue };
                let result = delete(s, kind, &guids, &label);
                match result {
                    Ok(n) => {
                        let _ = tx.send(DbEvent::Changed {
                            removed: guids.iter().map(|&g| (kind, g)).collect(),
                            updated: Vec::new(),
                            reload: false,
                            message: format!("{label} ({n} rows). Ctrl+Z undoes it."),
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(format!("{label}: not done. {e}")));
                    }
                }
                send_history(s, &tx);
            }
            DbCommand::MoveSpawn {
                kind,
                guid,
                to,
                with_path,
                label,
            } => {
                let Some(s) = session.as_mut() else { continue };
                let message = match move_spawn(s, kind, guid, &to, with_path, &label) {
                    Ok(0) => format!("{label}: it's already there."),
                    Ok(1) => format!("{label}. Ctrl+Z undoes it."),
                    Ok(n) => format!(
                        "{label}, with {} waypoint(s). Ctrl+Z undoes it.",
                        n - 1
                    ),
                    Err(e) => format!("{label}: not done. {e}"),
                };
                // The spawn as the sandbox has it now, so the view matches (and a failed move
                // goes back).
                let (c, g) = match kind {
                    SpawnKind::Creature => (vec![guid], vec![]),
                    SpawnKind::GameObject => (vec![], vec![guid]),
                };
                let updated = load_spawns_by_guid(s, &c, &g).unwrap_or_default();
                let removed = if updated.is_empty() {
                    vec![(kind, guid)]
                } else {
                    Vec::new()
                };
                let _ = tx.send(DbEvent::Changed {
                    removed,
                    updated,
                    reload: false,
                    message,
                });
                send_history(s, &tx);
            }
            DbCommand::Draft { kind, entry } => {
                let Some(s) = session.as_mut() else { continue };
                let _ = tx.send(DbEvent::Draft(draft_spawn(s, kind, entry)));
            }
            DbCommand::AddSpawn {
                kind,
                entry,
                map,
                at,
            } => {
                let Some(s) = session.as_mut() else { continue };
                let event = match add_spawn(s, kind, entry, map, &at) {
                    Ok(guid) => {
                        let (c, g) = match kind {
                            SpawnKind::Creature => (vec![guid], vec![]),
                            SpawnKind::GameObject => (vec![], vec![guid]),
                        };
                        let updated = load_spawns_by_guid(s, &c, &g).unwrap_or_default();
                        let name = updated.first().map_or(String::new(), |sp| sp.name.clone());
                        DbEvent::Changed {
                            removed: Vec::new(),
                            updated,
                            reload: false,
                            message: format!("Added {name} (guid {guid}). Ctrl+Z undoes it."),
                        }
                    }
                    Err(e) => DbEvent::Notice(format!("Add spawn: not done. {e}")),
                };
                let _ = tx.send(event);
                send_history(s, &tx);
            }
            DbCommand::LoadQuestCatalog => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let quests = crate::quests::list(&mut s.conn, &world, s.patch);
                let items = crate::quests::item_names(&mut s.conn, &world, s.patch);
                match (quests, items) {
                    (Ok(quests), Ok(items)) => {
                        let _ = tx.send(DbEvent::QuestCatalog {
                            quests: Arc::new(quests),
                            items: Arc::new(items),
                        });
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        let _ = tx.send(DbEvent::Notice(format!("Reading the quests: {e}")));
                    }
                }
            }
            DbCommand::LoadQuest(entry) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let q = crate::quests::load(&mut s.conn, &world, s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Quest(q));
            }
            DbCommand::SaveQuest {
                before,
                after,
                starters,
                label,
            } => {
                let Some(s) = session.as_mut() else { continue };
                let entry = before.entry;
                let said = save_quest(s, &before, &after, &starters, &label);
                let ok = said.is_ok();
                let message = match said {
                    Ok(0) => format!("{label}: nothing changed."),
                    Ok(n) => format!("{label} ({n} rows)."),
                    Err(e) => format!("{label}: not saved. {e}"),
                };
                let _ = tx.send(DbEvent::QuestSaved(ok));
                // Read it again: the editor shows what the sandbox has now (or, after a failed
                // save, keeps its edits).
                let world = read_db(s);
                let q = crate::quests::load(&mut s.conn, &world, s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Quest(q));
                if ok {
                    // The test realm counts it as an edit since start.
                    let _ = tx.send(DbEvent::Changed {
                        removed: Vec::new(),
                        updated: Vec::new(),
                        reload: false,
                        message,
                    });
                    if let (Ok(quests), Ok(items)) = (
                        crate::quests::list(&mut s.conn, &world, s.patch),
                        crate::quests::item_names(&mut s.conn, &world, s.patch),
                    ) {
                        let _ = tx.send(DbEvent::QuestCatalog {
                            quests: Arc::new(quests),
                            items: Arc::new(items),
                        });
                    }
                } else {
                    let _ = tx.send(DbEvent::Notice(message));
                }
                send_history(s, &tx);
            }
            DbCommand::LoadCreatureCatalog => {
                let Some(s) = session.as_mut() else { continue };
                send_creature_catalog(s, &tx);
            }
            DbCommand::LoadCreature(entry) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let c = crate::creatures::load(&mut s.conn, &world, s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Creature(c));
            }
            DbCommand::SaveCreature {
                before,
                after,
                lists,
                promotes,
                label,
            } => {
                let Some(s) = session.as_mut() else { continue };
                let entry = before.entry;
                let said = save_creature(s, &before, &after, &lists, &promotes, &label);
                let ok = said.is_ok();
                let message = match said {
                    Ok(0) => format!("{label}: nothing changed."),
                    Ok(n) => format!("{label} ({n} rows)."),
                    Err(e) => format!("{label}: not saved. {e}"),
                };
                let _ = tx.send(DbEvent::CreatureSaved(ok));
                // Read it again: the editor shows what the sandbox has now (or, after a failed
                // save, keeps its edits).
                let world = read_db(s);
                let c = crate::creatures::load(&mut s.conn, &world, s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Creature(c));
                let weapons = lists
                    .iter()
                    .any(|a| a.before.kind.key == crate::lists::EQUIPMENT.key);
                if ok && weapons {
                    // What creatures hold: the templates and every spawn's look (a shared set
                    // dresses others too).
                    reload_templates(s);
                    let _ = tx.send(DbEvent::Templates(Arc::new(template_list(s))));
                    let _ = tx.send(DbEvent::Changed {
                        removed: Vec::new(),
                        updated: Vec::new(),
                        reload: true,
                        message,
                    });
                    send_creature_catalog(s, &tx);
                } else if ok {
                    creature_template_changed(s, &tx, entry, message);
                    send_creature_catalog(s, &tx);
                } else {
                    let _ = tx.send(DbEvent::Notice(message));
                }
                send_history(s, &tx);
            }
            DbCommand::LoadAttached(key, id) => {
                let Some(s) = session.as_mut() else { continue };
                let Some(kind) = crate::lists::kind(key) else { continue };
                let world = read_db(s);
                let l = crate::lists::load(&mut s.conn, &world, &s.source_db, s.patch, kind, id)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Attached(key, id, l));
            }
            DbCommand::ListNames => {
                let Some(s) = session.as_mut() else { continue };
                send_list_names(s, &tx);
            }
            DbCommand::SetListName(key, id, name) => {
                let Some(s) = session.as_mut() else { continue };
                if let Err(e) = crate::lists::set_list_name(&mut s.conn, &s.setup.meta_db, key, id, &name) {
                    let _ = tx.send(DbEvent::Notice(format!("Naming list {id}: {e}")));
                }
                send_list_names(s, &tx);
            }
            DbCommand::ListIndex(key) => {
                let Some(s) = session.as_mut() else { continue };
                let Some(kind) = crate::lists::kind(key) else { continue };
                let world = read_db(s);
                match crate::lists::index(&mut s.conn, &world, s.patch, kind) {
                    Ok(l) => {
                        let _ = tx.send(DbEvent::ListIndex(key, Arc::new(l)));
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(format!("Reading the {}s: {e}", kind.title.to_lowercase())));
                    }
                }
            }
            DbCommand::LoadGoCatalog => {
                let Some(s) = session.as_mut() else { continue };
                send_go_catalog(s, &tx);
            }
            DbCommand::LoadGo(entry) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let g = crate::gameobjects::load(&mut s.conn, &world, s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Go(g));
            }
            DbCommand::LockUsers(id) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                match crate::lock_edit::users(&mut s.conn, &world, id) {
                    Ok(u) => {
                        let _ = tx.send(DbEvent::LockUsers(id, u));
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(format!("Who uses lock {id}: {e}")));
                    }
                }
            }
            DbCommand::SaveGo {
                before,
                after,
                lists,
                lock,
                label,
            } => {
                let Some(s) = session.as_mut() else { continue };
                let entry = before.entry;
                let said = save_go(s, &before, &after, &lists, lock.as_ref(), &label);
                if said.is_ok() && lock.is_some() {
                    send_lock_table(s, &tx);
                }
                let ok = said.is_ok();
                let message = match said {
                    Ok(0) => format!("{label}: nothing changed."),
                    Ok(n) => format!("{label} ({n} rows)."),
                    Err(e) => format!("{label}: not saved. {e}"),
                };
                let _ = tx.send(DbEvent::GoSaved(ok));
                let world = read_db(s);
                let g = crate::gameobjects::load(&mut s.conn, &world, s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Go(g));
                if ok {
                    template_changed(s, &tx, SpawnKind::GameObject, entry, message);
                    send_go_catalog(s, &tx);
                } else {
                    let _ = tx.send(DbEvent::Notice(message));
                }
                send_history(s, &tx);
            }
            DbCommand::NextGoEntry => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                match crate::gameobjects::next_entry(&mut s.conn, &world, &s.source_db) {
                    Ok(e) => {
                        let _ = tx.send(DbEvent::NextGoEntry(e));
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(format!("Next gameobject id: {e}")));
                    }
                }
            }
            DbCommand::AddGo(mut ng) => {
                let Some(s) = session.as_mut() else { continue };
                // The id is always the next free one, read now (the wizard's may be taken).
                let world = read_db(s);
                match crate::gameobjects::next_entry(&mut s.conn, &world, &s.source_db) {
                    Ok(e) => ng.entry = e,
                    Err(e) => {
                        let _ = tx.send(DbEvent::GoAdded(Err(e.to_string())));
                        continue;
                    }
                }
                let label = format!("Add gameobject {} ({})", ng.name.trim(), ng.entry);
                let said = add_go(s, &ng, &label);
                let ok = said.is_ok();
                let _ = tx.send(DbEvent::GoAdded(said.map(|()| ng.entry)));
                if ok {
                    template_changed(s, &tx, SpawnKind::GameObject, ng.entry, format!("{label}."));
                    send_go_catalog(s, &tx);
                }
                send_history(s, &tx);
            }
            DbCommand::PlanGoDelete(entry) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let p = crate::go_delete::plan(&mut s.conn, &world, &s.setup.meta_db, s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::GoDeletePlan(p));
            }
            DbCommand::DeleteGo { entry, with_lists } => {
                let Some(s) = session.as_mut() else { continue };
                let said = delete_go(s, entry, with_lists);
                let ok = said.as_ref().map(|(label, _)| label.clone()).ok();
                let _ = tx.send(DbEvent::GoDeleted(said.map(|(_, kept)| (entry, kept))));
                if let Some(label) = ok {
                    template_changed(s, &tx, SpawnKind::GameObject, entry, format!("{label}."));
                    send_go_catalog(s, &tx);
                }
                send_history(s, &tx);
            }
            DbCommand::LoadItemCatalog => {
                let Some(s) = session.as_mut() else { continue };
                send_item_catalog(s, &tx, true);
            }
            DbCommand::ReloadItemCatalog => {
                let Some(s) = session.as_mut() else { continue };
                send_item_catalog(s, &tx, false);
            }
            DbCommand::LoadItem(entry) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let i = crate::items::load(&mut s.conn, &world, s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Item(i));
            }
            DbCommand::SaveItem {
                before,
                after,
                lists,
                lock,
                label,
            } => {
                let Some(s) = session.as_mut() else { continue };
                let entry = before.entry;
                let said = save_item(s, &before, &after, &lists, lock.as_ref(), &label);
                if said.is_ok() && lock.is_some() {
                    send_lock_table(s, &tx);
                }
                let ok = said.is_ok();
                let message = match said {
                    Ok(0) => format!("{label}: nothing changed."),
                    Ok(n) => format!("{label} ({n} rows)."),
                    Err(e) => format!("{label}: not saved. {e}"),
                };
                let _ = tx.send(DbEvent::ItemSaved(ok));
                let world = read_db(s);
                let i = crate::items::load(&mut s.conn, &world, s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Item(i));
                if ok {
                    item_changed(s, &tx, entry, message);
                    send_item_catalog(s, &tx, false);
                } else {
                    let _ = tx.send(DbEvent::Notice(message));
                }
                send_history(s, &tx);
            }
            DbCommand::NextItemEntry => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                match crate::items::next_entry(&mut s.conn, &world, &s.source_db) {
                    Ok(e) => {
                        let _ = tx.send(DbEvent::NextItemEntry(e));
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(format!("Next item id: {e}")));
                    }
                }
            }
            DbCommand::AddItem(mut ni) => {
                let Some(s) = session.as_mut() else { continue };
                // The id is always the next free one, read now (the wizard's may be taken).
                let world = read_db(s);
                match crate::items::next_entry(&mut s.conn, &world, &s.source_db) {
                    Ok(e) => ni.entry = e,
                    Err(e) => {
                        let _ = tx.send(DbEvent::ItemAdded(Err(e.to_string())));
                        continue;
                    }
                }
                let label = format!("Add item {} ({})", ni.name.trim(), ni.entry);
                let said = add_item(s, &ni, &label);
                let ok = said.is_ok();
                let _ = tx.send(DbEvent::ItemAdded(said.map(|()| ni.entry)));
                if ok {
                    let _ = tx.send(DbEvent::Notice(format!("{label}.")));
                    send_item_catalog(s, &tx, false);
                }
                send_history(s, &tx);
            }
            DbCommand::PlanItemDelete(entry) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let chars = s.setup.characters_db.clone();
                let p = crate::item_delete::plan(
                    &mut s.conn,
                    &world,
                    &s.setup.meta_db,
                    Some(&chars),
                    s.patch,
                    entry,
                )
                .map(Box::new)
                .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::ItemDeletePlan(p));
            }
            DbCommand::LoadDisplayCatalog => {
                let Some(s) = session.as_mut() else { continue };
                send_display_catalog(s, &tx);
            }
            DbCommand::LoadDisplay(id) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let d = crate::displays::load(&mut s.conn, &world, s.patch, &s.setup, id)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Display(d));
            }
            DbCommand::SaveDisplay { before, after, how, label } => {
                let Some(s) = session.as_mut() else { continue };
                let said = match s.history.as_mut() {
                    None => Err("The sandbox isn't ready (Settings › Sandbox).".to_string()),
                    Some(h) => crate::displays::save_as(
                        &mut s.conn,
                        h,
                        &s.setup,
                        &before,
                        &after,
                        &how,
                        &label,
                    )
                    .map_err(|e| e.to_string()),
                };
                let ok = said.is_ok();
                let message = match &said {
                    Ok((0, _)) => format!("{label}: nothing changed."),
                    Ok(_) => format!("{label}."),
                    Err(e) => format!("{label}: not saved. {e}"),
                };
                let id = match &said {
                    Ok((_, id)) => *id,
                    Err(_) => before.id,
                };
                let _ = tx.send(DbEvent::DisplaySaved(ok));
                let world = read_db(s);
                let d = crate::displays::load(&mut s.conn, &world, s.patch, &s.setup, id)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::Display(d));
                if matches!(said, Ok((n, _)) if n > 0) {
                    if matches!(how, crate::displays::SaveAs::JustFor { .. }) {
                        // The creature wears the copy now: its template and spawns change too.
                        reload_templates(s);
                        let _ = tx.send(DbEvent::Templates(Arc::new(template_list(s))));
                    }
                    displays_changed(s, &tx, message);
                } else {
                    let _ = tx.send(DbEvent::Notice(message));
                }
                send_history(s, &tx);
            }
            DbCommand::NextDisplayId => {
                let Some(s) = session.as_mut() else { continue };
                match crate::displays::next_id(&s.setup) {
                    Ok(id) => {
                        let _ = tx.send(DbEvent::NextDisplayId(id));
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(format!("Next display id: {e}")));
                    }
                }
            }
            DbCommand::AddDisplay { base, model, model_label } => {
                let Some(s) = session.as_mut() else { continue };
                let patch = s.patch;
                let said = match s.history.as_mut() {
                    None => Err("The sandbox isn't ready (Settings › Sandbox).".to_string()),
                    Some(h) => crate::displays::new_display(
                        &mut s.conn,
                        h,
                        &s.setup,
                        base,
                        model,
                        patch,
                        &model_label,
                    )
                    .map_err(|e| e.to_string()),
                };
                let ok = said.as_ref().ok().copied();
                let _ = tx.send(DbEvent::DisplayAdded(said));
                if let Some(id) = ok {
                    displays_changed(s, &tx, format!("Add display {id} ({model_label})."));
                }
                send_history(s, &tx);
            }
            DbCommand::DeleteItem { entry, with_lists } => {
                let Some(s) = session.as_mut() else { continue };
                let said = delete_item(s, entry, with_lists);
                let ok = said.as_ref().map(|(label, _)| label.clone()).ok();
                let _ = tx.send(DbEvent::ItemDeleted(said.map(|(_, kept)| (entry, kept))));
                if let Some(label) = ok {
                    let _ = tx.send(DbEvent::Notice(format!("{label}.")));
                    send_item_catalog(s, &tx, false);
                }
                send_history(s, &tx);
            }
            DbCommand::PlanCreatureDelete(entry) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let p = crate::creature_delete::plan(&mut s.conn, &world, &s.setup.meta_db, s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::CreatureDeletePlan(p));
            }
            DbCommand::DeleteCreature { entry, with_lists } => {
                let Some(s) = session.as_mut() else { continue };
                let said = delete_creature(s, entry, with_lists);
                let ok = said.as_ref().map(|(label, _)| label.clone()).ok();
                let _ = tx.send(DbEvent::CreatureDeleted(said.map(|(_, kept)| (entry, kept))));
                if let Some(label) = ok {
                    creature_template_changed(s, &tx, entry, format!("{label}."));
                    send_creature_catalog(s, &tx);
                }
                send_history(s, &tx);
            }
            DbCommand::NextCreatureEntry => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                match crate::creatures::next_creature_entry(&mut s.conn, &world, &s.source_db) {
                    Ok(e) => {
                        let _ = tx.send(DbEvent::NextCreatureEntry(e));
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(format!("Next creature id: {e}")));
                    }
                }
            }
            DbCommand::AddCreature(mut nc) => {
                let Some(s) = session.as_mut() else { continue };
                // The id is always the next free one, read now (the wizard's may be taken).
                let world = read_db(s);
                match crate::creatures::next_creature_entry(&mut s.conn, &world, &s.source_db) {
                    Ok(e) => nc.entry = e,
                    Err(e) => {
                        let _ = tx.send(DbEvent::CreatureAdded(Err(e.to_string())));
                        continue;
                    }
                }
                let label = format!("Add creature {} ({})", nc.name.trim(), nc.entry);
                let said = add_creature(s, &nc, &label);
                let ok = said.is_ok();
                let _ = tx.send(DbEvent::CreatureAdded(said.map(|()| nc.entry)));
                if ok {
                    creature_template_changed(s, &tx, nc.entry, format!("{label}."));
                    send_creature_catalog(s, &tx);
                }
                send_history(s, &tx);
            }
            DbCommand::NextQuestEntry => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                match crate::quests::next_quest_entry(&mut s.conn, &world, &s.source_db) {
                    Ok(e) => {
                        let _ = tx.send(DbEvent::NextQuestEntry(e));
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(format!("Next quest id: {e}")));
                    }
                }
            }
            DbCommand::ItemDrops(items) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let d = crate::quests::drops(&mut s.conn, &world, &items).unwrap_or_default();
                let _ = tx.send(DbEvent::ItemDrops(d));
            }
            DbCommand::LootStats => {
                let Some(s) = session.as_mut() else { continue };
                let world = s.source_db.clone();
                match crate::loot_suggest::read(&mut s.conn, &world, s.patch) {
                    Ok(l) => {
                        let _ = tx.send(DbEvent::LootStats(Arc::new(l)));
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(format!("Reading the usual loot chances: {e}")));
                    }
                }
            }
            DbCommand::SpawnCounts => {
                let Some(s) = session.as_mut() else { continue };
                match spawn_counts(s) {
                    Ok(c) => {
                        let _ = tx.send(DbEvent::SpawnCounts(c));
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(format!("Counting spawns: {e}")));
                    }
                }
            }
            DbCommand::FindSpawn {
                kind,
                entry,
                map,
                pos,
            } => {
                let Some(s) = session.as_mut() else { continue };
                let found = find_spawn(s, kind, entry, map, pos)
                    .map_err(|e| e.to_string())
                    .and_then(|f| f.ok_or_else(|| "it has no spawns".to_string()));
                let _ = tx.send(DbEvent::FoundSpawn(found));
            }
            DbCommand::AddQuest(mut nq) => {
                let Some(s) = session.as_mut() else { continue };
                // The id is always the next free one, read now (the wizard's may be taken).
                let world = read_db(s);
                match crate::quests::next_quest_entry(&mut s.conn, &world, &s.source_db) {
                    Ok(e) => nq.entry = e,
                    Err(e) => {
                        let _ = tx.send(DbEvent::QuestAdded(Err(e.to_string())));
                        continue;
                    }
                }
                let label = format!("Add quest {} ({})", nq.title.trim(), nq.entry);
                let said = add_quest(s, &nq, &label);
                let ok = said.is_ok();
                let _ = tx.send(DbEvent::QuestAdded(said.map(|()| nq.entry)));
                if ok && nq.make_giver {
                    let _ = tx.send(DbEvent::Templates(Arc::new(template_list(s))));
                }
                if ok {
                    let _ = tx.send(DbEvent::Changed {
                        removed: Vec::new(),
                        updated: Vec::new(),
                        reload: false,
                        message: format!("{label}."),
                    });
                    send_quest_catalog(s, &tx);
                }
                send_history(s, &tx);
            }
            DbCommand::PlanQuestDelete(entry) => {
                let Some(s) = session.as_mut() else { continue };
                let world = read_db(s);
                let chars = s.setup.characters_db.clone();
                let p = crate::quest_delete::plan(&mut s.conn, &world, Some(&chars), s.patch, entry)
                    .map(Box::new)
                    .map_err(|e| e.to_string());
                let _ = tx.send(DbEvent::QuestDeletePlan(p));
            }
            DbCommand::DeleteQuest(entry) => {
                let Some(s) = session.as_mut() else { continue };
                let said = delete_quest(s, entry);
                let ok = said.as_ref().ok().cloned();
                let _ = tx.send(DbEvent::QuestDeleted(said.map(|_| entry)));
                if let Some(label) = ok {
                    let _ = tx.send(DbEvent::Notice(format!("{label}.")));
                    // Items that started it start nothing now: both catalogs name them.
                    send_quest_catalog(s, &tx);
                }
                send_history(s, &tx);
            }
            DbCommand::Undo(ids) => turn(session.as_mut(), &ids, false, &tx),
            DbCommand::Redo(ids) => turn(session.as_mut(), &ids, true, &tx),
            DbCommand::UndoLatest | DbCommand::RedoLatest => {
                let redo = matches!(cmd, DbCommand::RedoLatest);
                let Some(s) = session.as_mut() else { continue };
                let Some(h) = s.history.as_ref() else {
                    continue;
                };
                let latest = if redo {
                    h.latest_redoable(&mut s.conn)
                } else {
                    h.latest_applied(&mut s.conn)
                };
                match latest {
                    Ok(Some(id)) => turn(Some(s), &[id], redo, &tx),
                    Ok(None) => {
                        let _ = tx.send(DbEvent::Notice(
                            if redo {
                                "Nothing to redo."
                            } else {
                                "Nothing to undo."
                            }
                            .into(),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(DbEvent::Notice(e.to_string()));
                    }
                }
            }
            DbCommand::RefreshHistory => {
                if let Some(s) = session.as_mut() {
                    send_history(s, &tx);
                }
            }
            DbCommand::PrepareTestRealm {
                reset_characters,
                then_start,
            } => {
                let result = match session.as_mut() {
                    Some(s) => prepare_test_realm(s, reset_characters, then_start, &tx),
                    None => Err(PrepError::Failed("Connect to the database first.".into())),
                };
                let _ = tx.send(DbEvent::TestRealm(result));
            }
            DbCommand::CheckPublish => {
                let Some(s) = session.as_mut() else {
                    let _ = tx.send(DbEvent::Pending(Err("Not connected.".into())));
                    continue;
                };
                send_pending(s, &tx);
            }
            DbCommand::Publish {
                sql_folder,
                picks,
                overwrite,
            } => {
                let Some(s) = session.as_mut() else { continue };
                let said = publish(s, &sql_folder, &picks, &overwrite);
                let _ = tx.send(DbEvent::Notice(match said {
                    Ok(m) => m,
                    Err(e) => format!("Publish: nothing was written. {e}"),
                }));
                send_published(s, &tx);
                send_pending(s, &tx);
            }
            DbCommand::Unpublish { sql_folder, id } => {
                let Some(s) = session.as_mut() else { continue };
                let said = match real_history(s, &sql_folder) {
                    Ok(mut real) => match real.undo(&mut s.conn, id) {
                        Ok(label) => format!(
                            "Unpublished #{id}: {label}. The real server has its rows (and the \
                             SQL folder its files) back; the sandbox still has the change."
                        ),
                        Err(HistoryError::Conflict { blockers, items }) => {
                            let later: Vec<String> =
                                blockers.iter().map(|(b, l)| format!("#{b} {l}")).collect();
                            if later.is_empty() {
                                format!(
                                    "Unpublish #{id}: nothing was written. {items} row(s) or \
                                     file(s) changed on the real server since it was published."
                                )
                            } else {
                                format!(
                                    "Unpublish #{id}: nothing was written. Later publishes \
                                     changed the same rows; unpublish them first: {}.",
                                    later.join(", ")
                                )
                            }
                        }
                        Err(e) => format!("Unpublish #{id}: {e}"),
                    },
                    Err(e) => format!("Unpublish #{id}: {e}"),
                };
                let _ = tx.send(DbEvent::Notice(said));
                send_published(s, &tx);
                send_pending(s, &tx);
            }
            DbCommand::RefreshPublished => {
                if let Some(s) = session.as_mut() {
                    send_published(s, &tx);
                }
            }
        }
    }
}

/// Publish's history, writing to the real world database and `sql_folder`.
fn real_history(s: &Session, sql_folder: &std::path::Path) -> Result<History, String> {
    if s.history.is_none() {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    }
    History::for_publish(
        &s.setup.meta_db,
        &s.source_db,
        sql_folder,
        &s.setup.root.join("store"),
    )
    .map(|h| h.with_real_folders(&s.setup.client_data, s.setup.server_data.as_deref()))
    .map_err(|e| e.to_string())
}

fn send_pending(s: &mut Session, tx: &Sender<DbEvent>) {
    let result = (|| {
        let mut real = real_history(s, &s.setup.sql_folder)?;
        let Some(sandbox) = s.history.as_mut() else {
            return Err("The sandbox isn't ready (Settings › Sandbox).".to_string());
        };
        let (creatures, gameobjects) = (&s.creatures, &s.gameobjects);
        let names = |kind: SpawnKind, entry: u32| match kind {
            SpawnKind::Creature => creatures.get(&entry).map(|t| t.name.clone()),
            SpawnKind::GameObject => gameobjects.get(&entry).map(|t| t.name.clone()),
        };
        crate::publish::pending(&mut s.conn, &s.setup.meta_db, sandbox, &mut real, &names)
            .map_err(|e| e.to_string())
    })();
    let _ = tx.send(DbEvent::Pending(result));
}

fn send_published(s: &mut Session, tx: &Sender<DbEvent>) {
    let Ok(real) = real_history(s, &s.setup.sql_folder) else {
        let _ = tx.send(DbEvent::Published(Vec::new()));
        return;
    };
    match real.list(&mut s.conn, HISTORY_LIST) {
        Ok(list) => {
            let _ = tx.send(DbEvent::Published(list));
        }
        Err(e) => {
            let _ = tx.send(DbEvent::Notice(format!("Reading the publishes: {e}")));
        }
    }
}

fn publish(
    s: &mut Session,
    sql_folder: &std::path::Path,
    picks: &HashSet<String>,
    overwrite: &HashSet<String>,
) -> Result<String, String> {
    let mut real = real_history(s, sql_folder)?;
    let Some(sandbox) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let (creatures, gameobjects) = (&s.creatures, &s.gameobjects);
    let names = |kind: SpawnKind, entry: u32| match kind {
        SpawnKind::Creature => creatures.get(&entry).map(|t| t.name.clone()),
        SpawnKind::GameObject => gameobjects.get(&entry).map(|t| t.name.clone()),
    };
    crate::publish::publish(
        &mut s.conn,
        &s.setup.meta_db,
        sandbox,
        &mut real,
        &s.setup.root.join("store"),
        sql_folder,
        &names,
        picks,
        overwrite,
    )
    .map_err(|e| e.to_string())
}

fn send_history(s: &mut Session, tx: &Sender<DbEvent>) {
    let Some(h) = s.history.as_ref() else {
        let _ = tx.send(DbEvent::History(Vec::new()));
        return;
    };
    match h.list(&mut s.conn, HISTORY_LIST) {
        Ok(list) => {
            let _ = tx.send(DbEvent::History(list));
        }
        Err(e) => {
            let _ = tx.send(DbEvent::Notice(format!("Reading the history: {e}")));
        }
    }
}

/// Delete spawns through the history; returns the number of rows removed.
fn delete(s: &mut Session, kind: SpawnKind, guids: &[u32], label: &str) -> Result<usize, String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let items =
        edits::delete_spawns(&mut s.conn, &world, kind, guids).map_err(|e| e.to_string())?;
    if items.is_empty() {
        return Err("those spawns are already gone".into());
    }
    let n = items.len();
    h.record(&mut s.conn, label, Some(edits::DELETE_NOTE), &items)
        .map_err(|e| e.to_string())?;
    Ok(n)
}

/// The database forge reads: the sandbox once it exists, else the real one.
/// Record reads waiting for their answer, per editor.
#[derive(Default, Clone, Copy)]
pub struct Reads {
    pub quest: u32,
    pub creature: u32,
    pub go: u32,
    pub item: u32,
    pub display: u32,
}

fn read_db(s: &Session) -> String {
    s.history
        .as_ref()
        .map_or_else(|| s.source_db.clone(), |h| h.world().to_string())
}

/// Save a quest through the history; returns the number of rows changed (0: nothing to do).
fn save_quest(
    s: &mut Session,
    before: &QuestRecord,
    after: &Record,
    starters: &[u32],
    label: &str,
) -> Result<usize, String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let items = crate::quests::save_items(h, &mut s.conn, before, after, starters)
        .map_err(|e| e.to_string())?;
    if items.is_empty() {
        return Ok(0);
    }
    let n = items.len();
    h.record(&mut s.conn, label, None, &items).map_err(|e| match e {
        HistoryError::Other(m) if m.contains("changed while") => {
            "the quest changed in the sandbox since it was opened (an undo or redo?). \
             Revert to read it again."
                .to_string()
        }
        e => e.to_string(),
    })?;
    Ok(n)
}

/// The names of shared lists, to the app.
fn send_list_names(s: &mut Session, tx: &Sender<DbEvent>) {
    match crate::lists::list_names(&mut s.conn, &s.setup.meta_db) {
        Ok(n) => {
            let _ = tx.send(DbEvent::ListNames(Arc::new(n)));
        }
        Err(e) => {
            let _ = tx.send(DbEvent::Notice(format!("Reading the list names: {e}")));
        }
    }
}

/// Save a creature (and the lists edited with it) through the history as one entry; returns
/// the number of rows changed (0: nothing to do).
fn save_creature(
    s: &mut Session,
    before: &crate::creatures::CreatureRecord,
    after: &Record,
    lists: &[crate::creatures::AttachedSave],
    promotes: &[crate::lists::Promote],
    label: &str,
) -> Result<usize, String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let mut items = Vec::new();
    items.extend(
        crate::creatures::save_all(
            h,
            &mut s.conn,
            &world,
            &s.source_db,
            s.patch,
            before,
            &after,
            lists,
            promotes,
        )
        .map_err(|e| e.to_string())?,
    );
    if items.is_empty() {
        return Ok(0);
    }
    let n = items.len();
    h.record(&mut s.conn, label, None, &items).map_err(|e| match e {
        HistoryError::Other(m) if m.contains("changed while") => {
            "the creature changed in the sandbox since it was opened (an undo or redo?). \
             Revert to read it again."
                .to_string()
        }
        e => e.to_string(),
    })?;
    Ok(n)
}

/// Add a creature from the wizard through the history.
fn add_creature(
    s: &mut Session,
    nc: &crate::creatures::NewCreature,
    label: &str,
) -> Result<(), String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let items = crate::creatures::new_creature(&mut s.conn, &world, &s.source_db, nc)
        .map_err(|e| e.to_string())?;
    let h = s.history.as_mut().expect("checked above");
    h.record(&mut s.conn, label, None, &items)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Save a gameobject through the history; returns the number of rows changed (0: nothing).
fn save_go(
    s: &mut Session,
    before: &crate::gameobjects::GoRecord,
    after: &Record,
    lists: &[crate::lists::AttachedSave],
    lock: Option<&crate::lock_edit::LockSave>,
    label: &str,
) -> Result<usize, String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let mut after = after.clone();
    let mut items = Vec::new();
    if let Some(l) = lock {
        let (_, its) = crate::lock_edit::save_items(h, &s.setup, l, &mut after).map_err(|e| e.to_string())?;
        items.extend(its);
    }
    items.extend(
        crate::gameobjects::save_all(h, &mut s.conn, &world, &s.source_db, s.patch, before, &after, lists)
            .map_err(|e| e.to_string())?,
    );
    if items.is_empty() {
        return Ok(0);
    }
    let n = items.len();
    h.record(&mut s.conn, label, None, &items).map_err(|e| match e {
        HistoryError::Other(m) if m.contains("changed while") => {
            "the gameobject changed in the sandbox since it was opened (an undo or redo?). \
             Revert to read it again."
                .to_string()
        }
        e => e.to_string(),
    })?;
    Ok(n)
}

/// Add a gameobject from the wizard through the history.
/// Delete a creature through the history (the plan read again now); returns the entry's
/// label and the shared lists it kept.
fn delete_creature(s: &mut Session, entry: u32, with_lists: bool) -> Result<(String, Vec<String>), String> {
    let Some(h) = s.history.as_ref() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let plan = crate::creature_delete::plan(&mut s.conn, &world, &s.setup.meta_db, s.patch, entry)
        .map_err(|e| e.to_string())?;
    let items = crate::creature_delete::items(&mut s.conn, &world, &plan, with_lists)
        .map_err(|e| e.to_string())?;
    let label = format!(
        "Delete creature {} ({entry}){}",
        plan.name.trim(),
        if with_lists { " and its lists" } else { "" }
    );
    let h = s.history.as_mut().expect("checked above");
    h.record(&mut s.conn, &label, None, &items).map_err(|e| e.to_string())?;
    let kept = if with_lists {
        plan.kept()
    } else {
        plan.lists.iter().map(|l| format!("{}: kept (Just the creature)", l.title)).collect()
    };
    Ok((label, kept))
}

/// The quest list and item names again (a quest was added or deleted).
fn send_quest_catalog(s: &mut Session, tx: &Sender<DbEvent>) {
    let world = read_db(s);
    if let (Ok(quests), Ok(items)) = (
        crate::quests::list(&mut s.conn, &world, s.patch),
        crate::quests::item_names(&mut s.conn, &world, s.patch),
    ) {
        let _ = tx.send(DbEvent::QuestCatalog { quests: Arc::new(quests), items: Arc::new(items) });
    }
}

/// Delete a quest through the history (the plan read again now); returns the entry's label.
fn delete_quest(s: &mut Session, entry: u32) -> Result<String, String> {
    let Some(h) = s.history.as_ref() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let plan = crate::quest_delete::plan(&mut s.conn, &world, None, s.patch, entry).map_err(|e| e.to_string())?;
    let items = crate::quest_delete::items(&mut s.conn, &world, &plan).map_err(|e| e.to_string())?;
    let label = format!("Delete quest {} ({entry})", plan.name.trim());
    let h = s.history.as_mut().expect("checked above");
    h.record(&mut s.conn, &label, None, &items).map_err(|e| e.to_string())?;
    Ok(label)
}

/// Delete a gameobject through the history (the plan read again now); returns the entry's
/// label and the shared lists it kept.
fn delete_go(s: &mut Session, entry: u32, with_lists: bool) -> Result<(String, Vec<String>), String> {
    let Some(h) = s.history.as_ref() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let plan = crate::go_delete::plan(&mut s.conn, &world, &s.setup.meta_db, s.patch, entry)
        .map_err(|e| e.to_string())?;
    let items = crate::go_delete::items(&mut s.conn, &world, &plan, with_lists)
        .map_err(|e| e.to_string())?;
    let label = format!(
        "Delete gameobject {} ({entry}){}",
        plan.name.trim(),
        if with_lists { " and its lists" } else { "" }
    );
    let h = s.history.as_mut().expect("checked above");
    h.record(&mut s.conn, &label, None, &items).map_err(|e| e.to_string())?;
    let kept = if with_lists {
        plan.kept()
    } else {
        plan.lists.iter().map(|l| format!("{}: kept (Just the object)", l.title)).collect()
    };
    Ok((label, kept))
}

/// Delete an item through the history (the plan read again now); returns the entry's label
/// and the shared lists it kept. Lock keys are the editor's check (Lock.dbc).
fn delete_item(s: &mut Session, entry: u32, with_lists: bool) -> Result<(String, Vec<String>), String> {
    let Some(h) = s.history.as_ref() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let plan = crate::item_delete::plan(&mut s.conn, &world, &s.setup.meta_db, None, s.patch, entry)
        .map_err(|e| e.to_string())?;
    let items = crate::item_delete::items(&mut s.conn, &world, &plan, with_lists)
        .map_err(|e| e.to_string())?;
    let label = format!(
        "Delete item {} ({entry}){}",
        plan.name.trim(),
        if with_lists { " and its lists" } else { "" }
    );
    let h = s.history.as_mut().expect("checked above");
    h.record(&mut s.conn, &label, None, &items).map_err(|e| e.to_string())?;
    let kept = if with_lists {
        plan.kept()
    } else {
        plan.lists.iter().map(|l| format!("{}: kept (Just the item)", l.title)).collect()
    };
    Ok((label, kept))
}

fn add_go(s: &mut Session, ng: &crate::gameobjects::NewGo, label: &str) -> Result<(), String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let items = crate::gameobjects::new_gameobject(&mut s.conn, &world, &s.source_db, ng)
        .map_err(|e| e.to_string())?;
    let h = s.history.as_mut().expect("checked above");
    h.record(&mut s.conn, label, None, &items)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Save an item through the history; returns the number of rows changed (0: nothing).
fn save_item(
    s: &mut Session,
    before: &crate::items::ItemRecord,
    after: &Record,
    lists: &[crate::lists::AttachedSave],
    lock: Option<&crate::lock_edit::LockSave>,
    label: &str,
) -> Result<usize, String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let mut after = after.clone();
    let mut items = Vec::new();
    if let Some(l) = lock {
        let (_, its) = crate::lock_edit::save_items(h, &s.setup, l, &mut after).map_err(|e| e.to_string())?;
        items.extend(its);
    }
    items.extend(
        crate::items::save_all(h, &mut s.conn, &world, &s.source_db, s.patch, before, &after, lists)
            .map_err(|e| e.to_string())?,
    );
    if items.is_empty() {
        return Ok(0);
    }
    let n = items.len();
    h.record(&mut s.conn, label, None, &items).map_err(|e| match e {
        HistoryError::Other(m) if m.contains("changed while") => {
            "the item changed in the sandbox since it was opened (an undo or redo?). Revert to \
             read it again."
                .to_string()
        }
        e => e.to_string(),
    })?;
    Ok(n)
}

/// Add an item from the wizard through the history.
fn add_item(s: &mut Session, ni: &crate::items::NewItem, label: &str) -> Result<(), String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let items = crate::items::new_item(&mut s.conn, &world, &s.source_db, ni).map_err(|e| e.to_string())?;
    let h = s.history.as_mut().expect("checked above");
    h.record(&mut s.conn, label, None, &items).map_err(|e| e.to_string())?;
    Ok(())
}

/// Every item's summary (and, the first time, the display icons); then the item names the
/// other editors use (the quest catalog), when they've been read.
fn send_item_catalog(s: &mut Session, tx: &Sender<DbEvent>, displays: bool) {
    let world = read_db(s);
    let icons = if displays {
        crate::items::display_icons(&mut s.conn, &world).unwrap_or_default()
    } else {
        Vec::new()
    };
    match crate::items::list(&mut s.conn, &world, s.patch) {
        Ok(items) => {
            let _ = tx.send(DbEvent::ItemCatalog {
                items: Arc::new(items),
                displays: Arc::new(icons),
            });
        }
        Err(e) => {
            let _ = tx.send(DbEvent::Notice(format!("Reading the items: {e}")));
        }
    }
    if !displays {
        if let (Ok(quests), Ok(items)) = (
            crate::quests::list(&mut s.conn, &world, s.patch),
            crate::quests::item_names(&mut s.conn, &world, s.patch),
        ) {
            let _ = tx.send(DbEvent::QuestCatalog {
                quests: Arc::new(quests),
                items: Arc::new(items),
            });
        }
    }
}

/// The display editor's catalog, read again (after a save or an undo too).
fn send_display_catalog(s: &mut Session, tx: &Sender<DbEvent>) {
    let world = read_db(s);
    match crate::displays::catalog(&mut s.conn, &world, s.patch, &s.setup) {
        Ok(c) => {
            let _ = tx.send(DbEvent::DisplayCatalog(Arc::new(c)));
        }
        Err(e) => {
            let _ = tx.send(DbEvent::Notice(format!("Reading the creature displays: {e}")));
        }
    }
}

/// After the sandbox's display tables changed: the world reads its displays again (the whole
/// map re-places), and the display editor's names follow.
/// The sandbox's `Lock.dbc` to the app (the lock boxes and lock names).
fn send_lock_table(s: &mut Session, tx: &Sender<DbEvent>) {
    match crate::lock_edit::table(&s.setup) {
        Ok(t) => {
            let _ = tx.send(DbEvent::LockTable(Arc::new(t)));
        }
        Err(e) => bevy::log::warn!("forge: reading Lock.dbc: {e:#}"),
    }
}

fn displays_changed(s: &mut Session, tx: &Sender<DbEvent>, message: String) {
    let _ = tx.send(DbEvent::DisplaysChanged);
    send_lock_table(s, tx);
    let _ = tx.send(DbEvent::Changed {
        removed: Vec::new(),
        updated: Vec::new(),
        reload: true,
        message,
    });
    send_display_catalog(s, tx);
}

/// Whether these entries changed the creature display tables.
fn touches_displays(s: &mut Session, ids: &[u64]) -> bool {
    let Some(h) = s.history.as_ref() else { return false };
    ids.iter().any(|&id| {
        h.entry_files(&mut s.conn, id)
            .is_ok_and(|f| f.iter().any(|p| crate::display_dbc::is_display_file(p)))
    })
}

/// Whether creatures hold this item (`creature_equip_template`): a change re-dresses them.
fn item_dresses(conn: &mut mysql::Conn, world: &str, entry: u32) -> bool {
    conn.exec_first::<u64, _, _>(
        format!(
            "SELECT COUNT(*) FROM {}.`creature_equip_template` WHERE ? IN (`item1`, `item2`, `item3`)",
            q(world)
        ),
        (entry,),
    )
    .ok()
    .flatten()
    .is_some_and(|n| n > 0)
}

/// After an item's rows changed: the NPC weapons in memory follow, and the map is read again
/// when creatures hold it; else just the message.
fn item_changed(s: &mut Session, tx: &Sender<DbEvent>, entry: u32, message: String) {
    let world = read_db(s);
    let dresses = item_dresses(&mut s.conn, &world, entry);
    if dresses {
        reload_templates(s);
        let _ = tx.send(DbEvent::Templates(Arc::new(template_list(s))));
    }
    let _ = tx.send(DbEvent::Changed {
        removed: Vec::new(),
        updated: Vec::new(),
        reload: dresses,
        message,
    });
}

fn send_go_catalog(s: &mut Session, tx: &Sender<DbEvent>) {
    let world = read_db(s);
    match crate::gameobjects::list(&mut s.conn, &world, s.patch) {
        Ok(c) => {
            let _ = tx.send(DbEvent::GoCatalog(Arc::new(c)));
        }
        Err(e) => {
            let _ = tx.send(DbEvent::Notice(format!("Reading the gameobjects: {e}")));
        }
    }
}

fn send_creature_catalog(s: &mut Session, tx: &Sender<DbEvent>) {
    let world = read_db(s);
    match crate::creatures::list(&mut s.conn, &world, s.patch) {
        Ok(c) => {
            let _ = tx.send(DbEvent::CreatureCatalog(Arc::new(c)));
        }
        Err(e) => {
            let _ = tx.send(DbEvent::Notice(format!("Reading the creatures: {e}")));
        }
    }
}

/// Read the templates in memory again (looks, names, equipment), after an edit to them.
fn reload_templates(s: &mut Session) {
    if let Ok(c) = load_creature_templates(&mut s.conn, s.patch) {
        s.creatures = c;
    }
    if let Ok(g) = load_gameobject_templates(&mut s.conn, s.patch) {
        s.gameobjects = g;
    }
    if let Ok(e) = load_equipment(&mut s.conn, s.patch) {
        s.equipment = e;
    }
    if let Ok(i) = load_items(&mut s.conn, s.patch) {
        s.items = i;
    }
}

/// A creature template changed: the templates are read again (the app gets the list), and that
/// creature's spawns are read again, so they show the new look and name.
fn creature_template_changed(s: &mut Session, tx: &Sender<DbEvent>, entry: u32, message: String) {
    template_changed(s, tx, SpawnKind::Creature, entry, message);
}

/// A creature or gameobject template changed: the templates are read again (the app gets the
/// list), and its spawns are read again, so they show the new look and name.
fn template_changed(
    s: &mut Session,
    tx: &Sender<DbEvent>,
    kind: SpawnKind,
    entry: u32,
    message: String,
) {
    reload_templates(s);
    let _ = tx.send(DbEvent::Templates(Arc::new(template_list(s))));
    let world = read_db(s);
    let table = match kind {
        SpawnKind::Creature => "creature",
        SpawnKind::GameObject => "gameobject",
    };
    let guids: Vec<u32> = s
        .conn
        .exec(
            format!("SELECT `guid` FROM {}.`{table}` WHERE `id` = ?", q(&world)),
            (entry,),
        )
        .unwrap_or_default();
    let read = if guids.len() > IN_PLACE_LIMIT {
        None
    } else if kind == SpawnKind::Creature {
        load_spawns_by_guid(s, &guids, &[]).ok()
    } else {
        load_spawns_by_guid(s, &[], &guids).ok()
    };
    let _ = tx.send(match read {
        Some(updated) => DbEvent::Changed {
            removed: Vec::new(),
            updated,
            reload: false,
            message,
        },
        None => DbEvent::Changed {
            removed: Vec::new(),
            updated: Vec::new(),
            reload: true,
            message,
        },
    });
}

/// Add a quest from the wizard through the history.
fn add_quest(s: &mut Session, nq: &crate::quests::NewQuest, label: &str) -> Result<(), String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let items = crate::quests::new_quest(&mut s.conn, &world, &s.source_db, s.patch, nq)
        .map_err(|e| e.to_string())?;
    let h = s.history.as_mut().expect("checked above");
    h.record(&mut s.conn, label, None, &items)
        .map_err(|e| e.to_string())?;
    // The templates in memory follow the flag it may have set.
    if nq.make_giver {
        for (object, id) in [nq.giver, nq.ender] {
            if let (false, Some(t)) = (object, s.creatures.get_mut(&id)) {
                t.npc_flags |= crate::quests::QUESTGIVER_FLAG as u32;
            }
        }
    }
    Ok(())
}

/// Move a spawn through the history; returns the number of rows changed (0: nothing to do).
fn move_spawn(
    s: &mut Session,
    kind: SpawnKind,
    guid: u32,
    to: &edits::Placement,
    with_path: bool,
    label: &str,
) -> Result<usize, String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let world = h.world().to_string();
    let items = edits::move_spawn(&mut s.conn, &world, kind, guid, to, with_path)
        .map_err(|e| e.to_string())?;
    if items.is_empty() {
        return Ok(0);
    }
    let n = items.len();
    h.record(&mut s.conn, label, None, &items)
        .map_err(|e| e.to_string())?;
    Ok(n)
}

/// Past this many spawns, an undo or redo reads the whole map again instead of each spawn.
const IN_PLACE_LIMIT: usize = 3000;

/// The spawns these entries touch (their own rows, or rows on their guid that change how they
/// look), or `None` when there are too many to read one by one.
fn touched_spawns(s: &mut Session, ids: &[u64]) -> Option<(Vec<u32>, Vec<u32>)> {
    let world = s.history.as_ref()?.world().to_string();
    let h = s.history.as_ref()?;
    let mut creatures: HashSet<u32> = HashSet::new();
    let mut gameobjects: HashSet<u32> = HashSet::new();
    let mut templates: HashSet<u32> = HashSet::new();
    let mut go_templates: HashSet<u32> = HashSet::new();
    for &id in ids {
        let rows = h.entry_rows(&mut s.conn, id).ok()?;
        for (table, key) in rows {
            let first = serde_json::from_str::<serde_json::Value>(&key)
                .ok()
                .and_then(|j| j.get(0).cloned())
                .and_then(|j| crate::history::json_to_cell(&j).ok())
                .and_then(|v| mysql::from_value_opt::<u32>(v).ok());
            // An item creatures hold re-dresses them: read the map.
            if table == "item_template" {
                if first.is_none_or(|e| item_dresses(&mut s.conn, &world, e)) {
                    return None;
                }
                continue;
            }
            let set = match table.as_str() {
                "creature" | "creature_addon" => &mut creatures,
                "gameobject" => &mut gameobjects,
                // A template: its spawns (by entry, the key's first value).
                "creature_template" => &mut templates,
                "gameobject_template" => &mut go_templates,
                // An equipment set may dress any number of creatures: read the map.
                "creature_equip_template" => return None,
                _ => continue,
            };
            // A key forge can't read: read the map instead.
            set.insert(first?);
        }
        if creatures.len() + gameobjects.len() > IN_PLACE_LIMIT {
            return None;
        }
    }
    let world = h.world().to_string();
    for (table, entries) in [("creature", templates), ("gameobject", go_templates)] {
        for entry in entries {
            let guids: Vec<u32> = s
                .conn
                .exec(
                    format!("SELECT `guid` FROM {}.`{table}` WHERE `id` = ?", q(&world)),
                    (entry,),
                )
                .ok()?;
            if table == "creature" {
                creatures.extend(guids);
            } else {
                gameobjects.extend(guids);
            }
            if creatures.len() + gameobjects.len() > IN_PLACE_LIMIT {
                return None;
            }
        }
    }
    let mut c: Vec<u32> = creatures.into_iter().collect();
    let mut g: Vec<u32> = gameobjects.into_iter().collect();
    c.sort_unstable();
    g.sort_unstable();
    Some((c, g))
}

/// Whether these entries changed a template's rows (or the equipment sets they name).
fn touches_templates(s: &mut Session, ids: &[u64]) -> bool {
    let Some(h) = s.history.as_ref() else { return false };
    ids.iter().any(|&id| {
        h.entry_rows(&mut s.conn, id).is_ok_and(|rows| {
            rows.iter().any(|(t, _)| {
                matches!(
                    t.as_str(),
                    "creature_template"
                        | "creature_equip_template"
                        | "gameobject_template"
                        | "item_template"
                )
            })
        })
    })
}

/// Undo (or redo) `ids` in order, stopping at the first that can't be.
fn turn(s: Option<&mut Session>, ids: &[u64], redo: bool, tx: &Sender<DbEvent>) {
    let Some(s) = s else { return };
    let Some(h) = s.history.as_mut() else { return };
    let mut done = Vec::new();
    let mut turned = Vec::new();
    for &id in ids {
        let result = if redo {
            h.redo(&mut s.conn, id)
        } else {
            h.undo(&mut s.conn, id)
        };
        match result {
            Ok(label) => {
                done.push(label);
                turned.push(id);
            }
            Err(HistoryError::Conflict { blockers, items }) => {
                let label = h
                    .entry_state(&mut s.conn, id)
                    .map(|(_, label)| label)
                    .unwrap_or_else(|_| format!("#{id}"));
                let message = HistoryError::Conflict {
                    blockers: blockers.clone(),
                    items,
                }
                .to_string();
                let _ = tx.send(DbEvent::Conflict(Conflict {
                    redo,
                    id,
                    label,
                    message,
                    blockers,
                }));
                break;
            }
            Err(e) => {
                let _ = tx.send(DbEvent::Notice(format!(
                    "{} #{id}: {e}",
                    if redo { "Redo" } else { "Undo" }
                )));
                break;
            }
        }
    }
    if !done.is_empty() {
        let verb = if redo { "Redid" } else { "Undid" };
        let message = if done.len() == 1 {
            format!("{verb}: {}", done[0])
        } else {
            format!("{verb} {} changes", done.len())
        };
        // The creature display tables: the world reads them again (and the map, below).
        let displays = touches_displays(s, &turned);
        if displays {
            let _ = tx.send(DbEvent::DisplaysChanged);
            send_display_catalog(s, tx);
        }
        // A template among them: the templates in memory follow, before the spawns are read.
        if touches_templates(s, &turned) {
            reload_templates(s);
            let _ = tx.send(DbEvent::Templates(Arc::new(template_list(s))));
        }
        // The spawns the entries touched, read again; too many (or new displays), and the map
        // is read whole.
        let touched = if displays { None } else { touched_spawns(s, &turned) };
        let event = match touched {
            Some((c, g)) => match load_spawns_by_guid(s, &c, &g) {
                Ok(updated) => {
                    let found: HashSet<(SpawnKind, u32)> =
                        updated.iter().map(|sp| (sp.kind, sp.guid)).collect();
                    let removed = c
                        .iter()
                        .map(|&g| (SpawnKind::Creature, g))
                        .chain(g.iter().map(|&g| (SpawnKind::GameObject, g)))
                        .filter(|k| !found.contains(k))
                        .collect();
                    DbEvent::Changed {
                        removed,
                        updated,
                        reload: false,
                        message,
                    }
                }
                Err(_) => DbEvent::Changed {
                    removed: Vec::new(),
                    updated: Vec::new(),
                    reload: true,
                    message,
                },
            },
            None => DbEvent::Changed {
                removed: Vec::new(),
                updated: Vec::new(),
                reload: true,
                message,
            },
        };
        let _ = tx.send(event);
    }
    send_history(s, tx);
}

/// Find the test realm's row and make sure its databases exist.
fn prepare_test_realm(
    s: &mut Session,
    reset_characters: bool,
    then_start: bool,
    tx: &Sender<DbEvent>,
) -> Result<RealmRow, PrepError> {
    if s.history.is_none() {
        return Err(PrepError::Failed(
            "The sandbox isn't ready (Settings › Sandbox).".into(),
        ));
    }
    let name = s.setup.test_realm.clone();
    let row: Option<(u32, u32)> = s
        .conn
        .exec_first(
            "SELECT `id`, `port` FROM `realmd`.`realmlist` WHERE `name` = ?",
            (&name,),
        )
        .map_err(|e| PrepError::NoRealm(format!("forge can't read realmd.realmlist: {e}")))?;
    let Some((id, port)) = row else {
        return Err(PrepError::NoRealm(format!(
            "There is no realm named \"{name}\" in realmd.realmlist."
        )));
    };
    let send = |p: Progress| {
        let _ = tx.send(DbEvent::Progress(p));
    };
    let copies = [
        (
            &s.setup.characters_source,
            &s.setup.characters_db,
            reset_characters,
        ),
        (&s.setup.logs_source, &s.setup.logs_db, false),
    ];
    for (source, target, force) in copies {
        let exists: Option<String> = s
            .conn
            .exec_first(
                "SELECT `SCHEMA_NAME` FROM information_schema.`SCHEMATA` WHERE `SCHEMA_NAME` = ?",
                (target,),
            )
            .map_err(|e| PrepError::Failed(e.to_string()))?;
        if exists.is_none() || force {
            sandbox::clone_db(&mut s.conn, source, target, send).map_err(PrepError::Failed)?;
        }
    }
    // The clone left the connection on its own database; read the sandbox again.
    s.conn
        .query_drop(format!("USE {}", q(&s.setup.world_db)))
        .map_err(|e| PrepError::Failed(e.to_string()))?;
    if reset_characters {
        let _ = tx.send(DbEvent::Notice(format!(
            "Test characters reset: {} is a fresh copy of {}.",
            s.setup.characters_db, s.setup.characters_source
        )));
    }
    Ok(RealmRow {
        id,
        port: port as u16,
        then_start,
    })
}

/// Log in as forge, set up the history, find the sandbox, and read the templates from it (or
/// from the real world database while there is no sandbox).
fn connect(
    cfg: &DatabaseConfig,
    setup: SandboxSetup,
    tx: &Sender<DbEvent>,
) -> Result<Session, String> {
    let mut conn = sandbox::login(cfg)?;
    sandbox::ensure_meta(&mut conn, cfg, &setup)?;
    let built = sandbox::built_at(&mut conn, &setup.meta_db, &setup.world_db)?;
    let ready = built.is_some() && sandbox::folder_ready(&setup);
    let mut s = Session {
        conn,
        patch: cfg.patch,
        source_db: cfg.world_db.clone(),
        setup,
        history: None,
        cfg: cfg.clone(),
        server: String::new(),
        creatures: HashMap::new(),
        gameobjects: HashMap::new(),
        equipment: HashMap::new(),
        items: HashMap::new(),
    };
    if ready {
        let mut h = History::new(&s.setup.meta_db, &s.setup.world_db, &s.setup.root)
            .map_err(|e| e.to_string())?;
        for said in h
            .recover(&mut s.conn)
            .map_err(|e| format!("recovering the history: {e}"))?
        {
            let _ = tx.send(DbEvent::Notice(said));
        }
        s.history = Some(h);
        // A publish cut short is finished too (it writes the real database: only with the grant,
        // so a pending one can only exist where forge has it).
        let mut real = real_history(&s, &s.setup.sql_folder)?;
        for said in real
            .recover(&mut s.conn)
            .map_err(|e| format!("recovering a publish: {e}"))?
        {
            let _ = tx.send(DbEvent::Notice(format!("Publish {said}")));
        }
    }
    let read_db = if ready {
        s.setup.world_db.clone()
    } else {
        s.source_db.clone()
    };
    use_db(&mut s, &read_db)?;
    let _ = tx.send(DbEvent::Sandbox(match built {
        Some(built) if ready => SandboxState::Ready { built },
        _ => SandboxState::Missing,
    }));
    announce(&mut s, tx);
    Ok(s)
}

/// Read from `db` from now on, and (re)load the templates from it.
fn use_db(s: &mut Session, db: &str) -> Result<(), String> {
    s.conn
        .query_drop(format!("USE {}", q(db)))
        .map_err(|e| format!("can't use `{db}`: {e}"))?;
    s.server = format!("{}@{}:{}/{db}", s.cfg.user, s.cfg.host, s.cfg.port);
    s.creatures = load_creature_templates(&mut s.conn, s.patch)
        .map_err(|e| format!("reading creature_template: {e}"))?;
    s.gameobjects = load_gameobject_templates(&mut s.conn, s.patch)
        .map_err(|e| format!("reading gameobject_template: {e}"))?;
    // Equipment is a nicety: a schema difference costs the weapons, not the connection.
    s.equipment = load_equipment(&mut s.conn, s.patch).unwrap_or_else(|e| {
        bevy::log::warn!("forge: reading creature_equip_template: {e}; no NPC weapons");
        HashMap::new()
    });
    s.items = load_items(&mut s.conn, s.patch).unwrap_or_else(|e| {
        bevy::log::warn!("forge: reading item_template: {e}; no NPC weapons");
        HashMap::new()
    });
    Ok(())
}

/// Tell the app the connection is up (again): templates, entrances, history.
fn announce(s: &mut Session, tx: &Sender<DbEvent>) {
    let entrances = load_entrances(&mut s.conn, s.patch).unwrap_or_else(|e| {
        bevy::log::warn!("forge: reading areatrigger_teleport: {e}; no dungeon entrances");
        Vec::new()
    });
    let _ = tx.send(DbEvent::Connected {
        server: s.server.clone(),
        creature_templates: s.creatures.len(),
        gameobject_templates: s.gameobjects.len(),
        entrances,
        templates: Arc::new(template_list(s)),
    });
    send_lock_table(s, tx);
    send_history(s, tx);
}

/// Every template for the picker, by name then entry.
fn template_list(s: &Session) -> Vec<TemplateEntry> {
    let mut out: Vec<TemplateEntry> = s
        .creatures
        .iter()
        .map(|(&entry, t)| TemplateEntry {
            kind: SpawnKind::Creature,
            entry,
            name: t.name.clone(),
            subname: t.subname.clone(),
            level: (t.level_min, t.level_max),
            go_type: 0,
            npc_flags: t.npc_flags,
            name_lc: t.name.to_lowercase(),
        })
        .chain(s.gameobjects.iter().map(|(&entry, t)| TemplateEntry {
            kind: SpawnKind::GameObject,
            entry,
            name: t.name.clone(),
            subname: String::new(),
            level: (0, 0),
            go_type: t.kind,
            npc_flags: 0,
            name_lc: t.name.to_lowercase(),
        }))
        .collect();
    out.sort_by(|a, b| a.name_lc.cmp(&b.name_lc).then(a.entry.cmp(&b.entry)));
    out
}

/// A spawn of this template as it would look placed (guid 0, at the origin), from the same rules
/// as loaded spawns.
fn draft_spawn(s: &Session, kind: SpawnKind, entry: u32) -> Result<Spawn, String> {
    let (c, g): (Vec<CreatureRow>, Vec<GameObjectRow>) = match kind {
        SpawnKind::Creature => {
            let t = s
                .creatures
                .get(&entry)
                .ok_or_else(|| format!("no creature template {entry}"))?;
            let wander = if t.movement_type == 1 { 5.0 } else { 0.0 };
            let respawn = edits::CREATURE_RESPAWN as i64;
            (vec![(0, entry as i64, 0, 0.0, 0.0, 0.0, 0.0, respawn, wander)], vec![])
        }
        SpawnKind::GameObject => {
            if !s.gameobjects.contains_key(&entry) {
                return Err(format!("no gameobject template {entry}"));
            }
            (
                vec![],
                vec![(0, entry as i64, 0, 0.0, 0.0, 0.0, 0.0, 0, 0.0, 0.0, 0.0, 0.0)],
            )
        }
    };
    build_spawns(s, c, g, &HashMap::new())
        .into_iter()
        .next()
        .ok_or_else(|| "nothing to draft".to_string())
}

/// Add a spawn through the history; returns its guid.
fn add_spawn(
    s: &mut Session,
    kind: SpawnKind,
    entry: u32,
    map: u32,
    at: &edits::Placement,
) -> Result<u32, String> {
    let Some(h) = s.history.as_mut() else {
        return Err("The sandbox isn't ready (Settings › Sandbox).".into());
    };
    let movement_type = match kind {
        SpawnKind::Creature => s
            .creatures
            .get(&entry)
            .ok_or_else(|| format!("no creature template {entry}"))?
            .movement_type,
        SpawnKind::GameObject => 0,
    };
    let world = h.world().to_string();
    let guid = edits::next_guid(&mut s.conn, &world, &s.source_db, kind).map_err(|e| e.to_string())?;
    let new = edits::NewSpawn {
        kind,
        entry,
        map,
        at: *at,
        movement_type,
    };
    let items = edits::add_spawn(&mut s.conn, &world, guid, &new).map_err(|e| e.to_string())?;
    let name = match kind {
        SpawnKind::Creature => s.creatures.get(&entry).map(|t| t.name.clone()),
        SpawnKind::GameObject => s.gameobjects.get(&entry).map(|t| t.name.clone()),
    }
    .unwrap_or_else(|| format!("entry {entry}"));
    let what = match kind {
        SpawnKind::Creature => "creature",
        SpawnKind::GameObject => "gameobject",
    };
    let h = s.history.as_mut().expect("checked above");
    h.record(
        &mut s.conn,
        &format!("Add {what} {name} (guid {guid})"),
        None,
        &items,
    )
    .map_err(|e| e.to_string())?;
    Ok(guid)
}

/// Create or rebuild the sandbox: copy the world database, link the data folders, replay the
/// history, then read from the sandbox.
fn build_sandbox(s: &mut Session, tx: &Sender<DbEvent>, fresh: bool) -> Result<(), String> {
    let setup = s.setup.clone();
    sandbox::check_root(&setup)?;
    let _ = tx.send(DbEvent::Sandbox(SandboxState::Building));
    // Read from the real database while the sandbox is being replaced.
    s.history = None;
    s.conn
        .query_drop(format!("USE {}", q(&s.source_db)))
        .map_err(|e| e.to_string())?;
    let source = s.source_db.clone();
    let (h, made, skipped) = sandbox::build(&mut s.conn, &source, &setup, fresh, |p: Progress| {
        let _ = tx.send(DbEvent::Progress(p));
    })?;
    s.history = Some(h);
    use_db(s, &setup.world_db)?;
    let built =
        sandbox::built_at(&mut s.conn, &setup.meta_db, &setup.world_db)?.unwrap_or_default();
    let _ = tx.send(DbEvent::Sandbox(SandboxState::Ready { built }));
    let mut msg =
        "The sandbox is ready: forge now reads and edits it, never the real server.".to_string();
    if fresh {
        msg.push_str(" Started over: the history is empty.");
    }
    if made > 0 {
        msg.push_str(&format!(
            " {made} change(s) from the history were made again."
        ));
    }
    if !skipped.is_empty() {
        msg.push_str(&format!(
            " Skipped (the real data changed under them): {}.",
            skipped.join(", ")
        ));
    }
    let _ = tx.send(DbEvent::Notice(msg));
    announce(s, tx);
    Ok(())
}

/// Every entry's newest row at or below `patch`: rows come in patch order, so the last one read
/// for an entry wins.
type CreatureTemplateRow = (i64, String, String, i64, i64, i64, i64, f64, i64, i64, i64, i64);

fn load_creature_templates(
    conn: &mut Conn,
    patch: u32,
) -> mysql::Result<HashMap<u32, CreatureTemplate>> {
    let rows: Vec<CreatureTemplateRow> = conn.exec(
        "SELECT `entry`, COALESCE(`name`, ''), COALESCE(`subname`, ''), `level_min`, `level_max`, \
                `display_id1`, `rank`, `display_scale1`, `equipment_id`, `mount_display_id`, \
                `faction`, `movement_type` \
         FROM `creature_template` WHERE `patch` <= ? ORDER BY `entry`, `patch`",
        (patch,),
    )?;
    let mut out = HashMap::with_capacity(rows.len());
    for (
        entry,
        name,
        subname,
        level_min,
        level_max,
        display_id,
        rank,
        display_scale,
        equip,
        mount,
        faction,
        movement,
    ) in rows
    {
        out.insert(
            entry as u32,
            CreatureTemplate {
                name,
                subname,
                level_min: level_min as u32,
                level_max: level_max as u32,
                display_id: display_id as u32,
                rank: rank as u32,
                display_scale: display_scale as f32,
                equipment_id: equip.max(0) as u32,
                mount_display: mount.max(0) as u32,
                faction: faction.max(0) as u32,
                movement_type: movement.clamp(0, 255) as u8,
                npc_flags: 0,
            },
        );
    }
    // A row reads 12 columns at most: the flags come apart, newest row at or below `patch`.
    let flags: Vec<(i64, i64)> = conn.exec(
        "SELECT `entry`, `npc_flags` FROM `creature_template` WHERE `patch` <= ? \
         ORDER BY `entry`, `patch`",
        (patch,),
    )?;
    for (entry, f) in flags {
        if let Some(t) = out.get_mut(&(entry as u32)) {
            t.npc_flags = f.max(0) as u32;
        }
    }
    Ok(out)
}

fn load_gameobject_templates(
    conn: &mut Conn,
    patch: u32,
) -> mysql::Result<HashMap<u32, GameObjectTemplate>> {
    let rows: Vec<(i64, i64, i64, String, f64)> = conn.exec(
        "SELECT `entry`, `type`, `displayId`, COALESCE(`name`, ''), `size` \
         FROM `gameobject_template` WHERE `patch` <= ? ORDER BY `entry`, `patch`",
        (patch,),
    )?;
    let mut out = HashMap::with_capacity(rows.len());
    for (entry, kind, display_id, name, size) in rows {
        out.insert(
            entry as u32,
            GameObjectTemplate {
                name,
                kind: kind as u32,
                display_id: display_id as u32,
                size: size as f32,
            },
        );
    }
    Ok(out)
}

/// Every `areatrigger_teleport` row's target, the newest row at or below `patch` per trigger,
/// sorted by map then name.
fn load_entrances(conn: &mut Conn, patch: u32) -> mysql::Result<Vec<Entrance>> {
    let rows: Vec<(i64, String, i64, f64, f64, f64)> = conn.exec(
        "SELECT `id`, COALESCE(`name`, ''), `target_map`, `target_position_x`, \
                `target_position_y`, `target_position_z` \
         FROM `areatrigger_teleport` WHERE `patch` <= ? ORDER BY `id`, `patch`",
        (patch,),
    )?;
    let mut by_id: HashMap<i64, Entrance> = HashMap::new();
    for (id, name, map, x, y, z) in rows {
        by_id.insert(
            id,
            Entrance {
                name,
                map: map.max(0) as u32,
                pos: [x as f32, y as f32, z as f32],
            },
        );
    }
    let mut out: Vec<Entrance> = by_id.into_values().collect();
    out.sort_by(|a, b| a.map.cmp(&b.map).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

/// Equipment id → its first row's items (vmangos picks among rows by probability; the viewer
/// shows the likeliest).
fn load_equipment(conn: &mut Conn, patch: u32) -> mysql::Result<HashMap<u32, [u32; 3]>> {
    let rows: Vec<(i64, i64, i64, i64)> = conn.exec(
        "SELECT `entry`, `item1`, `item2`, `item3` FROM `creature_equip_template` \
         WHERE ? BETWEEN `patch_min` AND `patch_max` ORDER BY `entry`, `probability` DESC",
        (patch,),
    )?;
    let mut out = HashMap::with_capacity(rows.len());
    for (entry, a, b, c) in rows {
        out.entry(entry as u32)
            .or_insert([a.max(0) as u32, b.max(0) as u32, c.max(0) as u32]);
    }
    Ok(out)
}

/// Item entry → (display id, inventory type, sheath), the newest row at or below `patch`.
fn load_items(conn: &mut Conn, patch: u32) -> mysql::Result<HashMap<u32, (u32, u8, u8)>> {
    let rows: Vec<(i64, i64, i64, i64)> = conn.exec(
        "SELECT `entry`, `display_id`, `inventory_type`, `sheath` FROM `item_template` \
         WHERE `patch` <= ? ORDER BY `entry`, `patch`",
        (patch,),
    )?;
    let mut out = HashMap::with_capacity(rows.len());
    for (entry, display, inv, sheath) in rows {
        out.insert(
            entry as u32,
            (display.max(0) as u32, inv.max(0) as u8, sheath.max(0) as u8),
        );
    }
    Ok(out)
}

/// The map's `creature_addon` rows by guid; none if the table differs from what forge expects.
fn load_addons(conn: &mut Conn, map: u32) -> HashMap<u32, Addon> {
    read_addons(
        conn,
        "JOIN `creature` c ON c.`guid` = a.`guid` WHERE c.`map` = ?",
        vec![map.into()],
    )
}

/// `creature_addon` rows (`a`) picked by `filter`.
fn read_addons(conn: &mut Conn, filter: &str, params: Vec<mysql::Value>) -> HashMap<u32, Addon> {
    let rows: mysql::Result<Vec<(i64, i64, i64, i64, i64, i64)>> = conn.exec(
        format!(
            "SELECT a.`guid`, a.`display_id`, a.`mount_display_id`, a.`equipment_id`, \
                    a.`stand_state`, a.`sheath_state` FROM `creature_addon` a {filter}"
        ),
        params,
    );
    match rows {
        Ok(rows) => rows
            .into_iter()
            .map(|(guid, display, mount, equip, stand, sheath)| {
                (
                    guid as u32,
                    Addon {
                        display_id: display.max(0) as u32,
                        mount_display: mount,
                        equipment_id: equip,
                        stand_state: stand.clamp(0, 255) as u8,
                        sheath_state: sheath.clamp(0, 255) as u8,
                    },
                )
            })
            .collect(),
        Err(e) => {
            bevy::log::warn!("forge: reading creature_addon: {e}; spawns use template defaults");
            HashMap::new()
        }
    }
}

/// A creature's held items from an equipment id.
fn equip_items(s: &Session, equipment_id: u32) -> [EquipItem; 3] {
    let mut out = [EquipItem::default(); 3];
    let Some(entries) = s.equipment.get(&equipment_id) else {
        return out;
    };
    for (slot, &entry) in entries.iter().enumerate() {
        if let Some(&(display, inv_type, sheath)) = s.items.get(&entry) {
            out[slot] = EquipItem {
                display,
                entry,
                inv_type,
                sheath,
            };
        }
    }
    out
}

/// Spawns per template (in this patch), for the editors' Go to buttons.
#[derive(Clone, Default)]
pub struct SpawnCounts {
    pub creatures: Arc<HashMap<u32, u32>>,
    pub objects: Arc<HashMap<u32, u32>>,
}

impl SpawnCounts {
    pub fn get(&self, kind: SpawnKind, entry: u32) -> u32 {
        let map = match kind {
            SpawnKind::Creature => &self.creatures,
            SpawnKind::GameObject => &self.objects,
        };
        map.get(&entry).copied().unwrap_or(0)
    }
}

/// A spawn to go to ([`DbCommand::FindSpawn`]).
#[derive(Clone, Debug)]
pub struct FoundSpawn {
    pub kind: SpawnKind,
    pub entry: u32,
    pub map: u32,
    pub pos: [f32; 3],
}

fn spawn_counts(s: &mut Session) -> mysql::Result<SpawnCounts> {
    let world = q(&read_db(s));
    let patch = s.patch;
    let mut count = |table: &str| -> mysql::Result<Arc<HashMap<u32, u32>>> {
        let rows: Vec<(u32, u32)> = s.conn.exec(
            format!(
                "SELECT `id`, COUNT(*) FROM {world}.{table} \
                 WHERE `patch_min` <= ? AND `patch_max` >= ? GROUP BY `id`"
            ),
            (patch, patch),
        )?;
        Ok(Arc::new(rows.into_iter().collect()))
    };
    Ok(SpawnCounts {
        creatures: count("`creature`")?,
        objects: count("`gameobject`")?,
    })
}

/// The spawn of `entry` nearest to `pos` on `map`; with none there, the lowest guid anywhere.
fn find_spawn(
    s: &mut Session,
    kind: SpawnKind,
    entry: u32,
    map: u32,
    pos: [f32; 3],
) -> mysql::Result<Option<FoundSpawn>> {
    let world = q(&read_db(s));
    let table = match kind {
        SpawnKind::Creature => "`creature`",
        SpawnKind::GameObject => "`gameobject`",
    };
    let [x, y, z] = pos.map(f64::from);
    let row: Option<(u32, f32, f32, f32)> = s.conn.exec_first(
        format!(
            "SELECT `map`, `position_x`, `position_y`, `position_z` FROM {world}.{table} \
             WHERE `id` = ? AND `patch_min` <= ? AND `patch_max` >= ? \
             ORDER BY `map` <> ?, \
             POW(`position_x` - ?, 2) + POW(`position_y` - ?, 2) + POW(`position_z` - ?, 2), \
             `guid` LIMIT 1"
        ),
        (entry, s.patch, s.patch, map, x, y, z),
    )?;
    Ok(row.map(|(map, px, py, pz)| FoundSpawn {
        kind,
        entry,
        map,
        pos: [px, py, pz],
    }))
}

fn load_spawns(s: &mut Session, map: u32) -> mysql::Result<Vec<Spawn>> {
    let patch = s.patch;
    let creatures: Vec<CreatureRow> = s.conn.exec(
        format!("{CREATURE_SELECT} WHERE `map` = ? AND `patch_min` <= ? AND `patch_max` >= ?"),
        (map, patch, patch),
    )?;
    let gameobjects: Vec<GameObjectRow> = s.conn.exec(
        format!("{GAMEOBJECT_SELECT} WHERE `map` = ? AND `patch_min` <= ? AND `patch_max` >= ?"),
        (map, patch, patch),
    )?;
    let addons = load_addons(&mut s.conn, map);
    Ok(build_spawns(s, creatures, gameobjects, &addons))
}

/// These spawns as they are now (any map); a guid that is gone, or outside the patch, is left
/// out.
fn load_spawns_by_guid(
    s: &mut Session,
    creatures: &[u32],
    gameobjects: &[u32],
) -> mysql::Result<Vec<Spawn>> {
    let patch = s.patch;
    let mut crows: Vec<CreatureRow> = Vec::new();
    let mut grows: Vec<GameObjectRow> = Vec::new();
    let mut addons = HashMap::new();
    for chunk in creatures.chunks(500) {
        let list = vec!["?"; chunk.len()].join(", ");
        let mut params: Vec<mysql::Value> = chunk.iter().map(|&g| g.into()).collect();
        params.push(patch.into());
        params.push(patch.into());
        crows.extend(s.conn.exec::<CreatureRow, _, _>(
            format!(
                "{CREATURE_SELECT} WHERE `guid` IN ({list}) \
                 AND `patch_min` <= ? AND `patch_max` >= ?"
            ),
            params,
        )?);
        addons.extend(read_addons(
            &mut s.conn,
            &format!("WHERE a.`guid` IN ({list})"),
            chunk.iter().map(|&g| g.into()).collect(),
        ));
    }
    for chunk in gameobjects.chunks(500) {
        let list = vec!["?"; chunk.len()].join(", ");
        let mut params: Vec<mysql::Value> = chunk.iter().map(|&g| g.into()).collect();
        params.push(patch.into());
        params.push(patch.into());
        grows.extend(s.conn.exec::<GameObjectRow, _, _>(
            format!(
                "{GAMEOBJECT_SELECT} WHERE `guid` IN ({list}) \
                 AND `patch_min` <= ? AND `patch_max` >= ?"
            ),
            params,
        )?);
    }
    Ok(build_spawns(s, crows, grows, &addons))
}

type CreatureRow = (i64, i64, i64, f64, f64, f64, f64, i64, f64);
type GameObjectRow = (i64, i64, i64, f64, f64, f64, f64, i64, f64, f64, f64, f64);

const CREATURE_SELECT: &str = "SELECT `guid`, `id`, `map`, `position_x`, `position_y`, \
     `position_z`, `orientation`, `spawntimesecsmin`, `wander_distance` FROM `creature`";
const GAMEOBJECT_SELECT: &str = "SELECT `guid`, `id`, `map`, `position_x`, `position_y`, \
     `position_z`, `orientation`, `spawntimesecsmin`, `rotation0`, `rotation1`, `rotation2`, \
     `rotation3` FROM `gameobject`";

/// Spawn rows joined to their templates and addons.
fn build_spawns(
    s: &Session,
    creatures: Vec<CreatureRow>,
    gameobjects: Vec<GameObjectRow>,
    addons: &HashMap<u32, Addon>,
) -> Vec<Spawn> {
    let mut out = Vec::with_capacity(creatures.len() + gameobjects.len());
    for (guid, entry, map, x, y, z, o, respawn, wander) in creatures {
        let (guid, entry) = (guid as u32, entry as u32);
        let t = s.creatures.get(&entry);
        let addon = addons.get(&guid);
        // The server's precedence (`Creature.cpp`): the addon's display, mount and equipment
        // when it sets them (a negative mount or equipment defers to the template).
        let display_id = addon
            .map(|a| a.display_id)
            .filter(|&d| d != 0)
            .or_else(|| t.map(|t| t.display_id))
            .unwrap_or(0);
        let mount_display = match addon {
            Some(a) if a.mount_display >= 0 => a.mount_display as u32,
            _ => t.map_or(0, |t| t.mount_display),
        };
        let equipment_id = match addon {
            Some(a) if a.equipment_id >= 0 => a.equipment_id as u32,
            _ => t.map_or(0, |t| t.equipment_id),
        };
        let name = t
            .map(|t| t.name.clone())
            .unwrap_or_else(|| format!("<missing template {entry}>"));
        out.push(Spawn {
            kind: SpawnKind::Creature,
            guid,
            entry,
            map: map as u32,
            pos: [x as f32, y as f32, z as f32],
            orientation: o as f32,
            name_lc: name.to_lowercase(),
            name,
            subname: t.map(|t| t.subname.clone()).unwrap_or_default(),
            level: t.map(|t| (t.level_min, t.level_max)).unwrap_or((0, 0)),
            display_id,
            type_or_rank: t.map(|t| t.rank).unwrap_or(0),
            respawn_secs: respawn.max(0) as u32,
            wander: wander as f32,
            scale: t.map(|t| t.display_scale).unwrap_or(0.0),
            rotation: None,
            equip: if equipment_id != 0 {
                equip_items(s, equipment_id)
            } else {
                [EquipItem::default(); 3]
            },
            mount_display,
            stand_state: addon.map_or(0, |a| a.stand_state),
            sheath_state: addon.map_or(1, |a| a.sheath_state),
            faction: t.map_or(0, |t| t.faction),
        });
    }
    for (guid, entry, map, x, y, z, o, respawn, r0, r1, r2, r3) in gameobjects {
        let (guid, entry) = (guid as u32, entry as u32);
        let t = s.gameobjects.get(&entry);
        let name = t
            .map(|t| t.name.clone())
            .unwrap_or_else(|| format!("<missing template {entry}>"));
        out.push(Spawn {
            kind: SpawnKind::GameObject,
            guid,
            entry,
            map: map as u32,
            pos: [x as f32, y as f32, z as f32],
            orientation: o as f32,
            name_lc: name.to_lowercase(),
            name,
            subname: String::new(),
            level: (0, 0),
            display_id: t.map(|t| t.display_id).unwrap_or(0),
            type_or_rank: t.map(|t| t.kind).unwrap_or(0),
            // Negative respawn times mark despawned-until-triggered objects.
            respawn_secs: respawn.max(0) as u32,
            wander: 0.0,
            scale: t.map(|t| t.size).unwrap_or(1.0),
            rotation: Some([r0 as f32, r1 as f32, r2 as f32, r3 as f32]),
            equip: [EquipItem::default(); 3],
            mount_display: 0,
            stand_state: 0,
            sheath_state: 0,
            faction: 0,
        });
    }
    out
}
