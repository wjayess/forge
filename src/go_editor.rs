//! Editors › Gameobjects…: built on the editor template ([`crate::editor_shell`], as the
//! creature editor is): every gameobject on the left (search by id or name), the selected one
//! on the right with its header (name, type), tabs (Basics · What it does · Loot · Quests ·
//! Advanced) and "Find a field". The info card's ✏ Edit opens the selected gameobject here.
//!
//! The pane edits a copy of the object's record ([`crate::gameobjects`]); Save writes the
//! differences, and its loot edited in place ([`crate::creature_drops::loot_box`]), to the
//! sandbox as one history entry, and the world's spawns of it re-place. Leaving with unsaved
//! changes asks first.
//!
//! What `data0` … `data23` mean depends on the type ([`crate::go_types`]): "What it does"
//! shows every one of the type's settings, the rarely used ones under "Other". Changing the
//! type asks first and clears them (they'd mean something else). A gossip menu is an id line
//! that opens the list editor over this window.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::catalog::{Catalogs, Lookup};
use crate::copy::copy_icon;
use crate::db::{Db, SpawnKind};
use crate::editor_shell::{self as shell, Tabs};
use crate::facets::{self, Facet, Shown};
use crate::fields;
use crate::gameobjects::{GoRecord, GoSummary, LOCALES as LOCALE_TABLE, TEMPLATE};
use crate::go_types::{self, K};
use crate::history::Row;
use crate::list_editor::Owner;
use crate::lists::{self, ListKind};
use crate::quest_editor::{end_section, heading, LOCALES};
use crate::record::{self, int, set_int, Record};
use crate::spawns::SpawnStore;

pub struct GoEditorPlugin;

impl Plugin for GoEditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GoEditor>();
    }
}

const WARN: egui::Color32 = egui::Color32::from_rgb(240, 200, 90);

/// The gameobject editor's state.
#[derive(Resource, Default)]
pub struct GoEditor {
    pub open: bool,
    /// The info card's ✏ Edit: open with this gameobject.
    pub open_request: Option<u32>,
    /// An item to show in the item editor once this one closed (an ✏ beside an item).
    pub item_wanted: Option<u32>,
    /// A Go to asked for, waiting for [`Db::found_spawn`].
    going: Option<u32>,
    /// Spawn counts have been asked for since the editor opened.
    counted: bool,
    /// The list's search ([`crate::editor_shell::record_list`]).
    search: shell::ListSearch,
    /// The tab shown, "Find a field", and a rare field found (open the tab's Other).
    tab: Tab,
    find: String,
    open_other: bool,
    /// Its loot, edited in place and saved with it.
    inline: crate::creature_drops::Inline,
    /// A 🗑 Delete under way.
    deleting: Option<shell::Deleting>,
    /// [`Db::history_gen`] when the record was last read: an undo or redo re-reads it.
    gen: u64,
    selected: Option<u32>,
    loaded: Option<GoRecord>,
    edit: Option<Record>,
    /// The `gameobject_template` row being edited.
    row: usize,
    ask: Option<Leave>,
    after_save: Option<Leave>,
    /// A type picked while the type's values are set: asks before clearing them.
    type_ask: Option<i64>,
    /// Closed to make way for another window: [`crate::windows`] opens it.
    pub then_open: Option<crate::windows::Win>,
    /// A quest an Open asked for, handed to the quest editor once this one has closed.
    pub quest_wanted: Option<u32>,
    /// A gameobject to place in the world once this one has closed.
    pub place_wanted: Option<u32>,
    asked: bool,
    locale: usize,
    shown: Shown,
    names: GoNames,
    wizard: crate::go_wizard::Wizard,
    /// Its lock, edited in place under the type's lock field ([`crate::lock_edit`]).
    lock: crate::lock_edit::LockEdit,
}

/// The gameobject editor's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum Tab {
    #[default]
    Basics,
    /// The type's own settings (data0 … data23).
    Does,
    Loot,
    Quests,
    /// Every column.
    Advanced,
}

impl Tabs for Tab {
    const ALL: &'static [Tab] = &[Tab::Basics, Tab::Does, Tab::Loot, Tab::Quests, Tab::Advanced];

    fn name(self) -> &'static str {
        match self {
            Tab::Basics => "General",
            Tab::Does => "Interactions",
            Tab::Loot => "Loot",
            Tab::Quests => "Quests",
            Tab::Advanced => "Advanced",
        }
    }
}

/// The fields every gameobject has, for "Find a field" (the type's own are added per type,
/// [`find_fields`]).
const FIELDS: &[shell::Field<Tab>] = &[
    ("Name", Tab::Basics, false),
    ("Type", Tab::Basics, false),
    ("Model", Tab::Basics, false),
    ("Size", Tab::Basics, false),
    ("Faction", Tab::Basics, false),
    ("Flags", Tab::Basics, false),
    ("Cursor", Tab::Basics, true),
    ("Script", Tab::Basics, true),
    ("Translations", Tab::Basics, false),
    ("Loot", Tab::Loot, false),
    ("Gold", Tab::Loot, false),
    ("Starts quests", Tab::Quests, false),
    ("Ends quests", Tab::Quests, false),
    ("Quest only", Tab::Quests, false),
    ("Every column", Tab::Advanced, false),
];

/// "Find a field" for a type: the common fields and the type's settings (its loot table is
/// the Loot tab).
fn find_fields(t: i64) -> Vec<shell::Field<Tab>> {
    let mut out = FIELDS.to_vec();
    out.extend(
        go_types::fields(t)
            .iter()
            .filter(|f| f.kind != K::Loot)
            .map(|f| (f.label, Tab::Does, f.rare)),
    );
    out
}

/// The type's loot column, if it has loot (chests, fishing nodes and holes).
fn loot_kinds(r: Option<&Row>) -> Vec<(&'static ListKind, &'static str)> {
    let t = r.map_or(-1, |r| int(r, "type"));
    let mut out = Vec::new();
    if let Some(c) = go_types::loot_column(t) {
        out.push((&lists::GO_LOOT, c));
    }
    if let Some(c) = go_types::gossip_column(t) {
        out.push((&lists::GOSSIP, c));
    }
    out
}

/// Names from the database and the client, rebuilt when they change.
#[derive(Default)]
pub struct GoNames {
    pub quests: Lookup,
    pub objects: Lookup,
    pub creatures: Lookup,
    /// Item names (keys in locks).
    pub items: Lookup,
    /// Every lock in Lock.dbc as what opens it, for the lock field's search.
    pub locks: Lookup,
    /// `GameObjectDisplayInfo` id → its model's name and an object that uses it.
    pub displays: Lookup,
    built: (usize, usize, usize, usize, bool, u64),
}

