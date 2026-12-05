//! Editors › Creatures…: every creature on the left (search by id, name or subname), the
//! selected one on the right with what VMaNGOS keeps about it, Save and Revert, and "New
//! creature" (the wizard, [`crate::creature_wizard`]) in the top-right corner. The info card's
//! ✏ Edit opens the selected creature here.
//!
//! It works as the quest editor does: the pane edits a copy of the creature's record
//! ([`crate::creatures`]); Save writes the differences to the sandbox as one history entry, and
//! the world's spawns of it re-place with the new look. Leaving with unsaved changes asks first.
//!
//! The equipment set, loot tables and vendor and trainer lists are ids here, each with its size
//! and who else uses it; ✏ Edit opens one in the list editor ([`crate::list_editor`]), over
//! this window ([`crate::creature_lists`]). Gossip, AI and spell lists are ids here.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::catalog::{Catalogs, Lookup};
use crate::copy::copy_icon;
use crate::creatures::{CreatureRecord, CreatureSummary};
use crate::db::{Db, SpawnKind};
use crate::facets::{self, Facet, Shown};
use crate::editor_shell::{self as shell, Tabs};
use crate::fields;
use crate::history::Row;
use crate::lists;
use crate::quest_editor::{end_section, heading, LOCALES};
use crate::record::{self, int, set_int, Record};
use crate::spawns::SpawnStore;

pub struct CreatureEditorPlugin;

impl Plugin for CreatureEditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CreatureEditor>();
    }
}

const TEMPLATE: &str = "creature_template";
const LOCALE_TABLE: &str = "locales_creature";
const REP_TABLE: &str = "creature_onkill_reputation";

/// The creature editor's state.
#[derive(Resource, Default)]
pub struct CreatureEditor {
    pub open: bool,
    /// A delete being asked about ([`crate::creature_delete`]).
    deleting: Option<Deleting>,
    /// The info card's ✏ Edit: open with this creature.
    pub open_request: Option<u32>,
    /// A Go to asked for, waiting for [`Db::found_spawn`].
    going: Option<u32>,
    /// Spawn counts have been asked for since the editor opened.
    counted: bool,
    /// The list's search ([`crate::editor_shell::record_list`]).
    search: shell::ListSearch,
    selected: Option<u32>,
    loaded: Option<CreatureRecord>,
    edit: Option<Record>,
    /// The `creature_template` row being edited.
    row: usize,
    ask: Option<Leave>,
    after_save: Option<Leave>,
    /// Closed to make way for another window: [`crate::windows`] opens it.
    pub then_open: Option<crate::windows::Win>,
    /// A quest an Open asked for, handed to the quest editor once this one has closed.
    pub quest_wanted: Option<u32>,
    /// A creature to place in the world once this one has closed.
    pub place_wanted: Option<u32>,
    asked: bool,
    locale: usize,
    shown: Shown,
    names: Names,
    wizard: crate::creature_wizard::Wizard,
    /// The tab on show (kept while forge runs).
    tab: Tab,
    /// The "Find a field" box.
    find: String,
    /// "Find a field" picked a rare field: open the tab's "Other" next frame.
    open_other: bool,
    /// [`Db::history_gen`] when the open creature was last read: an undo, redo or other change
    /// since then reads it again (unless it has unsaved edits).
    gen: u64,
    /// Its drops and weapons, edited here and saved with it.
    inline: crate::creature_drops::Inline,
    /// An item an ✏ asked for, handed to the item editor once this one has closed.
    pub item_wanted: Option<u32>,
    /// A display an ✏ asked for, handed to the display editor once this one has closed.
    pub display_wanted: Option<u32>,
    /// Where that ✏ was: this creature (entry, name) and its display column, so the display
    /// editor can offer "Just for <Name>".
    pub display_from: Option<(u32, String, &'static str)>,
}

/// The creature editor's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum Tab {
    #[default]
    Who,
    Fight,
    Drops,
    Services,
    Behaviour,
    /// Every column (Full mode only).
    Advanced,
}

impl Tabs for Tab {
    const ALL: &'static [Tab] = &[
        Tab::Who,
        Tab::Fight,
        Tab::Drops,
        Tab::Services,
        Tab::Behaviour,
        Tab::Advanced,
    ];

    fn name(self) -> &'static str {
        match self {
            Tab::Who => "General",
            Tab::Fight => "Combat",
            Tab::Drops => "Drops",
            Tab::Services => "Interactions",
            Tab::Behaviour => "Behaviour",
            Tab::Advanced => "Advanced",
        }
    }
}

/// Every field, for "Find a field": its label, tab, and whether it's under the tab's "Other".
const FIELDS: &[shell::Field<Tab>] = &[
    ("Name", Tab::Who, false),
    ("Subname", Tab::Who, false),
    ("Level", Tab::Who, false),
    ("Faction", Tab::Who, false),
    ("Rank (normal, elite, rare, boss)", Tab::Who, false),
    ("Creature type", Tab::Who, false),
    ("Beast family", Tab::Who, false),
    ("Class", Tab::Who, false),
    ("Civilian", Tab::Who, false),
    ("Racial leader", Tab::Who, false),
    ("Translations", Tab::Who, false),
    ("Displays (models) and their chances", Tab::Who, false),
    ("Size", Tab::Who, false),
    ("Mount (rides)", Tab::Who, false),
    ("Health ×", Tab::Fight, false),
    ("Damage ×", Tab::Fight, false),
    ("Armor ×", Tab::Fight, false),
    ("Mana ×", Tab::Fight, false),
    ("Damage school", Tab::Fight, false),
    ("Attack speed", Tab::Fight, false),
    ("Spell list", Tab::Fight, false),
    ("Weapons (equipment)", Tab::Fight, false),
    ("Experience ×", Tab::Fight, true),
    ("Resistances", Tab::Fight, true),
    ("Immune to schools", Tab::Fight, true),
    ("Immune to mechanics (stun, fear…)", Tab::Fight, true),
    ("Pet spell list", Tab::Fight, true),
    ("Casts on spawn", Tab::Fight, true),
    ("Totem spell", Tab::Fight, true),
    ("Auras", Tab::Fight, true),
    ("Kill loot (drops)", Tab::Drops, false),
    ("Pickpocket loot", Tab::Drops, false),
    ("Skinning loot", Tab::Drops, false),
    ("Money", Tab::Drops, false),
    ("Reputation on kill", Tab::Drops, false),
    ("NPC flags (quest giver, vendor, trainer…)", Tab::Services, false),
    ("Sells (vendor items)", Tab::Services, false),
    ("Teaches (trainer spells)", Tab::Services, false),
    ("Gossip (talks)", Tab::Services, false),
    ("Quests it starts and ends", Tab::Services, false),
    ("Movement (spawns)", Tab::Behaviour, false),
    ("Speed (walk, run)", Tab::Behaviour, false),
    ("Lives on (ground, water, air)", Tab::Behaviour, false),
    ("Aggro range", Tab::Behaviour, false),
    ("AI (EventAI events)", Tab::Behaviour, false),
    ("Calls for help", Tab::Behaviour, true),
    ("Leash range", Tab::Behaviour, true),
    ("Script", Tab::Behaviour, true),
    ("Every column", Tab::Advanced, false),
];

/// Names from the database and the client, rebuilt when they change.
#[derive(Default)]
pub(crate) struct Names {
    pub(crate) items: Lookup,
    pub(crate) quests: Lookup,
    /// `CreatureDisplayInfo` id → its model's name and a creature that uses it.
    pub(crate) displays: Lookup,
    /// `CreatureDisplayInfo` id → the size the server uses when the template's is 0.
    pub(crate) scales: HashMap<u32, f32>,
    built: (usize, usize, usize, bool, u64),
}

/// Ways of leaving the creature being edited; with unsaved changes each asks first.
#[derive(Clone, Copy)]
enum Leave {
    Close,
    /// 🎯 Go to: find its spawn (from the camera's map and position), then close.
    GoTo(u32, u32, [f32; 3]),
    Switch(u32),
    Open(crate::windows::Win),
    /// Open a quest in the quest editor.
    Quest(u32),
    /// Close and place one in the world.
    Place(u32),
    /// Open an item in the item editor.
    Item(u32),
    /// Open a display in the display editor.
    Display(u32, &'static str),
}

/// The delete prompt's state.
use crate::editor_shell::Deleting;

impl CreatureEditor {
    fn revert(&mut self) {
        if let Some(l) = &self.loaded {
            self.edit = Some(l.record.clone());
            self.shown.clear();
        }
        self.inline.revert();
        // Read it again next frame: what was loaded may be stale after an undo.
        self.gen = u64::MAX;
    }