/// Ways of leaving the gameobject being edited; with unsaved changes each asks first.
#[derive(Clone, Copy)]
enum Leave {
    Close,
    /// 🎯 Go to: find its spawn (from the camera's map and position), then close.
    GoTo(u32, u32, [f32; 3]),
    Switch(u32),
    Open(crate::windows::Win),
    /// Open a quest in the quest editor.
    Quest(u32),
    /// Open an item in the item editor.
    Item(u32),
    /// Close and place one in the world.
    Place(u32),
}

impl GoEditor {
    fn revert(&mut self) {
        if let Some(l) = &self.loaded {
            self.edit = Some(l.record.clone());
            self.shown.clear();
        }
        self.inline.revert();
        self.lock.reset();
        // Read it again: an undo since it was read shows.
        self.gen = u64::MAX;
    }

    fn name(&self) -> String {
        self.edit
            .as_ref()
            .and_then(|e| e.rows(TEMPLATE).get(self.row).map(|r| record::text(r, "name")))
            .unwrap_or_default()
    }

    fn save(&self, db: &mut Db) {
        if let (Some(l), Some(e)) = (&self.loaded, &self.edit) {
            let label = format!("Edit gameobject {} ({})", self.name(), l.entry);
            let lists = self.inline.saves(l.entry, self.row);
            let lock = self.lock_column().and_then(|c| self.lock.save(TEMPLATE, self.row, &c));
            db.save_go(l.clone(), e.clone(), lists, lock, label);
        }
    }

    fn leave(&mut self, db: &mut Db, how: Leave) {
        if self.dirty() {
            self.ask = Some(how);
        } else {
            self.go(db, how);
        }
    }

    /// Close to make way for another window, asking first when there are unsaved changes.
    pub fn leave_for(&mut self, db: &mut Db, w: crate::windows::Win) {
        self.leave(db, Leave::Open(w));
    }

    fn go(&mut self, db: &mut Db, how: Leave) {
        match how {
            Leave::Close => self.close(),
            Leave::GoTo(entry, map, pos) => {
                self.going = Some(entry);
                db.find_spawn(SpawnKind::GameObject, entry, map, pos);
            }
            Leave::Switch(entry) => self.open_go(db, entry),
            Leave::Open(w) => {
                self.close();
                self.then_open = Some(w);
            }
            Leave::Quest(q) => {
                self.close();
                self.quest_wanted = Some(q);
            }
            Leave::Item(i) => {
                self.close();
                self.item_wanted = Some(i);
            }
            Leave::Place(entry) => {
                self.close();
                self.place_wanted = Some(entry);
            }
        }
    }

    fn close(&mut self) {
        self.wizard.close();
        self.open = false;
        self.counted = false;
        self.going = None;
        self.ask = None;
        self.after_save = None;
        self.type_ask = None;
        self.deleting = None;
    }

    fn dirty(&self) -> bool {
        match (&self.loaded, &self.edit) {
            (Some(l), Some(e)) => {
                l.record.parts != e.parts
                    || self.inline.dirty(l.entry)
                    || (self.lock_column().is_some() && self.lock.dirty())
            }
            _ => false,
        }
    }

    /// Why the edits can't be saved yet.
    fn blocker(&self) -> Option<String> {
        let e = self.edit.as_ref()?;
        save_blocker(e, self.row).or_else(|| {
            let entry = self.loaded.as_ref()?.entry;
            self.inline.blocker(entry).or_else(|| {
                self.lock_column()?;
                self.lock.blocker(("object", entry))
            })
        })
    }

    /// The column naming its lock, for its type (`data0`, `data1`…), if the type has one.
    fn lock_column(&self) -> Option<String> {
        let t = self.edit.as_ref()?.rows(TEMPLATE).get(self.row).map(|r| int(r, "type"))?;
        go_types::fields(t)
            .iter()
            .find(|f| f.kind == K::Lock)
            .map(|f| format!("data{}", f.data))
    }

    fn open_go(&mut self, db: &mut Db, entry: u32) {
        if self.selected == Some(entry) && self.loaded.is_some() {
            return;
        }
        if self.dirty() {
            self.ask = Some(Leave::Switch(entry));
            return;
        }
        self.selected = Some(entry);
        self.loaded = None;
        self.edit = None;
        self.type_ask = None;
        self.inline.clear();
        db.load_go(entry);
    }
}

fn ptr<T>(a: &Arc<T>) -> usize {
    Arc::as_ptr(a) as *const u8 as usize
}

fn rebuild_names(
    names: &mut GoNames,
    db: &Db,
    cat: &Catalogs,
    displays: Option<&crate::models::DisplayTables>,
) {
    let key = (
        ptr(&db.gos),
        ptr(&db.quests),
        ptr(&db.creatures),
        ptr(&db.items),
        displays.is_some(),
        db.lock_gen,
    );
    if names.built == key {
        return;
    }
    names.built = key;
    names.quests = Lookup::new(db.quests.iter().map(|q| (q.entry, q.title.clone())).collect());
    names.items = Lookup::new(db.items.to_vec());
    names.locks = Lookup::new(
        cat.locks
            .keys()
            .filter_map(|&id| Some((id, cat.lock_text(id, &names.items)?)))
            .collect(),
    );
    names.objects = Lookup::new(db.gos.iter().map(|g| (g.entry, g.name.clone())).collect());
    names.creatures =
        Lookup::new(db.creatures.iter().map(|c| (c.entry, c.name.clone())).collect());
    // A display reads as its model and an object that uses it: "Chest02 · Battered Chest".
    let mut user: HashMap<u32, &str> = HashMap::new();
    for g in db.gos.iter() {
        user.entry(g.display).or_insert(&g.name);
    }
    names.displays = match displays {
        Some(t) => Lookup::new(
            t.gameobjects
                .iter()
                .map(|(id, path)| {
                    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
                    let model = file.split('.').next().unwrap_or(file).to_string();
                    let name = match user.get(&id) {
                        Some(u) if !u.is_empty() => format!("{model} · {u}"),
                        _ => model,
                    };
                    (id, name)
                })
                .collect(),
        ),
        None => Lookup::default(),
    };
}

/// The window.
#[allow(clippy::too_many_arguments)]
pub fn go_window(
    mut contexts: EguiContexts,
    mut ed: ResMut<GoEditor>,
    mut db: ResMut<Db>,
    catalogs: Res<Catalogs>,
    (store, displays, factions): (
        Res<SpawnStore>,
        Option<Res<crate::models::DisplayTables>>,
        Option<Res<crate::reaction::Factions>>,
    ),
    mut tool: ResMut<crate::spawn_edit::SpawnEdit>,
    mut quests: ResMut<crate::quest_editor::QuestEditor>,
    nav: Res<crate::nav::NavReadout>,
    mut teleport: MessageWriter<crate::nav::Teleport>,
) -> Result {
    // What a closed editor handed on: a quest to show, a gameobject to place.
    if let Some(q) = ed.quest_wanted.take() {
        quests.open = true;
        quests.open_request = Some(q);
    }
    if let Some(entry) = ed.place_wanted.take() {
        tool.place(SpawnKind::GameObject, entry);
    }
    // An ✏ in the quest editor (it closed itself).
    if let Some(entry) = quests.object_wanted.take() {
        ed.open_request = Some(entry);
    }
    if let Some(entry) = ed.open_request.take() {
        ed.open = true;
        ed.open_go(&mut db, entry);
    }
    if !ed.open {
        return Ok(());
    }
    // The history moved (undo, redo, another save): show what the sandbox has now, unless
    // there are unsaved edits (Revert reads it again).
    if shell::history_moved(db.history_gen, &mut ed.gen) {
        if let (Some(entry), true) = (ed.selected, ed.loaded.is_some() && !ed.dirty()) {
            db.load_go(entry);
        }
    }
    let mut went = false;
    if let Some(entry) = ed.going {
        if let Some(found) = db.found_spawn.take() {
            ed.going = None;
            match found {
                Ok(f) if f.kind == SpawnKind::GameObject && f.entry == entry => {
                    teleport.write(crate::nav::Teleport {
                        map: f.map,
                        pos: f.pos,
                        view: crate::nav::TeleportView::Frame,
                    });
                    tool.select_when_here(f.kind, f.entry, f.pos);
                    went = true;
                }
                Ok(_) => {}
                Err(e) => db.notices.push(format!("Can't go to gameobject {entry}: {e}.")),
            }
        }
    }
    if !ed.counted && db.is_connected() {
        db.ask_spawn_counts();
        ed.counted = true;
    }
    // The world takes no input while the editor is open (`ui::track_capture`).
    tool.stop();
    let ed = &mut *ed;
    if !ed.asked && db.is_connected() {
        db.load_go_catalog();
        // Quest names come with the quest catalog; creature names for guard posts.
        if db.quests.is_empty() {
            db.load_quest_catalog();
        }
        if db.creatures.is_empty() {
            db.load_creature_catalog();
        }
        ed.asked = true;
    }
    // A delete done: it's gone from the editor; shared lists it kept are named.
    if let Some(done) = db.go_deleted.take() {
        match done {
            Ok((entry, kept)) => {
                if ed.selected == Some(entry) {
                    ed.selected = None;
                    ed.loaded = None;
                    ed.edit = None;
                    ed.inline.clear();
                }
                for k in kept {
                    db.notices.push(format!("Not deleted: {k}."));
                }
            }
            Err(e) => db.notices.push(format!("Couldn't delete the gameobject: {e}")),
        }
    }
    if let Some(answer) = db.go.take() {
        let saved = db.go_saved.take();
        let after = if saved.is_some() { ed.after_save.take() } else { None };
        match answer {
            _ if saved == Some(false) => {}
            Ok(g) if Some(g.entry) == ed.selected => {
                let keep_row = ed.loaded.as_ref().is_some_and(|l| l.entry == g.entry)
                    && ed.row < g.record.rows(TEMPLATE).len();
                if !keep_row {
                    ed.row = g.effective().unwrap_or(0);
                    ed.shown.clear();
                }
                if !keep_row || saved == Some(true) {
                    // Saved (or another object): its loot is read again.
                    ed.inline.clear();
                }
                ed.edit = Some(g.record.clone());
                ed.loaded = Some(*g);
                ed.lock.reset();
            }
            Ok(_) => {}
            Err(e) => db.notices.push(format!("Gameobject: {e}")),
        }
        if let (Some(how), Some(true)) = (after, saved) {
            if !ed.dirty() {
                ed.go(&mut db, how);
            }
        }
    }
    if !ed.open {
        return Ok(());
    }
    {
        let row = ed.edit.as_ref().and_then(|e| e.rows(TEMPLATE).get(ed.row));
        let kinds = loot_kinds(row);
        ed.inline.sync(&mut db, row, Owner::Object, &kinds);
    }
    rebuild_names(&mut ed.names, &db, &catalogs, displays.as_deref());
    let selected_spawn = store
        .selected_spawn()
        .filter(|s| s.kind == SpawnKind::GameObject)
        .map(|s| s.entry);

    let ctx = contexts.ctx_mut()?.clone();
    let here = (nav.map.unwrap_or(0), nav.pos);
    let busy = shell::busy(db.go_busy, db.reads.go > 0, "the gameobject").or_else(|| {
        (db.is_connected() && ed.inline.waiting()).then(|| "Reading its loot…".to_string())
    });
    let open = shell::window(
        &ctx,
        "forge_go_editor",
        "Gameobject editor",
        LIST_WIDTH,
        busy.as_deref(),
        |left, right| {
            list(left, ed, &mut db);
            if detail(right, ed, &mut db, &catalogs, factions.as_deref(), here) {
                ed.wizard.start(&mut db, selected_spawn);
            }
        },
    );
    if let Some(entry) = crate::go_wizard::window(
        &ctx,
        &mut ed.wizard,
        &ed.names,
        &catalogs,
        factions.as_deref(),
        &mut db,
    ) {
        ed.open_go(&mut db, entry);
    }
    if went {
        ed.close();
    } else if !open && ed.ask.is_none() && ed.type_ask.is_none() && ed.deleting.is_none() {
        ed.leave(&mut db, Leave::Close);
    }
    type_prompt(&ctx, ed);
    delete_prompt(&ctx, ed, &mut db);
    leave_prompt(&ctx, ed, &mut db);
    Ok(())
}