    fn save(&self, db: &mut Db) {
        if let (Some(l), Some(e)) = (&self.loaded, &self.edit) {
            let name = e
                .rows(TEMPLATE)
                .get(self.row)
                .map(|r| record::text(r, "name"))
                .unwrap_or_default();
            let label = format!("Edit creature {name} ({})", l.entry);
            let lists = self.inline.saves(l.entry, self.row);
            let promotes = self.inline.promotes(self.row);
            db.save_creature(l.clone(), e.clone(), lists, promotes, label);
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
                db.find_spawn(SpawnKind::Creature, entry, map, pos);
            }
            Leave::Switch(entry) => self.open_creature(db, entry),
            Leave::Open(w) => {
                self.close();
                self.then_open = Some(w);
            }
            Leave::Quest(q) => {
                self.close();
                self.quest_wanted = Some(q);
            }
            Leave::Place(entry) => {
                self.close();
                self.place_wanted = Some(entry);
            }
            Leave::Item(entry) => {
                self.close();
                self.item_wanted = Some(entry);
            }
            Leave::Display(id, column) => {
                let name = self
                    .edit
                    .as_ref()
                    .and_then(|e| e.rows(crate::creatures::TEMPLATE).get(self.row))
                    .map(|r| record::text(r, "name"))
                    .unwrap_or_default();
                self.display_from = self.selected.map(|e| (e, name, column));
                self.close();
                self.display_wanted = Some(id);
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
        self.deleting = None;
    }

    fn dirty(&self) -> bool {
        match (&self.loaded, &self.edit) {
            (Some(l), Some(e)) => {
                l.record.parts != e.parts || self.inline.dirty(l.entry)
            }
            _ => false,
        }
    }

    /// Why the edits can't be saved yet.
    fn blocker(&self) -> Option<String> {
        let e = self.edit.as_ref()?;
        save_blocker(e, self.row).or_else(|| {
            let entry = self.loaded.as_ref()?.entry;
            self.inline.blocker(entry)
        })
    }

    fn open_creature(&mut self, db: &mut Db, entry: u32) {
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
        self.inline.clear();
        db.load_creature(entry);
    }
}

fn ptr<T>(a: &Arc<T>) -> usize {
    Arc::as_ptr(a) as *const u8 as usize
}

fn rebuild_names(
    names: &mut Names,
    db: &Db,
    displays: Option<&crate::models::DisplayTables>,
) {
    let key = (
        ptr(&db.items),
        ptr(&db.quests),
        ptr(&db.creatures),
        displays.is_some(),
        displays.map_or(0, |t| t.gen),
    );
    if names.built == key {
        return;
    }
    names.built = key;
    names.items = Lookup::new(db.items.to_vec());
    names.quests = Lookup::new(db.quests.iter().map(|q| (q.entry, q.title.clone())).collect());
    // A display reads as its model and a creature that wears it: "Gnoll · Hogger".
    let mut wearer: HashMap<u32, &str> = HashMap::new();
    for c in db.creatures.iter() {
        wearer.entry(c.display).or_insert(&c.name);
    }
    names.scales = displays
        .map(|t| {
            t.creatures
                .display_models()
                .filter_map(|(id, _)| Some((id, t.creatures.model(id)?.scale)))
                .collect()
        })
        .unwrap_or_default();
    names.displays = match displays {
        Some(t) => Lookup::new(
            t.creatures
                .display_models()
                .map(|(id, _)| {
                    let model = t
                        .creatures
                        .model(id)
                        .map(|m| model_name(&m.model_path))
                        .unwrap_or_default();
                    let name = match wearer.get(&id) {
                        Some(w) if !w.is_empty() => format!("{model} · {w}"),
                        _ => model,
                    };
                    (id, name)
                })
                .collect(),
        ),
        None => Lookup::default(),
    };
}

/// `Creature\Gnoll\Gnoll.mdx` → `Gnoll`.
fn model_name(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    file.split('.').next().unwrap_or(file).to_string()
}

/// The window.
#[allow(clippy::too_many_arguments)]
pub fn creature_window(
    mut contexts: EguiContexts,
    mut ed: ResMut<CreatureEditor>,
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
    // What a closed editor handed on: a quest to show, a creature to place.
    if let Some(q) = ed.quest_wanted.take() {
        quests.open = true;
        quests.open_request = Some(q);
    }
    if let Some(entry) = ed.place_wanted.take() {
        tool.place(SpawnKind::Creature, entry);
    }
    // An ✏ beside an NPC in the quest editor (which closed itself).
    if let Some(entry) = quests.creature_wanted.take() {
        ed.open_request = Some(entry);
    }
    if let Some(entry) = ed.open_request.take() {
        ed.open = true;
        ed.open_creature(&mut db, entry);
    }
    if !ed.open {
        return Ok(());
    }
    let mut went = false;
    if let Some(entry) = ed.going {
        if let Some(found) = db.found_spawn.take() {
            ed.going = None;
            match found {
                Ok(f) if f.kind == SpawnKind::Creature && f.entry == entry => {
                    teleport.write(crate::nav::Teleport {
                        map: f.map,
                        pos: f.pos,
                        view: crate::nav::TeleportView::Frame,
                    });
                    tool.select_when_here(f.kind, f.entry, f.pos);
                    went = true;
                }
                Ok(_) => {}
                Err(e) => db.notices.push(format!("Can't go to creature {entry}: {e}.")),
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
        db.load_creature_catalog();
        // Item and quest names come with the quest catalog.
        if db.quests.is_empty() {
            db.load_quest_catalog();
        }
        ed.asked = true;
    }
    // A delete done: it's gone from the editor; shared lists it kept are named.
    if let Some(done) = db.creature_deleted.take() {
        match done {
            Ok((entry, kept)) => {
                if ed.selected == Some(entry) {
                    ed.selected = None;
                    ed.loaded = None;
                    ed.edit = None;
                }
                for k in kept {
                    db.notices.push(format!("Not deleted: {k}."));
                }
            }
            Err(e) => db.notices.push(format!("Couldn't delete the creature: {e}")),
        }
    }
    if let Some(answer) = db.creature.take() {
        let saved = db.creature_saved.take();
        let after = if saved.is_some() { ed.after_save.take() } else { None };
        match answer {
            _ if saved == Some(false) => {}
            Ok(c) if Some(c.entry) == ed.selected => {
                let keep_row = ed.loaded.as_ref().is_some_and(|l| l.entry == c.entry)
                    && ed.row < c.record.rows(TEMPLATE).len();
                if !keep_row {
                    ed.row = c.effective().unwrap_or(0);
                    ed.shown.clear();
                }
                if !keep_row || saved == Some(true) {
                    // Saved (or another creature): its lists are read again.
                    ed.inline.clear();
                }
                ed.edit = Some(c.record.clone());
                ed.loaded = Some(*c);
            }
            Ok(_) => {}
            Err(e) => db.notices.push(format!("Creature: {e}")),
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
    // The history moved (an undo or redo, say): show what the sandbox has now. Unsaved edits
    // are left alone (Revert reads it again).
    if shell::history_moved(db.history_gen, &mut ed.gen) {
        if let (Some(entry), true) = (ed.selected, ed.loaded.is_some() && !ed.dirty()) {
            db.load_creature(entry);
        }
    }
    {
        let row = ed.edit.as_ref().and_then(|e| e.rows(TEMPLATE).get(ed.row));
        ed.inline.sync(
            &mut db,
            row,
            crate::list_editor::Owner::Creature,
            &crate::creature_drops::creature_kinds(),
        );
    }
    rebuild_names(&mut ed.names, &db, displays.as_deref());
    let selected_spawn = store
        .selected_spawn()
        .filter(|s| s.kind == SpawnKind::Creature)
        .map(|s| s.entry);

    let ctx = contexts.ctx_mut()?.clone();
    let here = (nav.map.unwrap_or(0), nav.pos);
    let busy = shell::busy(db.creature_busy, db.reads.creature > 0, "the creature").or_else(|| {
        (db.is_connected() && ed.inline.waiting()).then(|| "Reading its lists…".to_string())
    });
    let open = shell::window(
        &ctx,
        "forge_creature_editor",
        "Creature editor",
        LIST_WIDTH,
        busy.as_deref(),
        |left, right| {
            list(left, ed, &mut db);
            if detail(right, ed, &mut db, &catalogs, factions.as_deref(), here) {
                ed.wizard.start(&mut db, selected_spawn);
            }
        },
    );
    if let Some(entry) = crate::creature_wizard::window(
        &ctx,
        &mut ed.wizard,
        &ed.names,
        &catalogs,
        factions.as_deref(),
        &mut db,
    ) {
        ed.open_creature(&mut db, entry);
    }
    if went {
        ed.close();
    } else if !open && ed.ask.is_none() {
        ed.leave(&mut db, Leave::Close);
    }
    leave_prompt(&ctx, ed, &mut db);
    delete_prompt(&ctx, ed, &mut db);
    Ok(())
}

/// Leaving with unsaved changes: save, keep editing, or revert.
/// "Delete <Name>?" ([`shell::delete_prompt`]), once the plan has come.
fn delete_prompt(ctx: &egui::Context, ed: &mut CreatureEditor, db: &mut Db) {
    if let (Some(Deleting::Checking(entry)), Some(answer)) = (&ed.deleting, db.creature_delete_plan.take()) {
        let entry = *entry;
        ed.deleting = match answer {
            Ok(p) if p.entry == entry => Some(Deleting::Plan(p)),
            Ok(_) => None,
            Err(e) => {
                db.notices.push(format!("Can't delete creature {entry}: {e}"));
                None
            }
        };
    }
    let Some(state) = &ed.deleting else { return };
    match shell::delete_prompt(ctx, "forge_creature_delete", "creature", state, db.creature_busy) {
        Some(shell::DeleteAnswer::Delete(with_lists)) => {
            if let Deleting::Plan(p) = state {
                db.delete_creature(p.entry, with_lists);
            }
            ed.deleting = None;
        }
        Some(shell::DeleteAnswer::Cancel) => ed.deleting = None,
        None => {}
    }
}

fn leave_prompt(ctx: &egui::Context, ed: &mut CreatureEditor, db: &mut Db) {
    let Some(how) = ed.ask else { return };
    let verb = match how {
        Leave::Switch(_) => "switch",
        _ => "close",
    };
    let ok = shell::save_ok(db.sandbox_ready(), ed.blocker(), db.creature_busy);
    match shell::unsaved_prompt(ctx, "forge_creature_unsaved", "This creature", verb, ok) {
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
/// What the class field means (its ?, in the editor and the wizard).
pub(crate) const CLASS_HOVER: &str = "Sets its base health, damage, armor and mana at each level \
     (creature_classlevelstats): Paladins and Mages have mana, Warriors and Rogues don't. Only \
     these four exist for creatures: the server won't start with any other.";

/// Why `class` stops the server, if it does.
fn class_problem(class: i64) -> Option<String> {
    if CLASSES.iter().any(|(c, _)| *c == class) {
        None
    } else if class == 0 {
        Some("None: the server won't start".into())
    } else {
        Some(format!("Class {class}: the server won't start"))
    }
}

fn save_blocker(edit: &Record, row: usize) -> Option<String> {
    let r = edit.rows(TEMPLATE).get(row)?;
    if record::text(r, "name").trim().is_empty() {
        return Some("It needs a name".into());
    }
    if class_problem(int(r, "unit_class")).is_some() {
        return Some("It needs a class (General › Class): the server won't start without one".into());
    }
    if (1..=4).all(|i| int(r, &format!("display_id{i}")) == 0) {
        return Some("It needs a look (a display under Look)".into());
    }
    if (1..=4).any(|i| {
        int(r, &format!("display_id{i}")) == 0 && int(r, &format!("display_probability{i}")) != 0
    }) {
        return Some("Pick the display in the empty row under Look".into());
    }
    None
}

const LIST_WIDTH: f32 = 300.0;

fn list(ui: &mut egui::Ui, ed: &mut CreatureEditor, db: &mut Db) {
    let creatures: Arc<Vec<CreatureSummary>> = db.creatures.clone();
    let pick = shell::record_list(
        ui,
        "creatures",
        "Search: id, name or subname",
        "creatures",
        &mut ed.search,
        &creatures,
        db.is_connected(),
        ed.selected,
        |s| s.entry,
        |s, q| s.name_lc.contains(q) || s.subname_lc.contains(q),
        |s| {
            let sub = if s.subname.is_empty() { String::new() } else { format!("<{}>\n", s.subname) };
            let rank = RANKS
                .iter()
                .find(|(v, _)| *v == s.rank && *v != 0)
                .map(|(_, n)| format!(" {n}"))
                .unwrap_or_default();
            shell::ListRow {
                text: format!("{}  [{}]", s.name, levels(s.level_min, s.level_max)),
                color: None,
                more: (!s.subname.is_empty() || s.rank != 0)
                    .then(|| format!("{sub}Level {}{rank}", levels(s.level_min, s.level_max))),
            }
        },
    );
    if let Some(e) = pick {
        ed.open_creature(db, e);
    }
}

fn levels(min: i64, max: i64) -> String {
    if max > min {
        format!("{min}–{max}")
    } else {
        min.to_string()
    }
}

/// What the sections read besides the rows they edit.
pub(crate) struct View<'a> {
    pub(crate) lim: &'a Record,
    pub(crate) names: &'a Names,
    pub(crate) cat: &'a Catalogs,
    factions: Option<&'a crate::reaction::Factions>,
    /// A quest an Open asked for.
    quest: Cell<Option<u32>>,
    /// One-line text boxes' width: the value column, leaving room for the 🗑.
    text_w: Cell<f32>,
    /// The creature's entry.
    pub(crate) entry: u32,
    /// "Find a field" asked for a rare field: open the tab's "Other".
    open_other: bool,
    /// The creature's name (as edited).
    pub(crate) name: String,
    /// The list indexes the tab needs (Same as …, shared drop lists), once read.
    pub(crate) indexes: HashMap<&'static str, Arc<Vec<crate::lists::ListSummary>>>,
    /// The names forge gives shared lists.
    pub(crate) list_names: Arc<HashMap<(String, u32), String>>,
    /// An item an ✏ asked to open.
    pub(crate) open_item: Cell<Option<u32>>,
    /// A display an ✏ asked to open, and the column it's in.
    pub(crate) open_display: Cell<Option<(u32, &'static str)>>,
    /// Blizzard's usual loot chances (the loot boxes' Suggest), once read.
    pub(crate) loot_stats: Option<Arc<crate::loot_suggest::LootStats>>,
}

impl View<'_> {
    pub(crate) fn range(&self, column: &str) -> (i64, i64) {
        self.lim.limit(TEMPLATE, column)
    }

    /// What the in-place lists (drops, weapons) need from this editor.
    pub(crate) fn host(&self) -> crate::creature_drops::Host<'_> {
        crate::creature_drops::Host {
            owner: crate::list_editor::Owner::Creature,
            entry: self.entry,
            name: &self.name,
            indexes: &self.indexes,
            items: &self.names.items,
            open_item: &self.open_item,
            cat: self.cat,
            list_names: &self.list_names,
            loot: self.loot_stats.as_deref(),
        }
    }
}

/// The right side; returns whether "New creature" was clicked.
fn detail(
    ui: &mut egui::Ui,
    ed: &mut CreatureEditor,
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
    let blocker = ed.blocker();
    let counts = db.spawn_counts.clone();
    // Line 1: what's open, Revert │ Save │ ✚ New creature.
    let out = {
        let CreatureEditor { loaded, edit, row, selected, .. } = &mut *ed;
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
                noun: "creature",
                name,
                color: None,
                entry: loaded.as_ref().map_or(0, |l| l.entry),
                rows,
                row,
                effective: loaded.as_ref().and_then(|l| l.effective()),
                selected: selected.is_some(),
                dirty,
                ready,
                busy: db.creature_busy,
                blocker,
                new_hover: "Make a creature step by step",
            },
        )
    };
    // The subname under the name, as the game shows it: <Subname>.
    if let Some(sub) = ed
        .edit
        .as_ref()
        .and_then(|e| e.rows(TEMPLATE).get(ed.row))
        .map(|r| record::text(r, "subname"))
        .filter(|s| !s.trim().is_empty())
    {
        ui.label(egui::RichText::new(format!("<{sub}>")).weak());
    }
    let new_creature = out.new;
    if out.save {
        ed.save(db);
    }
    if out.revert {
        ed.revert();
    }
    // Line 2: its spawns, and delete.
    if let Some(l) = &ed.loaded {
        ui.horizontal(|ui| {
            goto = shell::spawns_button(ui, counts.as_ref().map(|c| c.get(SpawnKind::Creature, l.entry)));
            place = shell::small_action(
                ui,
                "✚ Place one",
                ready,
                "Close the editor and place one in the world (as N does)",
                crate::editing::NEEDS_SANDBOX,
            );
            delete = shell::small_action(
                ui,
                "🗑 Delete creature",
                ready && !dirty,
                "Delete this creature (asks first, and says what goes and what stays)",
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
            db.plan_creature_delete(entry);
            ed.deleting = Some(Deleting::Checking(entry));
        }
    }

    // The summary line (each part opens its tab), the tabs and "Find a field".
    if let Some(q) = ed.edit.as_ref().and_then(|e| e.rows(TEMPLATE).get(ed.row)) {
        if let Some(t) = shell::summary(ui, &summary(q), &mut |_, _| {}) {
            ed.tab = t;
        }
    }
    shell::tabs(ui, &mut ed.tab, &mut ed.find, FIELDS, &mut ed.open_other);
    let tab = ed.tab;
    let open_other = std::mem::take(&mut ed.open_other);
    let indexes = match tab {
        Tab::Drops => crate::creature_drops::indexes(
            db,
            &[lists::LOOT.key, lists::PICKPOCKET.key, lists::SKINNING.key, lists::REFERENCE.key],
        ),
        Tab::Fight => crate::creature_drops::indexes(db, &[lists::EQUIPMENT.key, lists::SPELLS.key]),
        Tab::Services => crate::creature_drops::indexes(
            db,
            &[
                lists::VENDOR.key,
                lists::VENDOR_TEMPLATE.key,
                lists::TRAINER.key,
                lists::TRAINER_TEMPLATE.key,
                lists::GOSSIP.key,
            ],
        ),
        _ => HashMap::new(),
    };
    let list_names = db.list_names();
    let CreatureEditor {
        loaded,
        edit,
        row,
        names,
        locale,
        shown,
        inline,
        ..
    } = ed;
    let (Some(loaded), Some(edit)) = (loaded.as_ref(), edit.as_mut()) else {
        return new_creature;
    };
    let view = View {
        lim: &loaded.record,
        names,
        cat,
        factions,
        quest: Cell::new(None),
        text_w: Cell::new(300.0),
        entry: loaded.entry,
        open_other,
        name: edit
            .rows(TEMPLATE)
            .get(*row)
            .map(|r| record::text(r, "name"))
            .unwrap_or_default(),
        indexes,
        list_names,
        open_item: Cell::new(None),
        open_display: Cell::new(None),
        loot_stats: if tab == Tab::Drops { db.loot_stats() } else { None },
    };
    let defaults = loaded.record.defaults.get(TEMPLATE).cloned().unwrap_or_default();
    facets::every(|| {
        {
        let out = fields::scroll()
            .id_salt(("forge_creature_detail", tab.name()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                view.text_w.set(text_width(ui));
                if *row >= edit.rows(TEMPLATE).len() {
                    return;
                }
                let r = *row;
                let d = &defaults;
                match tab {
                    Tab::Who => {
                        basics(ui, &mut edit.rows_mut(TEMPLATE)[r], d, shown, &view);
                        look(ui, &mut edit.rows_mut(TEMPLATE)[r], &view);
                        translations(ui, edit, loaded, locale);
                    }
                    Tab::Fight => {
                        combat(ui, &mut edit.rows_mut(TEMPLATE)[r], d, shown, &view, inline);
                    }
                    Tab::Drops => {
                        let q = &mut edit.rows_mut(TEMPLATE)[r];
                        crate::creature_drops::drops(ui, q, &view, inline);
                        reputation(ui, edit, loaded, &view);
                    }
                    Tab::Services => {
                        services(ui, &mut edit.rows_mut(TEMPLATE)[r], &view);
                        crate::creature_drops::trade(
                            ui,
                            &mut edit.rows_mut(TEMPLATE)[r],
                            &view,
                            inline,
                            &crate::creature_drops::SELLS,
                            |_, _| {},
                        );
                        teaches(ui, &mut edit.rows_mut(TEMPLATE)[r], d, &view, inline);
                        crate::creature_drops::gossip(ui, &mut edit.rows_mut(TEMPLATE)[r], &view, inline);
                        quests(ui, loaded, &view);
                    }
                    Tab::Behaviour => movement(ui, &mut edit.rows_mut(TEMPLATE)[r], d, shown, &view, inline),
                    Tab::Advanced => all_columns(ui, &mut edit.rows_mut(TEMPLATE)[r], &view),
                }
            });
        crate::table::guard(ui, &out, &format!("Creature editor › {}", tab.name()));
        out.inner
    };
    });
    let quest = view.quest.get();
    let item = view.open_item.get();
    let display = view.open_display.get();
    if let Some(q) = quest {
        ed.leave(db, Leave::Quest(q));
    } else if let Some(i) = item {
        ed.leave(db, Leave::Item(i));
    } else if let Some(d) = display {
        ed.leave(db, Leave::Display(d.0, d.1));
    }
    new_creature
}

/// The summary line: its level and type ("Level 10–12 humanoid"), opening Who.
fn summary(q: &Row) -> Vec<(String, Tab)> {
    let (lo, hi) = (int(q, "level_min"), int(q, "level_max"));
    let level = if hi > lo { format!("Level {lo}–{hi}") } else { format!("Level {lo}") };
    let kind = TYPES
        .iter()
        .find(|t| t.0 == int(q, "type") && !matches!(t.0, 0 | 10))
        .map(|t| t.1.to_lowercase());
    let who = [Some(level), kind].into_iter().flatten().collect::<Vec<_>>().join(" ");
    vec![(who, Tab::Who)]
}

/// A one-line text box's width in a section's grid: what's left of the pane after the label
/// column and the 🗑 (so the 🗑 always fits).
/// The server's elites: every rank but normal (0) and rare (4) (`Creature::IsElite`).
fn is_elite(rank: i64) -> bool {
    rank != 0 && rank != 4
}

/// The XP a kill gives a player of the creature's own level (VMaNGOS `MaNGOS::XP::Gain` at
/// server rate 1; `dungeon`: in a 5-man dungeon, where elites give 2.5× instead of 2×).
fn kill_xp(level: i64, rank: i64, mult: f64, dungeon: bool) -> i64 {
    let base = (level * 5 + 45) as f64;
    let elite = match (is_elite(rank), dungeon) {
        (false, _) => 1.0,
        (true, false) => 2.0,
        (true, true) => 2.5,
    };
    (base * elite * mult) as i64
}

pub(crate) fn text_width(ui: &egui::Ui) -> f32 {
    (ui.available_width() - facets::LABEL_WIDTH - 70.0).max(160.0)
}

type F<'a> = Facet<View<'a>>;

#[allow(clippy::too_many_arguments)]
fn facet_section<'a>(
    ui: &mut egui::Ui,
    title: &str,
    note: Option<&str>,
    _what: &str,
    q: &mut Row,
    d: &Row,
    shown: &mut Shown,
    v: &View<'a>,
    list: &[F<'a>],
) {
    shell::facet_section(ui, title, note, v.open_other, q, d, shown, v, list);
}

/// Named values for a choice list.
fn opts(list: &[(i64, &str)]) -> Vec<(i64, String)> {
    list.iter().map(|(v, n)| (*v, n.to_string())).collect()
}

pub(crate) const RANKS: &[(i64, &str)] = &[
    (0, "Normal"),
    (1, "Elite"),
    (2, "Rare elite"),
    (3, "Boss"),
    (4, "Rare"),
];

pub(crate) const TYPES: &[(i64, &str)] = &[
    (0, "None"),
    (1, "Beast"),
    (2, "Dragonkin"),
    (3, "Demon"),
    (4, "Elemental"),
    (5, "Giant"),
    (6, "Undead"),
    (7, "Humanoid"),
    (8, "Critter"),
    (9, "Mechanical"),
    (10, "Not specified"),
    (11, "Totem"),
];

const FAMILIES: &[(i64, &str)] = &[
    (0, "None"),
    (1, "Wolf"),
    (2, "Cat"),
    (3, "Spider"),
    (4, "Bear"),
    (5, "Boar"),
    (6, "Crocolisk"),
    (7, "Carrion bird"),
    (8, "Crab"),
    (9, "Gorilla"),
    (11, "Raptor"),
    (12, "Tallstrider"),
    (15, "Felhunter"),
    (16, "Voidwalker"),
    (17, "Succubus"),
    (19, "Doomguard"),
    (20, "Scorpid"),
    (21, "Turtle"),
    (23, "Imp"),
    (24, "Bat"),
    (25, "Hyena"),
    (26, "Owl"),
    (27, "Wind serpent"),
];

/// The classes `creature_classlevelstats` has: mangosd won't start with a creature of any
/// other (0 included: it exits at "Missing creature CLS data").
pub(crate) const CLASSES: &[(i64, &str)] = &[
    (1, "Warrior"),
    (2, "Paladin"),
    (4, "Rogue"),
    (8, "Mage"),
];

/// `npc_flags` (`UNIT_NPC_FLAG_*`, 1.12).
pub(crate) const NPC_FLAGS: &[(&str, i64, &str)] = &[
    ("npc_flags", 0x1, "Gossip"),
    ("npc_flags", 0x2, "Quest giver"),
    ("npc_flags", 0x4, "Vendor"),
    ("npc_flags", 0x8, "Flight master"),
    ("npc_flags", 0x10, "Trainer"),
    ("npc_flags", 0x20, "Spirit healer"),
    ("npc_flags", 0x40, "Spirit guide"),
    ("npc_flags", 0x80, "Innkeeper"),
    ("npc_flags", 0x100, "Banker"),
    ("npc_flags", 0x200, "Petitioner"),
    ("npc_flags", 0x400, "Tabard designer"),
    ("npc_flags", 0x800, "Battlemaster"),
    ("npc_flags", 0x1000, "Auctioneer"),
    ("npc_flags", 0x2000, "Stable master"),
    ("npc_flags", 0x4000, "Repairs"),
];

const SCHOOLS: &[(i64, &str)] = &[
    (0, "Physical"),
    (1, "Holy"),
    (2, "Fire"),
    (3, "Nature"),
    (4, "Frost"),
    (5, "Shadow"),
    (6, "Arcane"),
];

const SCHOOL_IMMUNE: &[(&str, i64, &str)] = &[
    ("school_immune_mask", 0x1, "Physical"),
    ("school_immune_mask", 0x2, "Holy"),
    ("school_immune_mask", 0x4, "Fire"),
    ("school_immune_mask", 0x8, "Nature"),
    ("school_immune_mask", 0x10, "Frost"),
    ("school_immune_mask", 0x20, "Shadow"),
    ("school_immune_mask", 0x40, "Arcane"),
];

/// `mechanic_immune_mask`: bit (mechanic − 1) per `Mechanics`.
const MECHANIC_IMMUNE: &[(&str, i64, &str)] = &[
    ("mechanic_immune_mask", 1 << 0, "Charm"),
    ("mechanic_immune_mask", 1 << 1, "Disorient"),
    ("mechanic_immune_mask", 1 << 2, "Disarm"),
    ("mechanic_immune_mask", 1 << 3, "Distract"),
    ("mechanic_immune_mask", 1 << 4, "Fear"),
    ("mechanic_immune_mask", 1 << 5, "Fumble"),
    ("mechanic_immune_mask", 1 << 6, "Root"),
    ("mechanic_immune_mask", 1 << 7, "Pacify"),
    ("mechanic_immune_mask", 1 << 8, "Silence"),
    ("mechanic_immune_mask", 1 << 9, "Sleep"),
    ("mechanic_immune_mask", 1 << 10, "Snare"),
    ("mechanic_immune_mask", 1 << 11, "Stun"),
    ("mechanic_immune_mask", 1 << 12, "Freeze"),
    ("mechanic_immune_mask", 1 << 13, "Knockout"),
    ("mechanic_immune_mask", 1 << 14, "Bleed"),
    ("mechanic_immune_mask", 1 << 15, "Bandage"),
    ("mechanic_immune_mask", 1 << 16, "Polymorph"),
    ("mechanic_immune_mask", 1 << 17, "Banish"),
    ("mechanic_immune_mask", 1 << 18, "Shield"),
    ("mechanic_immune_mask", 1 << 19, "Shackle"),
    ("mechanic_immune_mask", 1 << 20, "Mount"),
    ("mechanic_immune_mask", 1 << 21, "Persuade"),
    ("mechanic_immune_mask", 1 << 22, "Turn"),
    ("mechanic_immune_mask", 1 << 23, "Horror"),
    ("mechanic_immune_mask", 1 << 24, "Invulnerability"),
    ("mechanic_immune_mask", 1 << 25, "Interrupt"),
    ("mechanic_immune_mask", 1 << 26, "Daze"),
    ("mechanic_immune_mask", 1 << 27, "Discovery"),
    ("mechanic_immune_mask", 1 << 28, "Immune shield"),
    ("mechanic_immune_mask", 1 << 29, "Sap"),
];

const INHABIT: &[(&str, i64, &str)] = &[
    ("inhabit_type", 0x1, "Ground"),
    ("inhabit_type", 0x2, "Water"),
    ("inhabit_type", 0x4, "Air"),
];

const MOVEMENT: &[(i64, &str)] = &[(0, "Stays put"), (1, "Wanders"), (2, "Follows waypoints")];

const TRAINER_TYPES: &[(i64, &str)] = &[
    (0, "Class"),
    (1, "Mounts"),
    (2, "Professions"),
    (3, "Pets"),
];

const STANDINGS: &[(i64, &str)] = &[
    (0, "Hated"),
    (1, "Hostile"),
    (2, "Unfriendly"),
    (3, "Neutral"),
    (4, "Friendly"),
    (5, "Honored"),
    (6, "Revered"),
    (7, "Exalted"),
];

/// A faction template field, with the colour the world shows its creatures in (`object`: a
/// gameobject's, where none is VMaNGOS' "wild object").
pub(crate) fn faction(
    ui: &mut egui::Ui,
    salt: &str,
    row: &mut Row,
    templates: &Lookup,
    factions: Option<&crate::reaction::Factions>,
    object: bool,
) {
    ui.horizontal(|ui| {
        fields::id(ui, salt, row, "faction", templates, 1);
        if object && int(row, "faction") == 0 {
            // VMaNGOS' "wild object": hostile when asked, never friendly (GameObject.cpp).
            ui.label(egui::RichText::new("• A wild object").weak());
            return;
        }
        let t = crate::reaction::faction_tint(int(row, "faction").max(0) as u32, factions);
        let text = match t {
            crate::reaction::Tint::Hostile => "• Hostile",
            crate::reaction::Tint::Unfriendly => "• Unfriendly",
            crate::reaction::Tint::Neutral => "• Neutral",
            _ => "• Friendly",
        };
        // The palette's bytes are authored raw (`reaction::Tint::color`).
        let c = t.color().to_linear();
        let color = egui::Color32::from_rgb(
            (c.red * 255.0) as u8,
            (c.green * 255.0) as u8,
            (c.blue * 255.0) as u8,
        );
        ui.colored_label(color, text);
    });
}

fn basics(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    let list: Vec<F> = vec![
        F::new("name", "Name", "Shown over its head, on the target frame and in chat when it speaks.", &["name"], |ui, q, v| {
            fields::line(ui, q, "name", v.text_w.get());
        })
        .always(),
        F::new("subname", "Subname", "The line in angle brackets under its name, such as <Weapon Merchant> or <Stormwind Guard>. Empty = none.", &["subname"], |ui, q, v| {
            fields::line(ui, q, "subname", v.text_w.get());
        }),
        F::new("level", "Level", "Each spawn gets a level picked at random in this range (the same number twice = always that level). Its health, damage, armor and mana come from its class at that level, times the multipliers under Fight.", &["level_min", "level_max"], |ui, q, v| {
            ui.horizontal(|ui| {
                fields::number(ui, q, "level_min", v.range("level_min"));
                ui.label("to");
                fields::number(ui, q, "level_max", v.range("level_max"));
            });
            if int(q, "level_max") < int(q, "level_min") {
                let m = int(q, "level_min");
                set_int(q, "level_max", m);
            }
        })
        .always(),
        F::new("faction", "Faction", "Its faction template (FactionTemplate.dbc): whom it's friendly, neutral or hostile to, and so the colour of its name. The word beside it is how players see it: Hostile attacks both sides, Unfriendly and Neutral are that to both, Friendly is friendly to at least one side (green in the world).", &["faction"], |ui, q, v| {
            faction(ui, "creature_faction", q, &v.cat.faction_templates, v.factions, false);
        })
        .always(),
        F::new("rank", "Rank", "Normal; Elite (gold dragon on the portrait, double kill XP); Rare elite (silver dragon, elite); Boss (a skull instead of a level, elite); Rare (silver dragon, normal XP).", &["rank"], |ui, q, _| {
            fields::choice(ui, "rank", q, "rank", &opts(RANKS));
        }),
        F::new("type", "Creature type", "Beast, Humanoid, Undead and so on. Spells and abilities check it (Hibernate takes beasts, Shackle Undead undead, Polymorph humanoids and beasts), as do hunters' tracking and skinning (beasts).", &["type"], |ui, q, _| {
            fields::choice(ui, "type", q, "type", &opts(TYPES));
        }),
        F::new("family", "Beast family", "For beasts: its family (Wolf, Cat, Bear …), which decides whether hunters can tame it and which abilities it can learn as a pet. None for everything else.", &["pet_family"], |ui, q, _| {
            fields::choice(ui, "family", q, "pet_family", &opts(FAMILIES));
        }),
        F::new("class", "Class", CLASS_HOVER, &["unit_class"], |ui, q, _| {
            ui.horizontal(|ui| {
                fields::choice(ui, "class", q, "unit_class", &opts(CLASSES));
                if let Some(why) = class_problem(int(q, "unit_class")) {
                    ui.label(egui::RichText::new(why).color(egui::Color32::from_rgb(240, 120, 100)));
                }
            });
        }),
        F::new("civilian", "Civilian", "Killing it as a player of the other side is a dishonorable kill (it costs honor). Civilians also don't attack players on sight.", &["civilian"], |ui, q, _| {
            yes_no(ui, q, "civilian");
        }),
        F::new("leader", "Racial leader", "A racial leader (Thrall, Magni …): killing it gives the other side's players the racial leader honor reward.", &["racial_leader"], |ui, q, _| {
            yes_no(ui, q, "racial_leader");
        }),
    ];
    facet_section(ui, "General", None, "…", q, d, shown, v, &list);
}

fn yes_no(ui: &mut egui::Ui, q: &mut Row, col: &str) {
    let mut on = int(q, col) != 0;
    if ui.checkbox(&mut on, "").changed() {
        set_int(q, col, on as i64);
    }
}

/// The display slots, their chances and sizes; the mount; the equipment set.
fn look(ui: &mut egui::Ui, q: &mut Row, v: &View) {
    heading(ui, "Display", None);
    // Displays: the used slots (a display, or a chance: one just added), in order.
    let used: Vec<usize> = (1..=4)
        .filter(|i| {
            int(q, &format!("display_id{i}")) != 0 || int(q, &format!("display_probability{i}")) != 0
        })
        .collect();
    let free = (1..=4).find(|i| !used.contains(i));
    let out = crate::listbox::list_box(
        ui,
        "displays",
        "Displays",
        "The models it can look like. Each spawn picks one when it appears, by their chances. At most 4.",
        |_| {},
        &[
            ("Display", "A model with its skin (a CreatureDisplayInfo.dbc id). The name after it is the model file and the first creature using it."),
            ("Chance", "How likely this one is, against the others' chances (100 and 100 = half each)."),
            ("Size", "Its scale (1 = normal, 2 = twice as big). 0 = the size the model has in the client's data, shown after it."),
        ],
        0,
        used.len(),
        |c, n| {
            let i = used[n];
            let (id, chance, scale) = (
                format!("display_id{i}"),
                format!("display_probability{i}"),
                format!("display_scale{i}"),
            );
            c.cell(|ui| ui.push_id(("display", i), |ui| {
                ui.horizontal(|ui| {
                    fields::id(ui, &id, q, &id, &v.names.displays, 1);
                    display_edit(ui, int(q, &id), ["display_id1", "display_id2", "display_id3", "display_id4"][i - 1], v);
                });
            }));
            c.cell(|ui| fields::number(ui, q, &chance, v.range(&chance)));
            c.cell(|ui| ui.horizontal(|ui| {
                fields::decimal(ui, q, &scale);
                if crate::record::float(q, &scale) == 0.0 {
                    let own = v.names.scales.get(&(int(q, &id).max(0) as u32)).copied().unwrap_or(1.0);
                    ui.label(egui::RichText::new(format!("model's own (×{})", trim_f(own))).weak());
                }
            }));
        },
        match free {
            Some(_) => crate::listbox::Plus::Button,
            None => crate::listbox::Plus::Off("A creature has at most 4 displays"),
        },
    );
    if let (true, Some(i)) = (out.add, free) {
        set_int(q, &format!("display_id{i}"), 0);
        set_int(q, &format!("display_probability{i}"), if used.is_empty() { 100 } else { 1 });
    }
    if let Some(n) = out.remove {
        // Later slots move up, so the used ones stay first.
        let mut slots: Vec<(i64, i64, f64)> = (1..=4)
            .map(|k| {
                (
                    int(q, &format!("display_id{k}")),
                    int(q, &format!("display_probability{k}")),
                    crate::record::float(q, &format!("display_scale{k}")),
                )
            })
            .collect();
        slots.remove(used[n] - 1);
        slots.push((0, 0, 0.0));
        for (k, (id, p, sc)) in slots.into_iter().enumerate() {
            let k = k + 1;
            set_int(q, &format!("display_id{k}"), id);
            set_int(q, &format!("display_probability{k}"), p);
            crate::record::set_float(q, &format!("display_scale{k}"), sc);
        }
    }
    // The server picks by chance / total: the total follows the chances.
    let total: i64 = (1..=4)
        .filter(|i| int(q, &format!("display_id{i}")) != 0)
        .map(|i| int(q, &format!("display_probability{i}")))
        .sum();
    if int(q, "display_total_probability") != total {
        set_int(q, "display_total_probability", total);
    }
    ui.add_space(4.0);
    facets::grid(ui, "look_mount", |ui| {
        facets::label(
            ui,
            "Rides",
            "A mount it sits on (a creature display: a horse, a wolf, a kodo …). 0 = it's on foot.",
        );
        facets::value(ui, |ui| {
            ui.push_id("mount", |ui| {
                ui.horizontal(|ui| {
                    fields::id(ui, "mount", q, "mount_display_id", &v.names.displays, 1);
                    display_edit(ui, int(q, "mount_display_id"), "mount_display_id", v);
                });
            });
        });
        ui.label("");
        ui.end_row();
    });
    end_section(ui);
}



/// ✏ beside a display: open it in the display editor (nothing for none).
fn display_edit(ui: &mut egui::Ui, id: i64, column: &'static str, v: &View) {
    if id > 0 && fields::edit_button(ui, "Open it in the display editor") {
        v.open_display.set(Some((id as u32, column)));
    }
}

/// 1.25 → "1.25", 1.0 → "1".
fn trim_f(x: f32) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn combat(
    ui: &mut egui::Ui,
    q: &mut Row,
    d: &Row,
    shown: &mut Shown,
    v: &View,
    inline: &mut crate::creature_drops::Inline,
) {
    let list: Vec<F> = vec![
        F::new("health", "Health ×", "Its health is its class's base health at its level times this (1 = the usual).", &["health_multiplier"], |ui, q, _| {
            fields::decimal(ui, q, "health_multiplier");
        })
        .always(),
        F::new("damage", "Damage ×", "Its melee damage is its class's base damage at its level times this (1 = the usual). Variance spreads its hits: each hit lands between average × (1 − variance) and average × (1 + variance).", &["damage_multiplier", "damage_variance"], |ui, q, _| {
            ui.horizontal(|ui| {
                fields::decimal(ui, q, "damage_multiplier");
                ui.label("variance");
                fields::decimal(ui, q, "damage_variance");
            });
        })
        .always(),
        F::new("armor", "Armor ×", "Its armor is its class's base armor at its level times this (1 = the usual). Armor lowers the physical damage it takes.", &["armor_multiplier"], |ui, q, _| {
            fields::decimal(ui, q, "armor_multiplier");
        }),
        F::new("mana", "Mana ×", "Its mana is its class's base mana at its level times this. Only Paladins and Mages have mana.", &["mana_multiplier"], |ui, q, _| {
            fields::decimal(ui, q, "mana_multiplier");
        }),
        F::new("xp", "Experience ×", "Kill XP is worked out by the server at each kill (VMaNGOS Formulas.h): player level × 5 + 45, plus 5% per level the creature is above the player (up to +20%), less as it turns grey; ×2 for an elite, ×2.5 for an elite in a 5-man dungeon; then × this multiplier and the server's XP rate. 0 = no XP. The number after the box is what a player of its own level gets.", &["xp_multiplier"], |ui, q, _| {
            ui.horizontal_wrapped(|ui| {
                fields::decimal(ui, q, "xp_multiplier");
                let (lo, hi) = (int(q, "level_min").max(1), int(q, "level_max").max(1));
                let (rank, mult) = (int(q, "rank"), record::float(q, "xp_multiplier"));
                let text = if hi > lo {
                    format!("= {}–{} XP to a player of its level", kill_xp(lo, rank, mult, false), kill_xp(hi, rank, mult, false))
                } else {
                    format!("= {} XP to a player of its level", kill_xp(lo, rank, mult, false))
                };
                let text = if is_elite(rank) {
                    format!("{text} ({} in a 5-man dungeon)", kill_xp(lo, rank, mult, true))
                } else {
                    text
                };
                ui.label(egui::RichText::new(text).weak());
            });
        })
        .rare(),
        F::new("school", "Damage school", "The kind of damage its melee hits do: physical (lowered by armor) or a magic school (lowered by that resistance).", &["damage_school"], |ui, q, _| {
            fields::choice(ui, "school", q, "damage_school", &opts(SCHOOLS));
        }),
        F::new(
            "speed",
            "Attack speed (ms)",
            "Milliseconds between its melee swings, and between its ranged shots (2000 = 2 s). Its damage per hit doesn't change with it.",
            &["base_attack_time", "ranged_attack_time"],
            |ui, q, v| {
                ui.horizontal(|ui| {
                    fields::number(ui, q, "base_attack_time", v.range("base_attack_time"));
                    ui.label("ranged");
                    fields::number(ui, q, "ranged_attack_time", v.range("ranged_attack_time"));
                });
            },
        ),
        F::new(
            "res",
            "Resistances",
            "Its resistance to each magic school: less damage taken from that school, and its spells resisted more often.",
            &["holy_res", "fire_res", "nature_res", "frost_res", "shadow_res", "arcane_res"],
            |ui, q, v| {
                ui.horizontal_wrapped(|ui| {
                    for (c, n) in [
                        ("holy_res", "holy"),
                        ("fire_res", "fire"),
                        ("nature_res", "nature"),
                        ("frost_res", "frost"),
                        ("shadow_res", "shadow"),
                        ("arcane_res", "arcane"),
                    ] {
                        ui.label(n);
                        fields::number(ui, q, c, v.range(c));
                    }
                });
            },
        )
        .rare(),
        F::new("schools", "Immune to schools", "Schools of magic that can't hurt or affect it at all.", &["school_immune_mask"], |ui, q, _| {
            fields::tags(ui, "schools", q, SCHOOL_IMMUNE, &[]);
        })
        .rare(),
        F::new("mechanics", "Immune to", "Effects that never work on it: stuns, fear, roots, slows, silences, polymorph and so on. Bosses are usually immune to most.", &["mechanic_immune_mask"], |ui, q, _| {
            fields::tags(ui, "mechanics", q, MECHANIC_IMMUNE, &[]);
        })
        .rare(),
        F::new("petspells", "Pet spell list", "When it's a player's pet (tamed, summoned or charmed): the spells on its pet bar (a CreatureSpellData.dbc id). 0 = none.", &["pet_spell_list_id"], |ui, q, v| {
            fields::number(ui, q, "pet_spell_list_id", v.range("pet_spell_list_id"));
        })
        .rare(),
        F::new("spawnspell", "Casts on spawn", "A spell it casts on itself as it spawns (a visual, a shield, a stealth). 0 = none.", &["spawn_spell_id"], |ui, q, v| {
            fields::id(ui, "spawn_spell", q, "spawn_spell_id", &v.cat.spells, 1);
        })
        .rare(),
        F::new("totem", "Totem spell", "For a totem: the spell the totem casts when placed. 0 = none.", &["totem_spell_id"], |ui, q, v| {
            fields::id(ui, "totem_spell", q, "totem_spell_id", &v.cat.spells, 1);
        })
        .rare(),
        F::new("auras", "Auras (spell ids)", "Spells it always has on it (an aura of light, a permanent buff), as spell ids separated by spaces. Empty = none.", &["auras"], |ui, q, v| {
            fields::line(ui, q, "auras", v.text_w.get());
        })
        .rare(),
    ];
    heading(
        ui,
        "Combat",
        None,
    );
    facets::grid(ui, "Fight", |ui| facets::rows(ui, q, d, &list, shown, v));
    crate::creature_drops::weapons(ui, q, v, inline);
    crate::creature_drops::spell_list(ui, q, v, inline);
    ui.add_space(4.0);
    facets::other(ui, "Fight", v.open_other, q, d, &list, v);
    end_section(ui);
}

fn movement(
    ui: &mut egui::Ui,
    q: &mut Row,
    d: &Row,
    shown: &mut Shown,
    v: &View,
    inline: &mut crate::creature_drops::Inline,
) {
    let list: Vec<F> = vec![
        F::new("move", "Spawns", "How new spawns of it move: stand still, wander about their spawn point, or follow their waypoints. Each spawn keeps its own setting once placed.", &["movement_type"], |ui, q, _| {
            fields::choice(ui, "movement", q, "movement_type", &opts(MOVEMENT));
        })
        .always(),
        F::new("speeds", "Speed", "How fast it walks and runs, as multipliers (1 = the usual walking or running speed).", &["speed_walk", "speed_run"], |ui, q, _| {
            ui.horizontal(|ui| {
                ui.label("walk");
                fields::decimal(ui, q, "speed_walk");
                ui.label("run");
                fields::decimal(ui, q, "speed_run");
            });
        }),
        F::new("inhabit", "Lives on", "Where it can go: on the ground, in water, in the air. A creature can't chase players anywhere else; it gives up and goes back instead.", &["inhabit_type"], |ui, q, _| {
            fields::tags(ui, "inhabit", q, INHABIT, &[]);
        }),
        F::new("aggro", "Aggro range (yd)", "How close a hostile player must come before it attacks (in yards). 0 = it never starts a fight.", &["detection_range"], |ui, q, _| {
            fields::decimal(ui, q, "detection_range");
        }),
        F::new("help", "Calls for help (yd)", "When it's attacked, friends of its faction within this many yards join in. 0 = it never calls.", &["call_for_help_range"], |ui, q, _| {
            fields::decimal(ui, q, "call_for_help_range");
        })
        .rare(),
        F::new("leash", "Leash range (yd)", "How far it chases from where it started fighting before giving up and running home (in yards). 0 = the server's default.", &["leash_range"], |ui, q, _| {
            fields::decimal(ui, q, "leash_range");
        })
        .rare(),
        F::new("ai", "AI", "What drives it in combat. Default: the server picks (most creatures melee and cast their spell list). EventAI: runs its AI events (the box below). GuardAI: city guards. NullAI: does nothing. TotemAI: totems. BasicAI: plain melee.", &["ai_name"], |ui, q, _| crate::creature_lists::ai(ui, q)),
        F::new("script", "Script", "The name of a C++ script compiled into the server (VMaNGOS' scripts) that takes it over. Empty = none.", &["script_name"], |ui, q, v| {
            fields::line(ui, q, "script_name", v.text_w.get());
        })
        .rare(),
    ];
    heading(ui, "Behaviour", None);
    facets::grid(ui, "Behaviour", |ui| facets::rows(ui, q, d, &list, shown, v));
    crate::creature_drops::ai_events(ui, q, v, inline);
    ui.add_space(4.0);
    facets::other(ui, "Behaviour", v.open_other, q, d, &list, v);
    end_section(ui);
}

/// Teaches ([`crate::creature_drops::trade`]) with what kind of trainer it is on top.
fn teaches(ui: &mut egui::Ui, q: &mut Row, d: &Row, v: &View, inline: &mut crate::creature_drops::Inline) {
    let list: Vec<F> = vec![F::new(
        "trains",
        "Trains",
        "What kind of trainer it is (class, mounts, professions, pets), which class or race it trains (class and mount trainers turn others away; 0 = anyone), and a spell the player must know to train with it.",
        &["trainer_type", "trainer_class", "trainer_race", "trainer_spell"],
        |ui, q, v| {
            ui.horizontal_wrapped(|ui| {
                fields::choice(ui, "trainer_type", q, "trainer_type", &opts(TRAINER_TYPES));
                ui.label("class");
                fields::number(ui, q, "trainer_class", v.range("trainer_class"));
                ui.label("race");
                fields::number(ui, q, "trainer_race", v.range("trainer_race"));
            });
            ui.horizontal(|ui| {
                ui.label("needs spell");
                fields::id(ui, "trainer_spell", q, "trainer_spell", &v.cat.spells, 1);
            });
        },
    )
    .always()];
    crate::creature_drops::trade(ui, q, v, inline, &crate::creature_drops::TEACHES, |ui, q| {
        facets::grid(ui, "trains", |ui| facets::rows(ui, q, d, &list, &mut Shown::default(), v));
    });
}

fn services(ui: &mut egui::Ui, q: &mut Row, v: &View) {
    let _ = v;
    heading(
        ui,
        "Interactions",
        None,
    );
    let flags = int(q, "npc_flags");
    let has: Vec<(i64, &str)> = NPC_FLAGS
        .iter()
        .filter(|(_, bit, _)| flags & bit != 0)
        .map(|(_, bit, n)| (*bit, *n))
        .collect();
    let mut add = None;
    let mut menu = |ui: &mut egui::Ui| {
        for (_, bit, n) in NPC_FLAGS {
            if flags & bit == 0 && ui.button(*n).clicked() {
                add = Some(*bit);
                ui.close();
            }
        }
    };
    let all = has.len() == NPC_FLAGS.len();
    let out = crate::listbox::list_box(
        ui,
        "services",
        "NPC flags",
        "What players can do with it when they talk to it (creature_template.npc_flags): gossip, quest giver, vendor, trainer, flight master and the rest. + adds one, - removes the picked one. Sells, Teaches and Gossip below say what it sells, teaches and says. The server reads these at startup: restart the test realm to see a change.",
        |_| {},
        &[("Service", "One thing it does for players; its ? says what.")],
        0,
        has.len(),
        |c, i| {
            c.cell(|ui| crate::help::label(ui, has[i].1, service_help(has[i].0)));
        },
        if all {
            crate::listbox::Plus::Off("It does everything already")
        } else {
            crate::listbox::Plus::Menu(&mut menu)
        },
    );
    if let Some(bit) = add {
        set_int(q, "npc_flags", flags | bit);
    }
    if let Some(i) = out.remove {
        set_int(q, "npc_flags", int(q, "npc_flags") & !has[i].0);
    }
    end_section(ui);
}

/// What a service (an `npc_flags` bit) does.
pub(crate) fn service_help(bit: i64) -> &'static str {
    match bit {
        0x1 => "It talks: right-clicking it shows its gossip menu (Interactions › Gossip).",
        0x2 => "It gives or takes quests: the ! and ? over its head (Interactions › Quests; who starts and ends a quest is set in the quest editor).",
        0x4 => "It sells items (Interactions › Sells).",
        0x8 => "Flies players between the flight points they know.",
        0x10 => "It trains players: spells, professions, riding or pet skills (Interactions › Teaches).",
        0x20 => "Resurrects dead players' ghosts at a graveyard (with resurrection sickness).",
        0x40 => "A battleground spirit guide: dead players gather by it and are resurrected in waves.",
        0x80 => "An innkeeper: players can make the inn their home (hearthstone) and rest there.",
        0x100 => "Opens the player's bank.",
        0x200 => "Sells guild charters and takes them back once signed.",
        0x400 => "Lets a guild design its tabard.",
        0x800 => "Queues players for a battleground.",
        0x1000 => "Opens the auction house.",
        0x2000 => "Stables hunters' pets.",
        0x4000 => "Repairs players' gear (only with Vendor as well).",
        _ => "",
    }
}

/// The quests it starts and ends (read only: the quest editor owns those rows).
fn quests(ui: &mut egui::Ui, loaded: &CreatureRecord, v: &View) {
    if loaded.starts.is_empty() && loaded.ends.is_empty() {
        return;
    }
    heading(ui, "Quests", None);
    facets::grid(ui, "creature_quests", |ui| {
        for (list, label) in [(&loaded.starts, "Starts"), (&loaded.ends, "Ends")] {
            for &q in list {
                let help = if label == "Starts" {
                    "A quest it offers players (it's one of the quest's starters). Who starts a quest is changed in the quest editor: Open."
                } else {
                    "A quest players turn in to it (it's one of the quest's enders). Who ends a quest is changed in the quest editor: Open."
                };
                facets::label(ui, label, help);
                facets::value(ui, |ui| {
                    ui.horizontal(|ui| {
                        let name = v.names.quests.name(q).unwrap_or("(unknown quest)");
                        ui.label(name);
                        if fields::edit_button(ui, &format!("Open {name} in the quest editor")) {
                            v.quest.set(Some(q));
                        }
                        ui.label(egui::RichText::new(format!("#{q}")).monospace().weak());
                        copy_icon(ui, ("quest", label, q), q.to_string());
                    });
                });
                ui.label("");
                ui.end_row();
            }
        }
    });
    end_section(ui);
}

/// Reputation on kill: a row per patch, up to two factions each.
fn reputation(ui: &mut egui::Ui, edit: &mut Record, loaded: &CreatureRecord, v: &View) {
    if !loaded.record.defaults.contains_key(REP_TABLE) {
        return;
    }
    let lim = |c: &str| v.lim.limit(REP_TABLE, c);
    // One box row per faction it gives reputation with: (table row, slot 1 or 2).
    let slots: Vec<(usize, usize)> = edit
        .rows(REP_TABLE)
        .iter()
        .enumerate()
        .flat_map(|(i, r)| {
            (1..=2)
                .filter(move |n| *n == 1 || int(r, &format!("RewOnKillRepFaction{n}")) != 0)
                .map(move |n| (i, n))
        })
        .collect();
    let patches = edit.rows(REP_TABLE).len() > 1
        || edit.rows(REP_TABLE).iter().any(|r| int(r, "patch") != 0);
    let mut columns: Vec<crate::listbox::Col> = vec![
        ("Faction", "The faction whose reputation changes."),
        ("Gives", "Reputation per kill (negative = lost)."),
        ("Up to", "It stops giving reputation once the killer reaches this standing."),
        ("Team", "On: the killer's whole group gets it, not just the killer."),
    ];
    if patches {
        columns.push(("From patch", "The content patch (0–10) this row starts at; the newest row up to the server's patch is the one used."));
    }
    let rows = edit.rows_mut(REP_TABLE);
    let out = crate::listbox::list_box(
        ui,
        "reputation",
        "Reputation on kill",
        "Reputation players gain or lose with factions for killing it. At most two factions a row.",
        |_| {},
        &columns,
        0,
        slots.len(),
        |c, k| {
            let (i, n) = slots[k];
            let row = &mut rows[i];
            let f = format!("RewOnKillRepFaction{n}");
            let val = format!("RewOnKillRepValue{n}");
            let max = format!("MaxStanding{n}");
            let team = format!("IsTeamAward{n}");
            c.cell(|ui| fields::id(ui, &format!("rep{i}_{n}"), row, &f, &v.cat.factions, 1));
            c.cell(|ui| fields::number(ui, row, &val, lim(&val)));
            c.cell(|ui| ui.push_id(("rep_max", i, n), |ui| fields::choice(ui, &max, row, &max, &opts(STANDINGS))));
            c.cell(|ui| {
                let mut t = int(row, &team) != 0;
                if ui.checkbox(&mut t, "").changed() {
                    set_int(row, &team, t as i64);
                }
            });
            if patches {
                if n == 1 {
                    c.cell(|ui| fields::number(ui, row, "patch", (0, 10)));
                } else {
                    c.skip();
                }
            }
        },
        crate::listbox::Plus::Button,
    );
    if out.add {
        // A row's free second slot first, else a new row.
        let free = rows.iter().position(|r| {
            int(r, "RewOnKillRepFaction1") != 0 && int(r, "RewOnKillRepFaction2") == 0
        });
        match free {
            Some(i) => set_int(&mut rows[i], "MaxStanding2", 7),
            None => {
                if let Some(mut r) = v
                    .lim
                    .new_row(REP_TABLE, &[("creature_id", loaded.entry as i64), ("patch", 0)])
                {
                    set_int(&mut r, "MaxStanding1", 7);
                    rows.push(r);
                }
            }
        }
    }
    if let Some(k) = out.remove {
        let (i, n) = slots[k];
        let row = &mut rows[i];
        if n == 1 {
            // The second faction moves up; with none, the row goes.
            for c in ["RewOnKillRepFaction", "RewOnKillRepValue", "MaxStanding", "IsTeamAward"] {
                let second = int(row, &format!("{c}2"));
                set_int(row, &format!("{c}1"), second);
                set_int(row, &format!("{c}2"), 0);
            }
            if int(row, "RewOnKillRepFaction1") == 0 {
                rows.remove(i);
            }
        } else {
            for c in ["RewOnKillRepFaction2", "RewOnKillRepValue2", "MaxStanding2", "IsTeamAward2"] {
                set_int(row, c, 0);
            }
        }
    }
    end_section(ui);
}

fn translations(ui: &mut egui::Ui, edit: &mut Record, loaded: &CreatureRecord, locale: &mut usize) {
    if !loaded.record.defaults.contains_key(LOCALE_TABLE) {
        return;
    }
    heading(
        ui,
        "Translations",
        Some("Its name and subname in the other clients' languages: pick a language, then type. Empty = the English text."),
    );
    if *locale == 0 {
        *locale = 1;
    }
    ui.horizontal_wrapped(|ui| {
        for &(n, name) in LOCALES {
            ui.selectable_value(locale, n, name);
        }
    });
    // With no translations row yet, the boxes write into a new one (made once something's typed).
    let had = !edit.rows(LOCALE_TABLE).is_empty();
    let mut t = match edit.rows(LOCALE_TABLE).first() {
        Some(t) => t.clone(),
        None => match loaded.record.new_row(LOCALE_TABLE, &[("entry", loaded.entry as i64)]) {
            Some(t) => t,
            None => return,
        },
    };
    let before = t.clone();
    let w = text_width(ui);
    facets::grid(ui, "creature_locales", |ui| {
        for (col, label) in [("name", "Name"), ("subname", "Subname")] {
            let c = format!("{col}_loc{locale}");
            if record::get(&t, &c).is_none() {
                continue;
            }
            let help = if col == "name" {
                "Its name in the picked language. Empty = the English name."
            } else {
                "Its subname in the picked language. Empty = the English one."
            };
            facets::label(ui, label, help);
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
    egui::Grid::new("forge_creature_all")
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

    /// Only the classes `creature_classlevelstats` has: anything else (0 too) stops mangosd.
    #[test]
    fn a_class_the_server_lacks_is_flagged() {
        for (c, _) in CLASSES {
            assert_eq!(class_problem(*c), None);
        }
        assert!(class_problem(0).unwrap().starts_with("None"));
        assert!(class_problem(3).is_some());
    }
    use super::*;
    use mysql::Value;

    #[test]
    fn the_summary_reads_like_a_sentence() {
        let row: Row = vec![
            ("level_min".into(), Value::Int(10)),
            ("level_max".into(), Value::Int(12)),
            ("rank".into(), Value::Int(1)),
            ("type".into(), Value::Int(7)),
            ("faction".into(), Value::Int(0)),
            ("npc_flags".into(), Value::Int(0x4 | 0x1)),
            ("equipment_id".into(), Value::Int(5)),
        ];
        assert_eq!(summary(&row), vec![("Level 10–12 humanoid".to_string(), Tab::Who)]);
    }

    #[test]
    fn every_field_search_entry_names_a_real_tab_once() {
        let mut seen = std::collections::HashSet::new();
        for (label, tab, rare) in FIELDS {
            assert!(seen.insert(*label), "{label} twice");
            if *tab == Tab::Who || *tab == Tab::Advanced {
                assert!(!rare, "{label}: Who and Advanced show everything");
            }
        }
    }
}