/// Changing the type with values set: they're cleared (after asking).
fn type_prompt(ctx: &egui::Context, ed: &mut GoEditor) {
    let Some(t) = ed.type_ask else { return };
    let pid = egui::Id::new("forge_go_type_change");
    if crate::esc::closes(ctx, pid) {
        ed.type_ask = None;
        return;
    }
    let row = ed.row;
    let set: Vec<String> = ed
        .edit
        .as_ref()
        .and_then(|e| e.rows(TEMPLATE).get(row))
        .map(|r| {
            let now = int(r, "type");
            (0..24)
                .filter(|i| int(r, &format!("data{i}")) != 0)
                .map(|i| {
                    let f = go_types::fields(now).iter().find(|f| f.data == i);
                    let what = f.map_or_else(|| format!("data{i}"), |f| f.label.to_string());
                    format!("{what}: {}", int(r, &format!("data{i}")))
                })
                .collect()
        })
        .unwrap_or_default();
    let to = go_types::type_name(t);
    egui::Window::new("Change the type?")
        .id(pid)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(format!(
                "Its {} type value{} will be cleared: for a {to} they mean something else.",
                set.len(),
                if set.len() == 1 { "" } else { "s" }
            ))
            .on_hover_text(set.join("\n"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let b = egui::Button::new(
                    egui::RichText::new(format!("Make it a {to}")).color(egui::Color32::BLACK),
                )
                .fill(egui::Color32::WHITE);
                if ui.add(b).clicked() {
                    if let Some(r) = ed.edit.as_mut().and_then(|e| e.rows_mut(TEMPLATE).get_mut(row)) {
                        set_int(r, "type", t);
                        for i in 0..24 {
                            set_int(r, &format!("data{i}"), 0);
                        }
                    }
                    ed.shown.retain(|k| !k.starts_with("data"));
                    ed.type_ask = None;
                }
                if ui.button("Keep the type").clicked() {
                    ed.type_ask = None;
                }
            });
        });
}

/// "Delete <Name>?" ([`shell::delete_prompt`]), once the plan has come.
fn delete_prompt(ctx: &egui::Context, ed: &mut GoEditor, db: &mut Db) {
    if let (Some(shell::Deleting::Checking(entry)), Some(answer)) = (&ed.deleting, db.go_delete_plan.take()) {
        let entry = *entry;
        ed.deleting = match answer {
            Ok(p) if p.entry == entry => Some(shell::Deleting::Plan(p)),
            Ok(_) => None,
            Err(e) => {
                db.notices.push(format!("Can't delete gameobject {entry}: {e}"));
                None
            }
        };
    }
    let Some(state) = &ed.deleting else { return };
    match shell::delete_prompt(ctx, "forge_go_delete", "object", state, db.go_busy) {
        Some(shell::DeleteAnswer::Delete(with_lists)) => {
            if let shell::Deleting::Plan(p) = state {
                db.delete_go(p.entry, with_lists);
            }
            ed.deleting = None;
        }
        Some(shell::DeleteAnswer::Cancel) => ed.deleting = None,
        None => {}
    }
}

/// Leaving with unsaved changes: save, keep editing, or revert.
fn leave_prompt(ctx: &egui::Context, ed: &mut GoEditor, db: &mut Db) {
    let Some(how) = ed.ask else { return };
    let verb = match how {
        Leave::Switch(_) => "switch",
        _ => "close",
    };
    let ok = shell::save_ok(db.sandbox_ready(), ed.blocker(), db.go_busy);
    match shell::unsaved_prompt(ctx, "forge_go_unsaved", "This gameobject", verb, ok) {
        Some(shell::Unsaved::Save) => {
            ed.save(db);
            ed.after_save = Some(how);
            ed.ask = None;
        }
        Some(shell::Unsaved::Keep) => ed.ask = None,
        Some(shell::Unsaved::Revert) => {
            ed.ask = None;
            ed.revert();
            ed.go(db, how);
        }
        None => {}
    }
}

/// Why the edits can't be saved yet.
fn save_blocker(edit: &Record, row: usize) -> Option<String> {
    let r = edit.rows(TEMPLATE).get(row)?;
    if record::text(r, "name").trim().is_empty() {
        return Some("It needs a name".into());
    }
    if int(r, "displayId") == 0 {
        return Some("It needs a model (a display under Basics)".into());
    }
    None
}

const LIST_WIDTH: f32 = 300.0;

fn list(ui: &mut egui::Ui, ed: &mut GoEditor, db: &mut Db) {
    let gos: Arc<Vec<GoSummary>> = db.gos.clone();
    let pick = shell::record_list(
        ui,
        "gameobjects",
        "Search: id or name",
        "gameobjects",
        &mut ed.search,
        &gos,
        db.is_connected(),
        ed.selected,
        |s| s.entry,
        |s, q| s.name_lc.contains(q),
        |s| shell::ListRow {
            text: if s.name.is_empty() { "(unnamed)".to_string() } else { s.name.clone() },
            color: None,
            more: Some(go_types::type_name(s.kind).to_string()),
        },
    );
    if let Some(e) = pick {
        ed.open_go(db, e);
    }
}

/// What the sections read besides the rows they edit.
pub(crate) struct View<'a> {
    lim: &'a Record,
    names: &'a GoNames,
    cat: &'a Catalogs,
    factions: Option<&'a crate::reaction::Factions>,
    /// A quest an Open asked for.
    quest: Cell<Option<u32>>,
    /// An item an ✏ asked to open in the item editor.
    item: Cell<Option<u32>>,
    /// One-line text boxes' width: the value column, leaving room for the 🗑.
    text_w: Cell<f32>,
    entry: u32,
    /// Its name (as edited).
    name: String,
    /// A type picked in Basics.
    type_pick: Cell<Option<i64>>,
    /// Event scripts' steps, by id.
    scripts: &'a HashMap<u32, Vec<String>>,
    /// What makes it usable when it's "Quest only".
    quest_use: &'a crate::gameobjects::QuestUse,
    /// It starts or ends a quest.
    has_quests: bool,
    /// "Find a field" asked for a rare field: open the tab's "Other".
    open_other: bool,
    /// The list indexes the Loot tab needs (Same as …, shared drop lists), once read.
    indexes: HashMap<&'static str, Arc<Vec<crate::lists::ListSummary>>>,
    /// The names forge gives shared lists.
    list_names: Arc<HashMap<(String, u32), String>>,
    /// Its lock as edited (the lock field's box).
    lock: std::cell::RefCell<&'a mut crate::lock_edit::LockEdit>,
    /// Blizzard's usual loot chances (Suggest), once read.
    loot_stats: Option<Arc<crate::loot_suggest::LootStats>>,
}

impl View<'_> {
    fn range(&self, column: &str) -> (i64, i64) {
        self.lim.limit(TEMPLATE, column)
    }

    /// What the loot box needs from this editor.
    fn host(&self) -> crate::creature_drops::Host<'_> {
        crate::creature_drops::Host {
            owner: Owner::Object,
            entry: self.entry,
            name: &self.name,
            indexes: &self.indexes,
            items: &self.names.items,
            open_item: &self.item,
            cat: self.cat,
            list_names: &self.list_names,
            loot: self.loot_stats.as_deref(),
        }
    }
}

/// The header's summary: its type, and "Quest only" when it is (identity only, Jacob's rule).
fn summary(q: &Row) -> Vec<(String, Tab)> {
    let mut out = vec![(go_types::type_name(int(q, "type")).to_string(), Tab::Does)];
    if int(q, "flags") & 0x4 != 0 {
        out.push(("Quest only".to_string(), Tab::Quests));
    }
    out
}

/// The right side; returns whether "New gameobject" was clicked.
fn detail(
    ui: &mut egui::Ui,
    ed: &mut GoEditor,
    db: &mut Db,
    cat: &Catalogs,
    factions: Option<&crate::reaction::Factions>,
    here: (u32, [f32; 3]),
) -> bool {
    let mut goto = false;
    let mut place = false;
    let mut delete = false;
    let dirty = ed.dirty();
    let ready = db.sandbox_ready();
    // The lock box's lock: the one its lock field names now.
    if let Some(c) = ed.lock_column() {
        let id = ed.edit.as_ref().and_then(|e| e.rows(TEMPLATE).get(ed.row)).map_or(0, |r| int(r, &c));
        ed.lock.prepare(db, id.max(0) as u32);
    }
    let blocker = ed.blocker();
    let counts = db.spawn_counts.clone();
    // Line 1: what's open, Revert │ Save │ ✚ New gameobject.
    let out = {
        let GoEditor { loaded, edit, row, selected, .. } = &mut *ed;
        let rows = edit.as_ref().map(|e| e.rows(TEMPLATE)).unwrap_or(&[]);
        let name = match (loaded.as_ref(), edit.as_ref()) {
            (Some(_), Some(e)) => {
                Some(e.rows(TEMPLATE).get(*row).map(|r| record::text(r, "name")).unwrap_or_default())
            }
            _ => None,
        };
        shell::header(
            ui,
            shell::Header {
                noun: "gameobject",
                name,
                color: None,
                entry: loaded.as_ref().map_or(0, |l| l.entry),
                rows,
                row,
                effective: loaded.as_ref().and_then(|l| l.effective()),
                selected: selected.is_some(),
                dirty,
                ready,
                busy: db.go_busy,
                blocker,
                new_hover: "Make a gameobject step by step",
            },
        )
    };
    let new_go = out.new;
    if out.save {
        ed.save(db);
    }
    if out.revert {
        ed.revert();
    }
    // Line 2: its spawns.
    if let Some(l) = &ed.loaded {
        ui.horizontal(|ui| {
            goto = shell::spawns_button(ui, counts.as_ref().map(|c| c.get(SpawnKind::GameObject, l.entry)));
            place = shell::small_action(
                ui,
                "✚ Place one",
                ready,
                "Close the editor and place one in the world (as N does)",
                crate::editing::NEEDS_SANDBOX,
            );
            delete = shell::small_action(
                ui,
                "🗑 Delete gameobject",
                ready && !dirty,
                "Delete this gameobject (asks first, and says what goes and what stays)",
                if !ready { crate::editing::NEEDS_SANDBOX } else { "Save or revert your changes first" },
            );
        });
    }
    ui.separator();
    if let Some(entry) = ed.loaded.as_ref().map(|l| l.entry) {
        if goto {
            ed.leave(db, Leave::GoTo(entry, here.0, here.1));
        }
        if place {
            ed.leave(db, Leave::Place(entry));
        }
        if delete {
            db.plan_go_delete(entry);
            ed.deleting = Some(shell::Deleting::Checking(entry));
        }
    }
    // The summary line (each part opens its tab), the tabs and "Find a field".
    let t = ed.edit.as_ref().and_then(|e| e.rows(TEMPLATE).get(ed.row)).map_or(0, |q| int(q, "type"));
    if let Some(q) = ed.edit.as_ref().and_then(|e| e.rows(TEMPLATE).get(ed.row)) {
        if let Some(t) = shell::summary(ui, &summary(q), &mut |_, _| {}) {
            ed.tab = t;
        }
    }
    shell::tabs(ui, &mut ed.tab, &mut ed.find, &find_fields(t), &mut ed.open_other);
    let tab = ed.tab;
    let open_other = std::mem::take(&mut ed.open_other);
    let indexes = match tab {
        Tab::Loot => crate::creature_drops::indexes(db, &[lists::GO_LOOT.key, lists::REFERENCE.key]),
        Tab::Does => crate::creature_drops::indexes(db, &[lists::GOSSIP.key]),
        _ => HashMap::new(),
    };
    let list_names = db.list_names();
    let loot_stats = if tab == Tab::Loot { db.loot_stats() } else { None };
    let name = ed.name();
    let GoEditor {
        loaded,
        edit,
        row,
        names,
        locale,
        shown,
        type_ask,
        inline,
        lock,
        ..
    } = ed;
    let (Some(loaded), Some(edit)) = (loaded.as_ref(), edit.as_mut()) else {
        return new_go;
    };
    let view = View {
        lim: &loaded.record,
        names,
        cat,
        factions,
        quest: Cell::new(None),
        item: Cell::new(None),
        text_w: Cell::new(300.0),
        entry: loaded.entry,
        name,
        type_pick: Cell::new(None),
        scripts: &loaded.scripts,
        quest_use: &loaded.quest_use,
        has_quests: !(loaded.starts.is_empty() && loaded.ends.is_empty()),
        open_other,
        indexes,
        list_names,
        loot_stats,
        lock: std::cell::RefCell::new(lock),
    };
    let defaults = loaded.record.defaults.get(TEMPLATE).cloned().unwrap_or_default();
    // The header above stays put; the tab's sections scroll (up and down only).
    facets::every(|| {
        {
        let out = fields::scroll()
            .id_salt(("forge_go_detail", tab.name()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                view.text_w.set(crate::creature_editor::text_width(ui));
                if *row >= edit.rows(TEMPLATE).len() {
                    return;
                }
                let r = *row;
                let d = &defaults;
                match tab {
                    Tab::Basics => {
                        basics(ui, &mut edit.rows_mut(TEMPLATE)[r], d, shown, &view);
                        translations(ui, edit, loaded, locale);
                    }
                    Tab::Does => what_it_does(ui, &mut edit.rows_mut(TEMPLATE)[r], &view, inline),
                    Tab::Loot => loot(ui, &mut edit.rows_mut(TEMPLATE)[r], &view, inline),
                    Tab::Quests => quests(ui, &edit.rows(TEMPLATE)[r], loaded, &view),
                    Tab::Advanced => {
                        heading(ui, "Every column", Some("The gameobject_template row as it is stored"));
                        all_columns(ui, &mut edit.rows_mut(TEMPLATE)[r], &view);
                    }
                }
            });
        crate::table::guard(ui, &out, &format!("Gameobject editor › {}", tab.name()));
        out.inner
    };
    });
    if let Some(t) = view.type_pick.get() {
        // Values set: ask before clearing them; else just change it.
        let r = &mut edit.rows_mut(TEMPLATE)[*row];
        if (0..24).any(|i| int(r, &format!("data{i}")) != 0) {
            *type_ask = Some(t);
        } else {
            set_int(r, "type", t);
            shown.retain(|k| !k.starts_with("data"));
        }
    }
    let (quest, item) = (view.quest.get(), view.item.get());
    drop(view);
    if let Some(q) = quest {
        ed.leave(db, Leave::Quest(q));
    } else if let Some(i) = item {
        ed.leave(db, Leave::Item(i));
    }
    new_go
}

type F<'a> = Facet<View<'a>>;

/// The type dropdown on a row: sets `type` when another is picked.
pub(crate) fn type_choice(ui: &mut egui::Ui, salt: &str, r: &mut Row) {
    if let Some(t) = type_combo(ui, salt, int(r, "type")) {
        set_int(r, "type", t);
    }
}

/// The type dropdown; returns a newly picked type.
fn type_combo(ui: &mut egui::Ui, salt: &str, now: i64) -> Option<i64> {
    let mut pick = None;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(go_types::type_name(now))
        .width(220.0)
        .height(420.0)
        .show_ui(ui, |ui| {
            for (t, name, about) in go_types::TYPES {
                if ui.selectable_label(*t == now, *name).on_hover_text(*about).clicked() && *t != now {
                    pick = Some(*t);
                }
            }
        });
    pick
}

fn basics(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    let list: Vec<F> = vec![
        F::new("name", "Name", "What players see over it and in its tooltip.", &["name"], |ui, q, v| {
            fields::line(ui, q, "name", v.text_w.get());
        })
        .always(),
        F::new("type", "Type", "What kind of object it is. The type decides what it does when used and what its settings (What it does) mean: a Door opens, a Chest is looted, a Goober casts a spell or starts an event, a Trap fires at whoever comes near.\n\nHover a type in the list for a line on it.", &["type"], |ui, q, v| {
            ui.horizontal_wrapped(|ui| {
                if let Some(t) = type_combo(ui, "forge_go_type", int(q, "type")) {
                    v.type_pick.set(Some(t));
                }
            });
        })
        .always(),
        F::new("display", "Model", "Its model: a GameObjectDisplayInfo.dbc id, shown as the model file and the first object using it.", &["displayId"], |ui, q, v| {
            fields::id(ui, "go_display", q, "displayId", &v.names.displays, 1);
        })
        .always(),
        F::new("size", "Size", "How big it's drawn: 1 = the model's own size, 2 = twice as big.", &["size"], |ui, q, _| {
            fields::decimal(ui, q, "size");
        })
        .always(),
        F::new("faction", "Faction", "Whose side it's on. Mostly matters for traps and battleground objects: 0 is a wild object, hostile to everyone, so its traps hit anyone. Chests, herbs, doors and quest objects are used the same either way.", &["faction"], |ui, q, v| {
            crate::creature_editor::faction(ui, "go_faction", q, &v.cat.faction_templates, v.factions, true);
        }),
        F::new("flags", "Flags", go_types::FLAG_HELP, &["flags"], |ui, q, _| {
            fields::tags(ui, "go_flags", q, go_types::FLAGS, &[]);
        }),
        F::new("icon", "Cursor", "The cursor shown when hovering it (e.g. \"Point\", \"Pickup\", \"Gunner\"); empty = the type's own.", &["icon"], |ui, q, v| {
            fields::line(ui, q, "icon", v.text_w.get());
        })
        .rare(),
        F::new("script", "Script", "A C++ script in the server that runs it (ScriptName); empty = none. Only names the server knows do anything.", &["script_name"], |ui, q, v| {
            fields::line(ui, q, "script_name", v.text_w.get());
        })
        .rare(),
    ];
    shell::facet_section(ui, "General", None, v.open_other, q, d, shown, v, &list);
}

/// The type's own settings (`data0` … `data23`), every one shown, the rarely used ones under a
/// collapsed "Other" (the loot table is the Loot tab's).
fn what_it_does(ui: &mut egui::Ui, q: &mut Row, v: &View, inl: &mut crate::creature_drops::Inline) {
    let t = int(q, "type");
    let fs: Vec<&go_types::Field> =
        go_types::fields(t).iter().filter(|f| f.kind != K::Loot && f.kind != K::Gossip).collect();
    heading(
        ui,
        "Interactions",
        Some("The type's own settings (data0 … data23 in the table: what each means depends on the type)."),
    );
    if fs.is_empty() {
        ui.label(
            egui::RichText::new(format!("A {} has no settings of its own.", go_types::type_name(t)))
                .weak(),
        );
        end_section(ui);
        return;
    }
    let row = |ui: &mut egui::Ui, q: &mut Row, f: &go_types::Field| {
        let col = format!("data{}", f.data);
        ui.horizontal(|ui| {
            ui.set_min_width(facets::LABEL_WIDTH);
            crate::help::label(ui, f.label, &format!("{}\n\nStored in {col}.", f.hover));
        });
        facets::value(ui, |ui| ui.push_id(&col, |ui| value(ui, q, f, &col, v)));
        ui.label("");
        ui.end_row();
    };
    // The rows in grids; the lock's "Opened by" box goes right under its row, the section's
    // full width (not squeezed into the value column).
    let rows = |ui: &mut egui::Ui, q: &mut Row, rare: bool| {
        let mine: Vec<&&go_types::Field> = fs.iter().filter(|f| f.rare == rare).collect();
        let mut part = 0;
        for chunk in mine.split_inclusive(|f| f.kind == K::Lock) {
            facets::grid(ui, &format!("go_data_{rare}_{part}"), |ui| {
                for f in chunk {
                    row(ui, q, f);
                }
            });
            part += 1;
            if chunk.last().is_some_and(|f| f.kind == K::Lock) {
                lock_box(ui, v);
            }
        }
    };
    rows(ui, q, false);
    let rare = fs.iter().filter(|f| f.rare).count();
    if rare > 0 {
        let set = fs.iter().filter(|f| f.rare && int(q, &format!("data{}", f.data)) != 0).count();
        let title = match set {
            0 => "Other".to_string(),
            n => format!("Other ({n} set)"),
        };
        let id = ui.make_persistent_id(("forge_other", "go_data"));
        let mut state =
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
        if v.open_other {
            state.set_open(true);
        }
        state
            .show_header(ui, |ui| {
                ui.label(egui::RichText::new(title).strong());
            })
            .body(|ui| rows(ui, q, true));
    }
    if let Some(col) = go_types::gossip_column(t) {
        crate::creature_drops::gossip_box(ui, q, &v.host(), inl, col, true);
    }
    end_section(ui);
}

/// Loot: the type's loot table edited in place (Custom │ Same as …), and a chest's gold.
fn loot(ui: &mut egui::Ui, q: &mut Row, v: &View, inl: &mut crate::creature_drops::Inline) {
    let t = int(q, "type");
    heading(
        ui,
        "Loot",
        None,
    );
    let Some(col) = go_types::loot_column(t) else {
        ui.label(
            egui::RichText::new(format!(
                "A {} has no loot (only chests, fishing nodes and fishing holes do).",
                go_types::type_name(t).to_lowercase()
            ))
            .weak(),
        );
        end_section(ui);
        return;
    };
    let host = v.host();
    crate::creature_drops::loot_box(ui, q, &host, inl, &lists::GO_LOOT, col, "Loot", None);
    if t == 3 {
        facets::grid(ui, "go_gold", |ui| {
            facets::label(ui, "Gold", "Money in the chest, picked at random between the two amounts each time it fills.");
            facets::value(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    fields::money(ui, q, "mingold", v.range("mingold"));
                    ui.label("to");
                    fields::money(ui, q, "maxgold", v.range("maxgold"));
                });
            });
            ui.label("");
            ui.end_row();
        });
        if int(q, "maxgold") < int(q, "mingold") {
            let m = int(q, "mingold");
            set_int(q, "maxgold", m);
        }
    }
    end_section(ui);
}

/// One type value's field.
fn value(ui: &mut egui::Ui, q: &mut Row, f: &go_types::Field, col: &str, v: &View) {
    match f.kind {
        K::Bool => {
            let mut on = int(q, col) != 0;
            if ui.checkbox(&mut on, "").changed() {
                set_int(q, col, on as i64);
            }
        }
        K::Spell => {
            fields::id(ui, col, q, col, &v.cat.spells, 1);
        }
        K::Quest => {
            ui.horizontal(|ui| {
                fields::id(ui, col, q, col, &v.names.quests, 1);
                let id = int(q, col);
                if id > 0 && fields::edit_button(ui, "Open it in the quest editor") {
                    v.quest.set(Some(id as u32));
                }
            });
        }
        K::Object => {
            fields::id(ui, col, q, col, &v.names.objects, 1);
        }
        K::Creature => {
            fields::id(ui, col, q, col, &v.names.creatures, 1);
        }
        // Edited in their own boxes (the Loot tab, the gossip box).
        K::Loot | K::Gossip => {}
        K::AutoClose => {
            // Stored as seconds × 0x10000.
            let mut s = int(q, col) as f64 / 65536.0;
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::DragValue::new(&mut s)
                        .range(0.0..=32767.0)
                        .max_decimals(1)
                        .speed(0.0),
                );
                crate::tabbing::field(ui, &r);
                if r.changed() {
                    set_int(q, col, (s * 65536.0).round() as i64);
                }
                ui.label("s");
            });
        }
        K::Event => {
            ui.horizontal(|ui| {
                fields::number(ui, q, col, (0, i64::from(i32::MAX)));
                let id = int(q, col);
                if id > 0 {
                    match v.scripts.get(&(id as u32)) {
                        Some(steps) => {
                            let n = steps.len();
                            ui.label(
                                egui::RichText::new(if n == 1 { "1 step".into() } else { format!("{n} steps") })
                                    .weak(),
                            )
                            .on_hover_text(format!(
                                "event_scripts {id} (read only):\n{}",
                                steps.join("\n")
                            ));
                        }
                        None => {
                            ui.label(egui::RichText::new("no steps read").weak());
                        }
                    }
                }
            });
        }
        K::Secs | K::Yd => {
            ui.horizontal(|ui| {
                fields::number(ui, q, col, (0, i64::from(i32::MAX)));
                ui.label(if f.kind == K::Secs { "s" } else { "yd" });
            });
        }
        K::Lock => lock_cell(ui, q, col, v),
        K::Num | K::Page | K::Condition => {
            ui.horizontal(|ui| {
                fields::number(ui, q, col, (i64::from(i32::MIN), i64::from(i32::MAX)));
                let id = int(q, col);
                if f.kind != K::Num && id != 0 {
                    copy_icon(ui, (col.to_string(), id), id.to_string());
                }
            });
        }
    }
}

/// A lock id: the box, 🔍 (search by what opens it: "herbalism 150", "pick lock", a key's
/// name) and 📋; under it the lock's ways to open it, edited in place ([`crate::lock_edit`]).
fn lock_cell(ui: &mut egui::Ui, q: &mut Row, col: &str, v: &View) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            fields::number(ui, q, col, (0, i64::from(i32::MAX)));
            let hover = "Search the game's locks by what opens them (\"herbalism 150\", \"pick \
                         lock\", a key's name) or id";
            if let Some(i) = fields::id_search(ui, col, &v.names.locks, "What opens it, or id", hover)
            {
                set_int(q, col, i as i64);
            }
            let id = int(q, col);
            if id != 0 {
                copy_icon(ui, (col.to_string(), id), id.to_string());
            }
        });
    });
}

/// The lock itself, edited in place, under its row.
fn lock_box(ui: &mut egui::Ui, v: &View) {
    let mut lock = v.lock.borrow_mut();
    if let Some(i) = crate::lock_edit::lock_box(ui, &mut lock, ("object", v.entry), &v.name, v.cat, &v.names.items) {
        v.item.set(Some(i));
    }
}

/// The quests it starts and ends (read only: the quest editor owns those rows).
/// Under a "Quest only" object's flags: what makes it usable for a player, as the server
/// decides it (`GameObject::ActivateToQuest`), or a warning when nothing does.
fn quest_only(ui: &mut egui::Ui, q: &Row, v: &View) {
    let t = int(q, "type");
    let quest = |id: u32| match v.names.quests.name(id) {
        Some(n) => format!("{n} ({id})"),
        None => format!("quest {id}"),
    };
    // The server only sends "usable" to these types.
    if !matches!(t, 2 | 3 | 5 | 8 | 10) {
        ui.colored_label(
            WARN,
            format!(
                "The server never makes a {} usable for a quest: only a script can.",
                go_types::type_name(t).to_lowercase()
            ),
        );
        return;
    }
    let mut why: Vec<String> = Vec::new();
    let mut drops: Vec<u32> = Vec::new();
    if t == 3 {
        let needs = int(q, "data8");
        if needs > 0 {
            why.push(format!("on {} (its Needs quest)", quest(needs as u32)));
        }
        let loot = int(q, "data1");
        if loot > 0 {
            match v.quest_use.loot.get(&(loot as u32)) {
                Some(items) => {
                    why.extend(items.iter().map(|(i, n)| format!("{n} ({i}), a quest drop in its loot")));
                    drops = items.iter().map(|(i, _)| *i).collect();
                }
                None => why.push(format!(
                    "a quest drop in loot table {loot}, if it has one (checked when it's saved)"
                )),
            }
        }
    }
    if t == 2 && v.has_quests {
        why.push("to take or turn in its quests".to_string());
    }
    why.extend(v.quest_use.objective_of.iter().map(|&id| format!("for {}'s objective", quest(id))));
    if why.is_empty() {
        let script = !record::text(q, "script_name").trim().is_empty();
        ui.colored_label(
            WARN,
            if script {
                "Nothing makes it usable: no player can use it, unless its script does."
            } else {
                "Nothing makes it usable: no player can use it."
            },
        );
    } else {
        ui.label(
            egui::RichText::new(format!("Usable by players who need it: {}", why.join("; ")))
                .weak(),
        );
        if let Some(i) = fields::item_buttons(ui, &drops, &v.names.items) {
            v.item.set(Some(i));
        }
    }
}

/// Quests: what makes a "Quest only" object usable, and the quests it starts and ends (read
/// only: the quest editor owns those rows).
fn quests(ui: &mut egui::Ui, q: &Row, loaded: &GoRecord, v: &View) {
    if int(q, "flags") & 0x4 != 0 {
        heading(
            ui,
            "Quest only",
            Some("Its Quest only flag (Basics): players can use it only while a quest needs it."),
        );
        quest_only(ui, q, v);
        end_section(ui);
    }
    heading(ui, "Quests", Some("Change who starts and ends a quest in the quest editor."));
    if loaded.starts.is_empty() && loaded.ends.is_empty() {
        ui.label(egui::RichText::new("It starts and ends no quests.").weak());
        end_section(ui);
        return;
    }
    facets::grid(ui, "go_quests", |ui| {
        for (list, label, help) in [
            (&loaded.starts, "Starts", "A quest players pick up by using this object."),
            (&loaded.ends, "Ends", "A quest players turn in at this object."),
        ] {
            for &q in list {
                facets::label(ui, label, help);
                facets::value(ui, |ui| {
                    ui.horizontal(|ui| {
                        let name = v.names.quests.name(q).unwrap_or("(unknown quest)");
                        ui.label(name);
                        if fields::edit_button(ui, &format!("Open {name} in the quest editor")) {
                            v.quest.set(Some(q));
                        }
                        ui.label(egui::RichText::new(format!("#{q}")).monospace().weak());
                        copy_icon(ui, ("go_quest", label, q), q.to_string());
                    });
                });
                ui.label("");
                ui.end_row();
            }
        }
    });
    end_section(ui);
}

/// Its name in the other clients' languages (a `locales_gameobject` row is made once
/// something's typed).
fn translations(ui: &mut egui::Ui, edit: &mut Record, loaded: &GoRecord, locale: &mut usize) {
    if !loaded.record.defaults.contains_key(LOCALE_TABLE) {
        return;
    }
    heading(ui, "Translations", Some("Its name in the other clients' languages"));
    if *locale == 0 {
        *locale = 1;
    }
    ui.horizontal_wrapped(|ui| {
        for &(n, name) in LOCALES {
            ui.selectable_value(locale, n, name);
        }
    });
    let had = !edit.rows(LOCALE_TABLE).is_empty();
    let mut t = match edit.rows(LOCALE_TABLE).first() {
        Some(t) => t.clone(),
        None => match loaded.record.new_row(LOCALE_TABLE, &[("entry", loaded.entry as i64)]) {
            Some(t) => t,
            None => return,
        },
    };
    let before = t.clone();
    let w = crate::creature_editor::text_width(ui);
    facets::grid(ui, "go_locales", |ui| {
        let c = format!("name_loc{locale}");
        if record::get(&t, &c).is_some() {
            facets::label(ui, "Name", "Its name for players of this language; empty = the English name.");
            facets::value(ui, |ui| {
                ui.push_id(&c, |ui| fields::line(ui, &mut t, &c, w));
            });
            ui.label("");
            ui.end_row();
        }
    });
    if t != before {
        if had {
            edit.rows_mut(LOCALE_TABLE)[0] = t;
        } else {
            edit.rows_mut(LOCALE_TABLE).push(t);
        }
    }
    end_section(ui);
}

/// Every column of the row, for anything the sections don't name.
fn all_columns(ui: &mut egui::Ui, q: &mut Row, v: &View) {
    let cols: Vec<(String, mysql::Value)> = q.clone();
    egui::Grid::new("forge_go_all")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            for (c, val) in cols {
                ui.label(&c);
                match val {
                    mysql::Value::Float(_) | mysql::Value::Double(_) => {
                        fields::decimal(ui, q, &c);
                    }
                    mysql::Value::Bytes(_) | mysql::Value::NULL => {
                        fields::line(ui, q, &c, 300.0);
                    }
                    _ if c == "entry" || c == "patch" => {
                        ui.label(fields::cell(q, &c));
                    }
                    // Money as gold, silver and copper (a quest's negative RewOrReqMoney, money to
                    // pay, stays a plain number).
                    _ if fields::MONEY_COLUMNS.contains(&c.as_str()) && crate::record::int(q, &c) >= 0 => {
                        fields::money(ui, q, &c, v.range(&c));
                    }
                    _ => {
                        fields::number(ui, q, &c, v.range(&c));
                    }
                }
                ui.end_row();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mysql::Value;

    #[test]
    fn find_a_field_names_each_field_once_for_every_type() {
        for (t, _, _) in go_types::TYPES {
            let mut seen = std::collections::HashSet::new();
            for (label, tab, _) in find_fields(*t) {
                assert!(seen.insert(label), "type {t}: {label} twice");
                assert!(Tab::ALL.contains(&tab));
            }
        }
        // A chest has something on every tab.
        for tab in Tab::ALL {
            assert!(find_fields(3).iter().any(|f| f.1 == *tab), "{} has no fields", tab.name());
        }
    }

    #[test]
    fn the_summary_is_its_type_and_quest_only() {
        let row = |t: i64, flags: i64| -> Row {
            vec![("type".into(), Value::Int(t)), ("flags".into(), Value::Int(flags))]
        };
        assert_eq!(summary(&row(3, 0)), vec![("Chest".to_string(), Tab::Does)]);
        assert_eq!(
            summary(&row(3, 0x4)),
            vec![("Chest".to_string(), Tab::Does), ("Quest only".to_string(), Tab::Quests)]
        );
        assert_eq!(loot_kinds(Some(&row(3, 0))).len(), 1);
        assert!(loot_kinds(Some(&row(0, 0))).is_empty());
    }
}
