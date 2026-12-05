//! Editors › Quests…: every quest on the left (search by id or title), the selected one on the
//! right, built on the editor template ([`crate::editor_shell`], as the creature editor is):
//! header, a summary line, tabs (Basics · Start & end · Requirements · Objectives · Texts ·
//! Rewards · More · Advanced) with every field shown and the rare ones under each section's
//! "Other", repeated slots (objectives, reward items, emotes) as list boxes.
//!
//! The pane edits a copy of the quest's record ([`crate::quests`]); Save writes the differences
//! to the sandbox as one history entry. Leaving with unsaved changes asks first.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::catalog::{Catalogs, Lookup};
use crate::db::{Db, SpawnKind};
use crate::editor_shell::{self as shell, Tabs};
use crate::facets::{self, Facet, Shown};
use crate::fields::{self, money_text};
use crate::history::Row;
use crate::listbox::{list_box, Plus};
use crate::quest_rewards as rewards;
use crate::quests::{DropSource, QuestRecord, QuestSummary};
use crate::record::{self, int, set_int, Record};
use crate::spawns::SpawnStore;

pub struct QuestEditorPlugin;

impl Plugin for QuestEditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<QuestEditor>();
    }
}

/// The quest's main table.
const TEMPLATE: &str = "quest_template";

/// The quest editor's state.
#[derive(Resource, Default)]
pub struct QuestEditor {
    pub open: bool,
    /// A Go to asked for (the spawn's template), waiting for [`Db::found_spawn`].
    going: Option<(SpawnKind, u32)>,
    /// Spawn counts have been asked for since the editor opened.
    counted: bool,
    /// The list's search ([`crate::editor_shell::record_list`]).
    search: shell::ListSearch,
    /// [`Db::history_gen`] when the record was last read: an undo or redo re-reads it.
    gen: u64,
    /// The quest shown (asked for or loaded).
    selected: Option<u32>,
    /// The quest as loaded, and the copy being edited.
    loaded: Option<QuestRecord>,
    edit: Option<Record>,
    starters: Vec<u32>,
    /// The `quest_template` row being edited (index into its rows).
    row: usize,
    /// Leaving the quest (closing, Go to, another quest) with unsaved changes: the prompt.
    ask: Option<Leave>,
    /// Saved from the prompt: what to do once the save is written.
    after_save: Option<Leave>,
    /// Closed to make way for another window: [`crate::windows`] opens it.
    pub then_open: Option<crate::windows::Win>,
    /// A quest another window asked to show (the creature editor's Open).
    pub open_request: Option<u32>,
    /// A creature to show in the creature editor once this one closed (an ✏ beside an NPC).
    pub creature_wanted: Option<u32>,
    /// A gameobject to show in the gameobject editor once this one closed.
    pub object_wanted: Option<u32>,
    /// An item to show in the item editor once this one closed (an ✏ beside an item).
    pub item_wanted: Option<u32>,
    /// The quest list has been asked for.
    asked: bool,
    names: Names,
    /// The translations' language (locale 1–8).
    locale: usize,
    wizard: crate::quest_wizard::Wizard,
    /// Slots marked by hand (a "Use object" with nothing picked yet, a reputation reward just
    /// added), cleared per quest.
    shown: Shown,
    /// The tab shown, "Find a field", and a found field's Other to open.
    tab: Tab,
    find: String,
    open_other: bool,
}

/// The quest editor's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum Tab {
    #[default]
    Basics,
    StartEnd,
    Requirements,
    Objectives,
    Texts,
    Rewards,
    More,
    Advanced,
}

impl Tabs for Tab {
    const ALL: &'static [Tab] = &[
        Tab::Basics,
        Tab::StartEnd,
        Tab::Requirements,
        Tab::Objectives,
        Tab::Texts,
        Tab::Rewards,
        Tab::More,
        Tab::Advanced,
    ];

    fn name(self) -> &'static str {
        match self {
            Tab::Basics => "General",
            Tab::StartEnd => "Start & end",
            Tab::Requirements => "Requirements",
            Tab::Objectives => "Objectives",
            Tab::Texts => "Texts",
            Tab::Rewards => "Rewards",
            Tab::More => "More",
            Tab::Advanced => "Advanced",
        }
    }
}

/// Every field, for "Find a field": its label, tab, and whether it's under the tab's "Other".
const FIELDS: &[shell::Field<Tab>] = &[
    ("Title", Tab::Basics, false),
    ("Level and min level", Tab::Basics, false),
    ("Importance (sets the XP)", Tab::Basics, false),
    ("Zone or category", Tab::Basics, false),
    ("Quest type (elite, group, dungeon…)", Tab::Basics, false),
    ("Flags (sharable, repeatable…)", Tab::Basics, false),
    ("Max level", Tab::Basics, true),
    ("Suggested players", Tab::Basics, true),
    ("Time limit", Tab::Basics, true),
    ("Status (normal, autocomplete, disabled)", Tab::Basics, true),
    ("Started by (NPC, object, item)", Tab::StartEnd, false),
    ("Ended by (NPC, object)", Tab::StartEnd, false),
    ("Who can take it", Tab::Requirements, false),
    ("Races", Tab::Requirements, false),
    ("Classes", Tab::Requirements, false),
    ("Skill", Tab::Requirements, false),
    ("Previous quest", Tab::Requirements, false),
    ("Min reputation", Tab::Requirements, false),
    ("Max reputation", Tab::Requirements, false),
    ("Breadcrumb for", Tab::Requirements, false),
    ("Exclusive group", Tab::Requirements, false),
    ("Condition", Tab::Requirements, false),
    ("Unlocks quest", Tab::Requirements, false),
    ("Next in chain", Tab::Requirements, false),
    ("Item given at start", Tab::Requirements, false),
    ("Spell cast at start", Tab::Requirements, false),
    ("Kill or use (objectives)", Tab::Objectives, false),
    ("Collect items", Tab::Objectives, false),
    ("Carry items (taken at the end)", Tab::Objectives, false),
    ("Explore area triggers", Tab::Objectives, false),
    ("Reach reputation", Tab::Objectives, true),
    ("Pay money", Tab::Objectives, true),
    ("Description", Tab::Texts, false),
    ("Quest log objectives", Tab::Texts, false),
    ("Progress text", Tab::Texts, false),
    ("Completion text", Tab::Texts, false),
    ("Translations", Tab::Texts, false),
    ("End text", Tab::Texts, true),
    ("Objective lines (quest log)", Tab::Texts, true),
    ("XP", Tab::Rewards, false),
    ("Money", Tab::Rewards, false),
    ("Spell taught", Tab::Rewards, false),
    ("Choose one of (choice rewards)", Tab::Rewards, false),
    ("Always given (reward items)", Tab::Rewards, false),
    ("Reputation rewards", Tab::Rewards, false),
    ("Instead of XP at level 60 (money at max level)", Tab::Rewards, false),
    ("Spell cast on the player", Tab::Rewards, true),
    ("Mail template", Tab::Rewards, true),
    ("Mail sent after (s)", Tab::Rewards, true),
    ("Mail money", Tab::Rewards, true),
    ("Reputation spillover", Tab::Rewards, true),
    ("Emote while not done", Tab::More, false),
    ("Emote when done", Tab::More, false),
    ("Emotes when offered", Tab::More, false),
    ("Emotes when turned in", Tab::More, false),
    ("Game events", Tab::More, false),
    ("Map point", Tab::More, true),
    ("Start script", Tab::More, true),
    ("Complete script", Tab::More, true),
    ("Every column (raw XP and money too)", Tab::Advanced, false),
];

/// Names from the database, rebuilt when the database sends new lists.
#[derive(Default)]
pub(crate) struct Names {
    pub(crate) creatures: Lookup,
    pub(crate) objects: Lookup,
    /// Quest-giver objects (the only type a quest can be given by).
    pub(crate) givers: Lookup,
    /// Creatures with the quest-giver flag (as loaded at connect, and after the wizard).
    pub(crate) questgivers: HashSet<u32>,
    pub(crate) items: Lookup,
    pub(crate) quests: Lookup,
    /// Median reward (XP, money) of the game's quests, by quest level.
    pub(crate) medians: HashMap<i64, (i64, i64)>,
    pub(crate) built: (usize, usize, usize),
}

/// Ways of leaving the quest being edited; with unsaved changes each asks first.
#[derive(Clone, Copy)]
enum Leave {
    /// The window's ✕ or Esc.
    Close,
    /// A 🎯 Go to: find the spawn (from the camera's map and position), then close.
    GoTo(SpawnKind, u32, u32, [f32; 3]),
    /// Another quest picked in the list (or opened from a link).
    Switch(u32),
    /// Another window opened ([`crate::windows`]: one at a time).
    Open(crate::windows::Win),
    /// An NPC's ✏: close, and the creature editor opens it.
    Creature(u32),
    /// An object's ✏: close, and the gameobject editor opens it.
    Object(u32),
    /// An item's ✏: close, and the item editor opens it.
    Item(u32),
}

impl QuestEditor {
    /// Throw away the unsaved changes.
    fn revert(&mut self) {
        if let Some(l) = &self.loaded {
            self.edit = Some(l.record.clone());
            self.starters = l.item_starters.clone();
            self.shown.clear();
        }
        // Read it again: an undo since it was read shows.
        self.gen = u64::MAX;
    }

    /// Save the edits to the sandbox (one history entry).
    fn save(&self, db: &mut Db) {
        if let (Some(l), Some(e)) = (&self.loaded, &self.edit) {
            let title = e
                .rows(TEMPLATE)
                .get(self.row)
                .map(|r| record::text(r, "Title"))
                .unwrap_or_default();
            let label = format!("Edit quest {title} ({})", l.entry);
            db.save_quest(l.clone(), e.clone(), self.starters.clone(), label);
        }
    }

    /// Why the edits can't be saved yet.
    fn blocker(&self) -> Option<String> {
        self.edit.as_ref().and_then(|e| save_blocker(e, &self.starters, self.row))
    }

    /// Leave, asking first when there are unsaved changes.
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

    /// Leave now (no unsaved changes left).
    fn go(&mut self, db: &mut Db, how: Leave) {
        match how {
            Leave::Close => self.close(),
            Leave::GoTo(kind, entry, map, pos) => {
                self.going = Some((kind, entry));
                db.find_spawn(kind, entry, map, pos);
            }
            Leave::Switch(entry) => self.open_quest(db, entry),
            Leave::Open(w) => {
                self.close();
                self.then_open = Some(w);
            }
            Leave::Creature(entry) => {
                self.close();
                self.creature_wanted = Some(entry);
            }
            Leave::Object(entry) => {
                self.close();
                self.object_wanted = Some(entry);
            }
            Leave::Item(entry) => {
                self.close();
                self.item_wanted = Some(entry);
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
    }

    fn dirty(&self) -> bool {
        match (&self.loaded, &self.edit) {
            (Some(l), Some(e)) => l.record.parts != e.parts || l.item_starters != self.starters,
            _ => false,
        }
    }

    /// Show this quest, asking first when there are unsaved changes.
    fn open_quest(&mut self, db: &mut Db, entry: u32) {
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
        db.load_quest(entry);
    }
}

const ALLIANCE: i64 = 1 | 4 | 8 | 64;
const HORDE: i64 = 2 | 16 | 32 | 128;
/// `locales_quest` columns' suffix numbers and languages.
pub(crate) const LOCALES: &[(usize, &str)] = &[
    (1, "Korean"),
    (2, "French"),
    (3, "German"),
    (4, "Chinese"),
    (5, "Taiwanese"),
    (6, "Spanish"),
    (7, "Spanish (MX)"),
    (8, "Russian"),
];
const LOCALE_TEXTS: &[(&str, &str)] = &[
    ("Title", "Title"),
    ("Details", "Description"),
    ("Objectives", "Objectives"),
    ("RequestItemsText", "Progress"),
    ("OfferRewardText", "Completion"),
    ("EndText", "End text"),
    ("ObjectiveText1", "Objective 1"),
    ("ObjectiveText2", "Objective 2"),
    ("ObjectiveText3", "Objective 3"),
    ("ObjectiveText4", "Objective 4"),
];

fn ptr<T>(a: &Arc<T>) -> usize {
    Arc::as_ptr(a) as *const u8 as usize
}

fn median(v: &mut [i64]) -> i64 {
    v.sort_unstable();
    v.get(v.len() / 2).copied().unwrap_or(0)
}

fn rebuild_names(names: &mut Names, db: &Db) {
    let key = (ptr(&db.templates), ptr(&db.items), ptr(&db.quests));
    if names.built == key {
        return;
    }
    names.built = key;
    let of = |kind: SpawnKind| {
        Lookup::new(
            db.templates
                .iter()
                .filter(|t| t.kind == kind)
                .map(|t| (t.entry, t.name.clone()))
                .collect(),
        )
    };
    names.creatures = of(SpawnKind::Creature);
    names.objects = of(SpawnKind::GameObject);
    names.givers = Lookup::new(
        db.templates
            .iter()
            .filter(|t| {
                t.kind == SpawnKind::GameObject
                    && t.go_type == crate::quest_wizard::QUESTGIVER_OBJECT
            })
            .map(|t| (t.entry, t.name.clone()))
            .collect(),
    );
    names.questgivers = db
        .templates
        .iter()
        .filter(|t| {
            t.kind == SpawnKind::Creature
                && i64::from(t.npc_flags) & crate::quests::QUESTGIVER_FLAG != 0
        })
        .map(|t| t.entry)
        .collect();
    names.items = Lookup::new(db.items.to_vec());
    names.quests = Lookup::new(db.quests.iter().map(|q| (q.entry, q.title.clone())).collect());
    let mut by: HashMap<i64, (Vec<i64>, Vec<i64>)> = HashMap::new();
    for q in db.quests.iter().filter(|q| q.xp > 0) {
        let e = by.entry(q.level).or_default();
        e.0.push(q.xp);
        e.1.push(q.money.max(0));
    }
    names.medians = by
        .into_iter()
        .map(|(l, (mut x, mut m))| (l, (median(&mut x), median(&mut m))))
        .collect();
}

/// The window.
#[allow(clippy::too_many_arguments)]
pub fn quest_window(
    mut contexts: EguiContexts,
    mut ed: ResMut<QuestEditor>,
    mut db: ResMut<Db>,
    catalogs: Res<Catalogs>,
    store: Res<SpawnStore>,
    mut tool: ResMut<crate::spawn_edit::SpawnEdit>,
    nav: Res<crate::nav::NavReadout>,
    mut teleport: MessageWriter<crate::nav::Teleport>,
) -> Result {
    if !ed.open {
        return Ok(());
    }
    // A Go to's answer (asked for only with nothing unsaved: `leave`): the editor closes and
    // the camera frames the spawn, which is selected once it has loaded.
    let mut went = false;
    if ed.going.is_some() {
        if let Some(found) = db.found_spawn.take() {
            let (kind, entry) = ed.going.take().unwrap_or((SpawnKind::Creature, 0));
            match found {
                Ok(f) if f.kind == kind && f.entry == entry => {
                    teleport.write(crate::nav::Teleport {
                        map: f.map,
                        pos: f.pos,
                        view: crate::nav::TeleportView::Frame,
                    });
                    tool.select_when_here(f.kind, f.entry, f.pos);
                    went = true;
                }
                Ok(_) => {}
                Err(e) => {
                    let name = match kind {
                        SpawnKind::Creature => ed.names.creatures.name(entry),
                        SpawnKind::GameObject => ed.names.objects.name(entry),
                    };
                    db.notices.push(format!(
                        "Can't go to {} ({entry}): {e}.",
                        name.unwrap_or("that template")
                    ));
                }
            }
        }
    }
    if !ed.counted && db.is_connected() {
        db.ask_spawn_counts();
        ed.counted = true;
    }
    // The world takes no input while the editor is open (`ui::track_capture`): a move, turn or
    // placement under way goes back, as Esc would.
    tool.stop();
    let ed = &mut *ed;
    if !ed.asked && db.is_connected() {
        db.load_quest_catalog();
        ed.asked = true;
    }
    if let Some(answer) = db.quest.take() {
        let saved = db.quest_saved.take();
        let after = if saved.is_some() { ed.after_save.take() } else { None };
        match answer {
            // A failed save: the edits stay as they were (the error is in the notices).
            _ if saved == Some(false) => {}
            Ok(q) if Some(q.entry) == ed.selected => {
                let keep_row = ed.loaded.as_ref().is_some_and(|l| l.entry == q.entry)
                    && ed.row < q.record.rows("quest_template").len();
                if !keep_row {
                    ed.row = q.effective().unwrap_or(0);
                    ed.shown.clear();
                }
                ed.edit = Some(q.record.clone());
                ed.starters = q.item_starters.clone();
                ed.loaded = Some(*q);
            }
            Ok(_) => {}
            Err(e) => db.notices.push(format!("Quest: {e}")),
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
    if let Some(entry) = ed.open_request.take() {
        ed.open_quest(&mut db, entry);
    }
    rebuild_names(&mut ed.names, &db);
    // The history moved (undo, redo, another save): show what the sandbox has now, unless
    // there are unsaved edits (Revert reads it again).
    if shell::history_moved(db.history_gen, &mut ed.gen) {
        if let (Some(entry), true) = (ed.selected, ed.loaded.is_some() && !ed.dirty()) {
            db.load_quest(entry);
        }
    }
    let selected_spawn = store.selected_spawn().map(|s| (s.kind, s.entry));

    let ctx = contexts.ctx_mut()?.clone();
    let busy = shell::busy(db.quest_busy, db.reads.quest > 0, "the quest");
    let here = (nav.map.unwrap_or(0), nav.pos);
    let mut new_quest = false;
    // Esc is its ✕. With unsaved changes, either asks first (`leave`).
    let open = shell::window(
        &ctx,
        "forge_quest_editor",
        "Quest editor",
        LIST_WIDTH,
        busy.as_deref(),
        |left, right| {
            list(left, ed, &mut db, &catalogs);
            new_quest = detail(right, ed, &mut db, &catalogs, selected_spawn, here);
        },
    );
    if new_quest {
        ed.wizard.start(&mut db, &ed.names, nav.zone_id, selected_spawn);
    }
    if let Some(entry) =
        crate::quest_wizard::window(&ctx, &mut ed.wizard, &ed.names, &catalogs, &mut db)
    {
        ed.open_quest(&mut db, entry);
    }
    if went {
        ed.close();
    } else if !open && ed.ask.is_none() {
        ed.leave(&mut db, Leave::Close);
    }
    leave_prompt(&ctx, ed, &mut db);
    Ok(())
}

/// Leaving with unsaved changes: save, keep editing, or revert (Jacob's choice of buttons).
fn leave_prompt(ctx: &egui::Context, ed: &mut QuestEditor, db: &mut Db) {
    let Some(how) = ed.ask else { return };
    let verb = match how {
        Leave::Switch(_) => "switch",
        _ => "close",
    };
    let ok = shell::save_ok(db.sandbox_ready(), ed.blocker(), db.quest_busy);
    match shell::unsaved_prompt(ctx, "forge_quest_unsaved", "This quest", verb, ok) {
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

/// The quest list's width (a fixed divider: Jacob's rule).
const LIST_WIDTH: f32 = 300.0;

/// A quest's zone or quest category name (`ZoneOrSort`: > 0 a zone, < 0 a category).
fn place_name(cat: &Catalogs, zone: i64) -> Option<&str> {
    if zone > 0 {
        cat.zones.name(zone as u32)
    } else if zone < 0 {
        cat.quest_sorts.name((-zone) as u32)
    } else {
        None
    }
}

fn list(ui: &mut egui::Ui, ed: &mut QuestEditor, db: &mut Db, cat: &Catalogs) {
    let quests: Arc<Vec<QuestSummary>> = db.quests.clone();
    let pick = shell::record_list(
        ui,
        "quests",
        "Search: id or title",
        "quests",
        &mut ed.search,
        &quests,
        db.is_connected(),
        ed.selected,
        |s: &QuestSummary| s.entry,
        |s, q| s.title_lc.contains(q),
        |s| shell::ListRow {
            text: format!("{}  [{}]", s.title, s.level),
            color: None,
            more: Some(format!(
                "Level {}, from level {}{}",
                s.level,
                s.min_level,
                place_name(cat, s.zone).map(|p| format!(" · {p}")).unwrap_or_default()
            )),
        },
    );
    if let Some(e) = pick {
        ed.open_quest(db, e);
    }
}

/// What the sections read besides the rows they edit.
struct View<'a> {
    lim: &'a Record,
    names: &'a Names,
    cat: &'a Catalogs,
    entry: u32,
    drops: &'a [DropSource],
    scripts: &'a [(String, Vec<Row>)],
    selected_spawn: Option<(SpawnKind, u32)>,
    /// A quest an Open button asked for.
    jump: Cell<Option<u32>>,
    /// Spawns per template (None until read).
    counts: Option<&'a crate::db::SpawnCounts>,
    /// A spawn a Go to button asked for (its template).
    goto: Cell<Option<(SpawnKind, u32)>>,
    /// A creature an ✏ asked to open in the creature editor.
    edit_creature: Cell<Option<u32>>,
    /// A gameobject an ✏ asked to open in the gameobject editor.
    edit_object: Cell<Option<u32>>,
    /// An item an ✏ asked to open in the item editor.
    edit_item: Cell<Option<u32>>,
    /// One-line text boxes' width (the value column, leaving room for the 🗑).
    text_w: Cell<f32>,
    /// Emotes.dbc and QuestInfo.dbc as choice lists.
    emotes: Vec<(i64, String)>,
    types: Vec<(i64, String)>,
    /// "Find a field" picked a rare field: open the sections' Other.
    open_other: bool,
    /// How Blizzard rewarded quests shaped like this one.
    like: rewards::Like,
}

impl View<'_> {
    fn range(&self, column: &str) -> (i64, i64) {
        self.lim.limit("quest_template", column)
    }

    /// 🎯 Go to: frames the nearest spawn of this template in the world (closing the editor).
    fn go_to(&self, ui: &mut egui::Ui, kind: SpawnKind, entry: i64) {
        if entry <= 0 {
            return;
        }
        let entry = entry as u32;
        let n = self.counts.map(|c| c.get(kind, entry));
        let hover = match n {
            Some(0) => "No spawns".to_string(),
            Some(1) => "Go to its spawn".to_string(),
            Some(n) => format!("Go to the nearest of its {n} spawns"),
            None => "Go to its nearest spawn".to_string(),
        };
        let r = ui
            .add_enabled(n != Some(0), egui::Button::new("🎯").small())
            .on_hover_text(&hover)
            .on_disabled_hover_text(&hover);
        if r.clicked() {
            self.goto.set(Some((kind, entry)));
        }
    }

    /// ✏: opens this NPC in the creature editor (closing this one; unsaved changes ask first).
    fn edit_npc(&self, ui: &mut egui::Ui, entry: i64) {
        if entry <= 0 {
            return;
        }
        let name = self.names.creatures.name(entry as u32).unwrap_or("it");
        if ui
            .small_button("✏")
            .on_hover_text(format!("Open {name} in the creature editor"))
            .clicked()
        {
            self.edit_creature.set(Some(entry as u32));
        }
    }

    /// ✏: opens this gameobject in the gameobject editor (closing this one; unsaved changes ask
    /// first).
    fn edit_object(&self, ui: &mut egui::Ui, entry: i64) {
        if entry <= 0 {
            return;
        }
        let name = self.names.objects.name(entry as u32).unwrap_or("it");
        if ui
            .small_button("✏")
            .on_hover_text(format!("Open {name} in the gameobject editor"))
            .clicked()
        {
            self.edit_object.set(Some(entry as u32));
        }
    }

    /// ✏: opens this item in the item editor (closing this one; unsaved changes ask first).
    fn edit_item(&self, ui: &mut egui::Ui, entry: i64) {
        if fields::open_item(ui, entry, &self.names.items) {
            self.edit_item.set(Some(entry as u32));
        }
    }

    fn open(&self, ui: &mut egui::Ui, entry: i64) {
        if entry > 0 && fields::edit_button(ui, "Open that quest") {
            self.jump.set(Some(entry as u32));
        }
    }
}

/// Why the edits can't be saved yet (a starter, ender, trigger, objective or reward with
/// nothing picked).
fn save_blocker(edit: &Record, starters: &[u32], row: usize) -> Option<String> {
    for (table, what) in [
        ("creature_questrelation", "A starter"),
        ("gameobject_questrelation", "A starter"),
        ("creature_involvedrelation", "An ender"),
        ("gameobject_involvedrelation", "An ender"),
        ("areatrigger_involvedrelation", "An explore objective"),
    ] {
        if edit.rows(table).iter().any(|r| int(r, "id") == 0) {
            return Some(format!("{what} has nothing picked"));
        }
    }
    if starters.contains(&0) {
        return Some("A starter has nothing picked".into());
    }
    if edit.rows("game_event_quest").iter().any(|r| int(r, "event") == 0) {
        return Some("A game event has no event picked".into());
    }
    let q = edit.rows(TEMPLATE).get(row)?;
    // A slot with a count but nothing picked (one just added).
    for (id, count, what) in [
        ("ReqCreatureOrGOId", "ReqCreatureOrGOCount", "A kill or use objective"),
        ("ReqItemId", "ReqItemCount", "A collect objective"),
        ("ReqSourceId", "ReqSourceCount", "A carried item"),
        ("RewChoiceItemId", "RewChoiceItemCount", "A choice reward"),
        ("RewItemId", "RewItemCount", "A reward item"),
        ("RewRepFaction", "RewRepValue", "A reputation reward"),
    ] {
        for i in 1..=6 {
            let c = format!("{id}{i}");
            if record::get(q, &c).is_some() && int(q, &c) == 0 && int(q, &format!("{count}{i}")) != 0 {
                return Some(format!("{what} has nothing picked"));
            }
        }
    }
    None
}

/// The right side; returns whether "New quest" was clicked.
fn detail(
    ui: &mut egui::Ui,
    ed: &mut QuestEditor,
    db: &mut Db,
    cat: &Catalogs,
    selected_spawn: Option<(SpawnKind, u32)>,
    here: (u32, [f32; 3]),
) -> bool {
    let dirty = ed.dirty();
    let ready = db.sandbox_ready();
    let blocker = ed.blocker();
    // Line 1: what's open, Revert │ Save │ ✚ New quest.
    let out = {
        let QuestEditor { loaded, edit, row, selected, .. } = &mut *ed;
        let rows = edit.as_ref().map(|e| e.rows(TEMPLATE)).unwrap_or(&[]);
        let name = match (loaded.as_ref(), edit.as_ref()) {
            (Some(_), Some(e)) => {
                Some(e.rows(TEMPLATE).get(*row).map(|r| record::text(r, "Title")).unwrap_or_default())
            }
            _ => None,
        };
        shell::header(
            ui,
            shell::Header {
                noun: "quest",
                name,
                color: None,
                entry: loaded.as_ref().map_or(0, |l| l.entry),
                rows,
                row,
                effective: loaded.as_ref().and_then(|l| l.effective()),
                selected: selected.is_some(),
                dirty,
                ready,
                busy: db.quest_busy,
                blocker,
                new_hover: "Make a simple quest step by step",
            },
        )
    };
    let new_quest = out.new;
    if out.save {
        ed.save(db);
    }
    if out.revert {
        ed.revert();
    }
    ui.separator();
    // The summary line (each part opens its tab; 🎯 goes to the starter), the tabs and
    // "Find a field".
    let mut summary_goto = None;
    if let Some(e) = &ed.edit {
        if let Some(q) = e.rows(TEMPLATE).get(ed.row) {
            let (parts, starter) = summary(q, e, &ed.starters, &ed.names);
            let counts = db.spawn_counts.as_ref();
            let picked = shell::summary(ui, &parts, &mut |ui, n| {
                let Some((at, kind, entry)) = starter else { return };
                if n != at {
                    return;
                }
                let c = counts.map(|c| c.get(kind, entry));
                let hover = match c {
                    Some(0) => "No spawns".to_string(),
                    Some(1) => "Go to its spawn".to_string(),
                    Some(c) => format!("Go to the nearest of its {c} spawns"),
                    None => "Go to its nearest spawn".to_string(),
                };
                if ui
                    .add_enabled(c != Some(0), egui::Button::new("🎯").small())
                    .on_hover_text(&hover)
                    .on_disabled_hover_text(&hover)
                    .clicked()
                {
                    summary_goto = Some((kind, entry));
                }
            });
            if let Some(t) = picked {
                ed.tab = t;
            }
        }
    }
    if let Some((kind, entry)) = summary_goto {
        ed.leave(db, Leave::GoTo(kind, entry, here.0, here.1));
        return new_quest;
    }
    shell::tabs(ui, &mut ed.tab, &mut ed.find, FIELDS, &mut ed.open_other);
    let tab = ed.tab;
    let open_other = std::mem::take(&mut ed.open_other);

    let QuestEditor {
        loaded,
        edit,
        starters,
        row,
        names,
        locale,
        shown,
        ..
    } = ed;
    let (Some(loaded), Some(edit)) = (loaded.as_ref(), edit.as_mut()) else {
        return new_quest;
    };
    let counts = db.spawn_counts.clone();
    let like = {
        let led_to = db.quests.iter().any(|s| s.next_in_chain == loaded.entry);
        let explore = !edit.rows("areatrigger_involvedrelation").is_empty();
        match edit.rows(TEMPLATE).get(*row) {
            Some(q) => rewards::like(rewards::Shape::of(q, explore, led_to)),
            None => rewards::like(rewards::Shape { kind: 2, pos: 0, typ: 0 }),
        }
    };
    let mut emotes: Vec<(i64, String)> = vec![(0, "None".into())];
    emotes.extend(cat.emotes.all().iter().map(|(i, n)| (*i as i64, n.clone())));
    let mut types: Vec<(i64, String)> = vec![(0, "Normal".into())];
    types.extend(cat.quest_types.all().iter().map(|(i, n)| (*i as i64, n.clone())));
    let view = View {
        lim: &loaded.record,
        names,
        cat,
        entry: loaded.entry,
        drops: &loaded.drops,
        scripts: &loaded.scripts,
        selected_spawn,
        jump: Cell::new(None),
        text_w: Cell::new(360.0),
        counts: counts.as_ref(),
        goto: Cell::new(None),
        edit_creature: Cell::new(None),
        edit_object: Cell::new(None),
        edit_item: Cell::new(None),
        emotes,
        types,
        open_other,
        like,
    };
    let defaults = loaded.record.defaults.get(TEMPLATE).cloned().unwrap_or_default();
    // The level before this frame's edits: XP and money on Blizzard's tables follow it.
    let before = edit.rows(TEMPLATE).get(*row).map(|q| {
        let level = int(q, "QuestLevel");
        (
            level,
            rewards::step_of(level, int(q, "RewXP")),
            rewards::money_choice(level, int(q, "RewOrReqMoney")),
        )
    });
    // The header above stays put; the tab's sections scroll (up and down only).
    facets::every(|| {
        {
        let out = fields::scroll()
            .id_salt(("forge_quest_detail", tab.name()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                view.text_w.set(crate::creature_editor::text_width(ui));
                if *row >= edit.rows(TEMPLATE).len() {
                    return;
                }
                let r = *row;
                let d = &defaults;
                match tab {
                    Tab::Basics => basics(ui, &mut edit.rows_mut(TEMPLATE)[r], d, shown, &view),
                    Tab::StartEnd => start_end(ui, edit, r, starters, &view),
                    Tab::Requirements => {
                        requirements(ui, &mut edit.rows_mut(TEMPLATE)[r], d, shown, &view)
                    }
                    Tab::Objectives => objectives(ui, edit, r, d, shown, &view),
                    Tab::Texts => {
                        texts(ui, &mut edit.rows_mut(TEMPLATE)[r], d, shown, &view);
                        translations(ui, edit, loaded, locale);
                    }
                    Tab::Rewards => rewards(ui, &mut edit.rows_mut(TEMPLATE)[r], d, shown, &view),
                    Tab::More => more(ui, edit, r, d, shown, &view),
                    Tab::Advanced => {
                        heading(ui, "Every column", Some("The quest_template row as it is stored"));
                        all_columns(ui, &mut edit.rows_mut(TEMPLATE)[r], &view);
                    }
                }
            });
        crate::table::guard(ui, &out, &format!("Quest editor › {}", tab.name()));
        out.inner
    };
    });
    if let (Some(b), Some(q)) = (before, edit.rows_mut(TEMPLATE).get_mut(*row)) {
        follow_level(q, b);
    }
    let (jump, goto, creature) = (view.jump.get(), view.goto.get(), view.edit_creature.get());
    let object = view.edit_object.get();
    let item = view.edit_item.get();
    drop(view);
    if let Some(i) = item {
        ed.leave(db, Leave::Item(i));
    }
    if let Some(c) = creature {
        ed.leave(db, Leave::Creature(c));
    }
    if let Some(o) = object {
        ed.leave(db, Leave::Object(o));
    }
    if let Some(j) = jump {
        ed.open_quest(db, j);
    }
    if let Some((kind, entry)) = goto {
        ed.leave(db, Leave::GoTo(kind, entry, here.0, here.1));
    }
    new_quest
}

/// The names of who starts (`start`) or ends the quest, in list order.
fn who_names(edit: &Record, starters: &[u32], start: bool, names: &Names) -> Vec<String> {
    let mut out = Vec::new();
    for (w, lookup) in [(Who::Npc, &names.creatures), (Who::Object, &names.objects)] {
        if let Some(t) = w.table(start) {
            for r in edit.rows(t) {
                let id = int(r, "id");
                if id > 0 {
                    out.push(lookup.name(id as u32).map_or_else(|| format!("#{id}"), str::to_string));
                }
            }
        }
    }
    if start {
        for &i in starters.iter().filter(|&&i| i > 0) {
            out.push(names.items.name(i).map_or_else(|| format!("#{i}"), str::to_string));
        }
    }
    out
}

/// The summary line: its level, who starts it (with the part's index and what 🎯 goes to)
/// and whether it's elite, each part with the tab it's about.
fn summary(
    q: &Row,
    edit: &Record,
    starters: &[u32],
    names: &Names,
) -> (Vec<(String, Tab)>, Option<(usize, SpawnKind, u32)>) {
    let mut out = Vec::new();
    let (level, min) = (int(q, "QuestLevel"), int(q, "MinLevel"));
    let level = if level <= 0 {
        "Any level".to_string()
    } else if min > 0 && min != level {
        format!("Level {level} (from {min})")
    } else {
        format!("Level {level}")
    };
    out.push((level, Tab::Basics));
    // The first NPC or object starting it (🎯 goes there), else an item.
    let first = [(Who::Npc, SpawnKind::Creature), (Who::Object, SpawnKind::GameObject)]
        .into_iter()
        .find_map(|(w, kind)| {
            let t = w.table(true)?;
            edit.rows(t).iter().map(|r| int(r, "id")).find(|&id| id > 0).map(|id| (kind, id as u32))
        });
    let from = who_names(edit, starters, true, names);
    let mut starter = None;
    out.push((
        match from.first() {
            Some(f) => {
                if let Some((kind, id)) = first {
                    starter = Some((out.len(), kind, id));
                }
                let who = match first {
                    Some((SpawnKind::Creature, id)) => names.creatures.name(id).map(str::to_string),
                    Some((SpawnKind::GameObject, id)) => names.objects.name(id).map(str::to_string),
                    None => None,
                };
                let more = match from.len() {
                    1 => String::new(),
                    n => format!(" +{}", n - 1),
                };
                format!("from {}{more}", who.unwrap_or_else(|| f.clone()))
            }
            None => "no starter".to_string(),
        },
        Tab::StartEnd,
    ));
    if int(q, "Type") == 1 {
        out.push(("Elite".to_string(), Tab::Basics));
    }
    (out, starter)
}

/// A section's title (with an optional hover note).
pub(crate) use crate::editor_shell::{end_section, heading};

/// A facet of a quest row.
type F<'a> = Facet<View<'a>>;

/// One section of single facets: its rows, then its rare ones under "Other".
#[allow(clippy::too_many_arguments)]
fn facet_section<'a>(
    ui: &mut egui::Ui,
    title: &str,
    note: Option<&str>,
    q: &mut Row,
    d: &Row,
    shown: &mut Shown,
    v: &View<'a>,
    list: &[F<'a>],
) {
    shell::facet_section(ui, title, note, v.open_other, q, d, shown, v, list);
}

/// Repeated slots in the quest row (objectives, reward items, emotes), shown as a list box:
/// slot i's columns are each of `cols` with i after it.
pub(crate) struct Slots {
    pub(crate) salt: &'static str,
    pub(crate) title: &'static str,
    /// What the box holds, behind the ? after its title.
    pub(crate) help: &'static str,
    pub(crate) n: usize,
    /// A slot's columns (without the number), all moved when a slot before them is removed;
    /// the first `used` of them make a slot count as used.
    pub(crate) cols: &'static [&'static str],
    pub(crate) used: usize,
    /// `Shown` keys (+ the number) that move with the slot; any of them shows the slot.
    pub(crate) marks: &'static [&'static str],
    /// Why there's no `+` with every slot taken.
    pub(crate) full: &'static str,
    /// The box's column headings and what each means.
    pub(crate) columns: &'static [crate::listbox::Col<'static>],
    /// The column taking the room left ([`crate::table`]): the name-like one.
    pub(crate) fill: usize,
}

impl Slots {
    fn col(&self, k: usize, i: usize) -> String {
        format!("{}{i}", self.cols[k])
    }

    /// The slots in use, in order.
    pub(crate) fn used(&self, q: &Row, d: &Row, shown: &Shown) -> Vec<usize> {
        (1..=self.n)
            .filter(|&i| {
                record::get(q, &self.col(0, i)).is_some()
                    && ((0..self.used).any(|k| facets::differs(q, d, &self.col(k, i)))
                        || self.marks.iter().any(|m| shown.contains(&format!("{m}{i}"))))
            })
            .collect()
    }

    /// Remove slot `i`: the later ones move up, the last goes back to its defaults.
    pub(crate) fn remove(&self, q: &mut Row, d: &Row, shown: &mut Shown, i: usize) {
        for k in i..self.n {
            for c in 0..self.cols.len() {
                let next = record::get(q, &self.col(c, k + 1)).cloned();
                if let (Some(v), Some(slot)) = (next, record::get_mut(q, &self.col(c, k))) {
                    *slot = v;
                }
            }
            for m in self.marks {
                if shown.remove(&format!("{m}{}", k + 1)) {
                    shown.insert(format!("{m}{k}"));
                } else {
                    shown.remove(&format!("{m}{k}"));
                }
            }
        }
        let last: Vec<String> = (0..self.cols.len()).map(|c| self.col(c, self.n)).collect();
        let last: Vec<&str> = last.iter().map(String::as_str).collect();
        facets::clear(q, d, &last);
        for m in self.marks {
            shown.remove(&format!("{m}{}", self.n));
        }
    }

    /// The box: `cells` draws a used slot's cells, `add` fills the first free slot.
    pub(crate) fn draw(
        &self,
        ui: &mut egui::Ui,
        q: &mut Row,
        d: &Row,
        shown: &mut Shown,
        mut cells: impl FnMut(&mut crate::table::Cells, &mut Row, &mut Shown, usize),
        add: impl FnOnce(&mut Row, &mut Shown, usize),
    ) {
        if record::get(q, &self.col(0, 1)).is_none() {
            return;
        }
        let used = self.used(q, d, shown);
        let free = (1..=self.n).find(|i| !used.contains(i));
        let out = list_box(
            ui,
            self.salt,
            self.title,
            self.help,
            |_| {},
            self.columns,
            self.fill,
            used.len(),
            |c, k| cells(c, q, shown, used[k]),
            match free {
                Some(_) => Plus::Button,
                None => Plus::Off(self.full),
            },
        );
        if let (true, Some(i)) = (out.add, free) {
            add(q, shown, i);
        }
        if let Some(k) = out.remove {
            self.remove(q, d, shown, used[k]);
        }
    }
}

/// An item slot's cells: the item (✏ opens it) and its count.
fn item_cells(c: &mut crate::table::Cells, q: &mut Row, v: &View, id: &str, count: &str) {
    c.cell(|ui| {
        fields::id(ui, id, q, id, &v.names.items, 1);
        v.edit_item(ui, int(q, id));
    });
    c.cell(|ui| fields::number(ui, q, count, v.range(count)));
}

/// A plain list box of a table's rows owned by the quest (explore triggers, game events).
fn rows_box(
    ui: &mut egui::Ui,
    edit: &mut Record,
    v: &View,
    table: &str,
    (title, help): (&str, &str),
    columns: &[crate::listbox::Col],
    fill: usize,
    new: &[(&str, i64)],
    mut cells: impl FnMut(&mut crate::table::Cells, &mut Row, usize),
) {
    if !v.lim.defaults.contains_key(table) {
        return;
    }
    let rows = edit.rows_mut(table);
    let out = list_box(
        ui,
        ("rows", table),
        title,
        help,
        |_| {},
        columns,
        fill,
        rows.len(),
        |c, i| cells(c, &mut rows[i], i),
        Plus::Button,
    );
    if out.add {
        if let Some(r) = v.lim.new_row(table, new) {
            rows.push(r);
        }
    }
    if let Some(i) = out.remove {
        rows.remove(i);
    }
}

const FLAG_BITS: &[(&str, i64, &str)] = &[
    ("QuestFlags", 0x1, "Stay alive"),
    ("QuestFlags", 0x2, "Party accept"),
    ("QuestFlags", 0x4, "Exploration"),
    ("QuestFlags", 0x8, "Sharable"),
    ("QuestFlags", 0x20, "Epic"),
    ("QuestFlags", 0x40, "Raid"),
    ("QuestFlags", 0x100, "Deliver more"),
    ("QuestFlags", 0x200, "Hidden rewards"),
    ("QuestFlags", 0x400, "Auto-rewarded"),
    ("SpecialFlags", 0x1, "Repeatable"),
    ("SpecialFlags", 0x2, "Explore or event"),
];

fn zone(ui: &mut egui::Ui, q: &mut Row, v: &View) {
    ui.horizontal(|ui| {
        let z = int(q, "ZoneOrSort");
        let mut category = z < 0;
        egui::ComboBox::from_id_salt("forge_quest_zone_kind")
            .width(90.0)
            .selected_text(if category { "Category" } else { "Zone" })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut category, false, "Zone");
                ui.selectable_value(&mut category, true, "Category");
            });
        if category != (z < 0) {
            set_int(q, "ZoneOrSort", -z);
        }
        if category {
            fields::id(ui, "zone_sort", q, "ZoneOrSort", &v.cat.quest_sorts, -1);
        } else {
            fields::id(ui, "zone_sort", q, "ZoneOrSort", &v.cat.zones, 1);
        }
    });
}

fn basics(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    let list: Vec<F> = vec![
        F::new("title", "Title", "The quest's name, in the quest log and over the giver's offer.", &["Title"], |ui, q, v| {
            fields::line(ui, q, "Title", v.text_w.get());
        })
        .always(),
        F::new("level", "Level", "The quest's level (sets its colour in the log and its XP) and, after \"from level\", the lowest level that can take it. A quest level of -1 means always the player's own level.", &["QuestLevel", "MinLevel"], |ui, q, v| {
            ui.horizontal(|ui| {
                fields::number(ui, q, "QuestLevel", v.range("QuestLevel"));
                ui.label("from level");
                fields::number(ui, q, "MinLevel", v.range("MinLevel"));
            });
        })
        .always(),
        F::new("importance", "Importance", "How much the quest matters in its story. It sets the XP to Blizzard's amount for that step at the quest's level (Rewards › XP): Breadcrumb 10%, Errand 25%, Minor 50%, Notable 75%, Normal 100%, Major 125%, Finale 150%, or No XP.\n\nAn XP that isn't one of Blizzard's steps shows as Unusual and is kept until you pick one. Hover the box for how Blizzard rated quests like this one.", &["RewXP"], importance).always(),
        F::new("zone", "Zone or category", "Where the quest log files it: a zone (AreaTable.dbc), or a category such as a profession, a class or Seasonal (QuestSort.dbc).", &["ZoneOrSort"], zone).always(),
        F::new("type", "Quest type", "Shown in the quest log beside its title: Elite, Group, PvP, Raid, Dungeon and so on (QuestInfo.dbc); none = a normal quest.", &["Type"], |ui, q, v| {
            fields::choice(ui, "quest_type", q, "Type", &v.types);
        }),
        F::new("flags", "Flags", "Party accept: party members who can take it are asked to accept it too (escorts).\nSharable: can be shared with the party.\nHidden rewards: the rewards show only when it's turned in.\nAuto-rewarded: rewarded the moment it's done, never in the quest log.\nRepeatable: can be done again.\nExplore or event: done by an area trigger, a spell or a script rather than by the usual objectives.\n\nStay alive, Exploration, Epic, Raid and Deliver more do nothing in VMaNGOS.", &["QuestFlags", "SpecialFlags"], |ui, q, _| {
            fields::tags(ui, "quest_flags", q, FLAG_BITS, &[]);
        }),
        F::new("max", "Max level", "The highest level that can take it; 0 = no limit.", &["MaxLevel"], |ui, q, v| {
            fields::number(ui, q, "MaxLevel", v.range("MaxLevel"));
        })
        .rare(),
        F::new("players", "Suggested players", "Shown in the quest log as \"Suggested players\"; 0 = not shown.", &["SuggestedPlayers"], |ui, q, v| {
            fields::number(ui, q, "SuggestedPlayers", v.range("SuggestedPlayers"));
        })
        .rare(),
        F::new("time", "Time limit (s)", "Seconds the player has to finish it before it fails; 0 = no limit.", &["LimitTime"], |ui, q, v| {
            fields::number(ui, q, "LimitTime", v.range("LimitTime"));
        })
        .rare(),
        F::new("method", "Status", "Normal: done by its objectives. Autocomplete: no objectives, done as soon as it's taken. Disabled: no one can take it.", &["Method"], |ui, q, _| {
            let methods = [
                (0, "Autocomplete (no objectives)".to_string()),
                (1, "Disabled".to_string()),
                (2, "Normal".to_string()),
            ];
            fields::choice(ui, "quest_method", q, "Method", &methods);
        })
        .rare(),
    ];
    facet_section(ui, "General", None, q, d, shown, v, &list);
}

/// Who starts or ends a quest.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Who {
    Npc,
    Object,
    Item,
}

impl Who {
    fn name(self) -> &'static str {
        match self {
            Who::Npc => "NPC",
            Who::Object => "Object",
            Who::Item => "Item",
        }
    }

    /// The relation table for a starter (`start`) or an ender; items start through their own
    /// rows.
    fn table(self, start: bool) -> Option<&'static str> {
        match (self, start) {
            (Who::Npc, true) => Some("creature_questrelation"),
            (Who::Object, true) => Some("gameobject_questrelation"),
            (Who::Npc, false) => Some("creature_involvedrelation"),
            (Who::Object, false) => Some("gameobject_involvedrelation"),
            (Who::Item, _) => None,
        }
    }

    /// The spawns it has in the world (items have none).
    fn spawn_kind(self) -> Option<SpawnKind> {
        match self {
            Who::Npc => Some(SpawnKind::Creature),
            Who::Object => Some(SpawnKind::GameObject),
            Who::Item => None,
        }
    }

    fn lookup<'a>(self, v: &'a View) -> &'a Lookup {
        match self {
            Who::Npc => &v.names.creatures,
            Who::Object => &v.names.objects,
            Who::Item => &v.names.items,
        }
    }
}

/// "Started by" and "Ended by": a list box each, every row a kind (NPC, object, item) and a
/// pick.
fn start_end(ui: &mut egui::Ui, edit: &mut Record, r: usize, starters: &mut Vec<u32>, v: &View) {
    heading(ui, "Start and end", Some("Who offers the quest, and who takes it back"));
    who_box(ui, edit, Some(starters), true, v);
    kept_starters(ui, &mut edit.rows_mut(TEMPLATE)[r], starters, v);
    who_box(ui, edit, None, false, v);
    end_section(ui);
}

/// The items that start it and that the server takes from the bag when it's taken: VMaNGOS
/// (`Player::AddQuest`) destroys the starting item unless the quest asks for it (Collect) or
/// gives it at the start. An amber line per such item, with a button that adds it to Collect.
fn kept_starters(ui: &mut egui::Ui, q: &mut Row, starters: &[u32], v: &View) {
    for &item in starters.iter().filter(|&&i| i != 0) {
        if !takes_starter(q, item) {
            continue;
        }
        let name = v.names.items.name(item).unwrap_or("the item");
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                AMBER,
                format!("The server takes {name} from the bag when the quest starts."),
            );
            let free = (1..=4).find(|i| int(q, &format!("ReqItemId{i}")) == 0);
            let b = ui
                .add_enabled(free.is_some(), egui::Button::new("+ Add it to Collect").small())
                .on_disabled_hover_text("Collect is full (4 items)");
            if let (true, Some(i)) = (b.clicked(), free) {
                set_int(q, &format!("ReqItemId{i}"), i64::from(item));
                set_int(q, &format!("ReqItemCount{i}"), 1);
            }
            crate::help::mark(
                ui,
                "VMaNGOS deletes the item that started a quest unless the quest asks for it \
                 (Objectives › Collect) or gives it at the start (Requirements › Item given at \
                 start). Carry doesn't count. Collect keeps it in the bag; the ender takes it \
                 when the quest is turned in.",
            );
        });
    }
}

/// Whether taking the quest destroys the starting `item` (it's neither collected nor given).
fn takes_starter(q: &Row, item: u32) -> bool {
    let item = i64::from(item);
    !(1..=4).any(|i| int(q, &format!("ReqItemId{i}")) == item) && int(q, "SrcItemId") != item
}

fn who_box(
    ui: &mut egui::Ui,
    edit: &mut Record,
    mut items: Option<&mut Vec<u32>>,
    start: bool,
    v: &View,
) {
    let kinds: &[Who] = if start {
        &[Who::Npc, Who::Object, Who::Item]
    } else {
        &[Who::Npc, Who::Object]
    };
    // Every entry: its kind and where it is (row index, or index into the item list).
    let mut list: Vec<(Who, usize)> = Vec::new();
    for &w in kinds {
        let n = match w.table(start) {
            Some(t) => edit.rows(t).len(),
            None => items.as_deref().map_or(0, |i| i.len()),
        };
        list.extend((0..n).map(|i| (w, i)));
    }
    let mut change: Option<(Who, usize, Who)> = None;
    let mut add: Option<(Who, u32)> = None;
    let mut menu = |ui: &mut egui::Ui| {
        for &k in kinds {
            if ui.button(k.name()).clicked() {
                add = Some((k, 0));
                ui.close();
            }
        }
        // The 3D view's selection, when it's a creature or an object.
        if let Some((kind, entry)) = v.selected_spawn {
            let who = match kind {
                SpawnKind::Creature => Who::Npc,
                SpawnKind::GameObject => Who::Object,
            };
            let name = who.lookup(v).name(entry).unwrap_or("?");
            ui.separator();
            if ui
                .button(format!("The selected {}: {name}", who.name().to_lowercase()))
                .clicked()
            {
                add = Some((who, entry));
                ui.close();
            }
        }
    };
    let out = list_box(
        ui,
        ("who", start),
        if start { "Started by" } else { "Ended by" },
        if start {
            "Who offers the quest: NPCs, objects, or items that start it when looted. Any of them will do."
        } else {
            "Who takes the quest back: NPCs or objects. Any of them will do."
        },
        |ui| {
            if list.len() > 1 {
                ui.label(egui::RichText::new("any of them").weak());
            }
        },
        &[("Kind", "An NPC, an object or (to start it) an item."), ("Who", "Which one.")],
        1,
        list.len(),
        |c, n| {
            let (w, i) = list[n];
            let mut kind = w;
            c.cell(|ui| {
                egui::ComboBox::from_id_salt(("forge_quest_who", start, n))
                    .width(80.0)
                    .selected_text(kind.name())
                    .show_ui(ui, |ui| {
                        for &k in kinds {
                            ui.selectable_value(&mut kind, k, k.name());
                        }
                    });
            });
            if kind != w {
                change = Some((w, i, kind));
            }
            let salt = format!("who{start}{n}");
            c.cell(|ui| match w.table(start) {
                Some(t) => {
                    fields::id(ui, &salt, &mut edit.rows_mut(t)[i], "id", w.lookup(v), 1);
                    if let Some(kind) = w.spawn_kind() {
                        let id = int(&edit.rows(t)[i], "id");
                        v.go_to(ui, kind, id);
                        if kind == SpawnKind::Creature {
                            v.edit_npc(ui, id);
                        } else {
                            v.edit_object(ui, id);
                        }
                    }
                }
                None => {
                    if let Some(items) = items.as_deref_mut() {
                        pick(ui, &salt, &mut items[i], &v.names.items);
                        v.edit_item(ui, i64::from(items[i]));
                    }
                }
            });
        },
        Plus::Menu(&mut menu),
    );
    let take = |edit: &mut Record, items: Option<&mut Vec<u32>>, w: Who, i: usize| -> u32 {
        match w.table(start) {
            Some(t) => int(&edit.rows_mut(t).remove(i), "id").max(0) as u32,
            None => items.map_or(0, |items| items.remove(i)),
        }
    };
    if let Some(n) = out.remove {
        let (w, i) = list[n];
        take(edit, items.as_deref_mut(), w, i);
    } else if let Some((w, i, to)) = change {
        // A new kind means a new pick (an NPC's id isn't an object's).
        take(edit, items.as_deref_mut(), w, i);
        add_who(edit, items, start, to, 0, v);
    } else if let Some((who, id)) = add {
        add_who(edit, items, start, who, id, v);
    }
}

fn add_who(
    edit: &mut Record,
    items: Option<&mut Vec<u32>>,
    start: bool,
    who: Who,
    id: u32,
    v: &View,
) {
    match who.table(start) {
        Some(t) => {
            if let Some(r) = v
                .lim
                .new_row(t, &[("id", id as i64), ("quest", v.entry as i64)])
            {
                edit.rows_mut(t).push(r);
            }
        }
        None => {
            if let Some(items) = items {
                items.push(id);
            }
        }
    }
}

/// An id picked from a lookup, for a value that isn't a row column.
fn pick(ui: &mut egui::Ui, salt: &str, v: &mut u32, lookup: &Lookup) -> bool {
    let mut row: Row = vec![("v".into(), mysql::Value::Int(*v as i64))];
    let changed = fields::id(ui, salt, &mut row, "v", lookup, 1);
    if changed {
        *v = int(&row, "v").max(0) as u32;
    }
    changed
}

const RACE_BITS: &[(&str, i64, &str)] = &[
    ("RequiredRaces", 1, "Human"),
    ("RequiredRaces", 4, "Dwarf"),
    ("RequiredRaces", 8, "Night Elf"),
    ("RequiredRaces", 64, "Gnome"),
    ("RequiredRaces", 2, "Orc"),
    ("RequiredRaces", 16, "Undead"),
    ("RequiredRaces", 32, "Tauren"),
    ("RequiredRaces", 128, "Troll"),
];
const CLASS_BITS: &[(&str, i64, &str)] = &[
    ("RequiredClasses", 1, "Warrior"),
    ("RequiredClasses", 2, "Paladin"),
    ("RequiredClasses", 4, "Hunter"),
    ("RequiredClasses", 8, "Rogue"),
    ("RequiredClasses", 16, "Priest"),
    ("RequiredClasses", 64, "Shaman"),
    ("RequiredClasses", 128, "Mage"),
    ("RequiredClasses", 256, "Warlock"),
    ("RequiredClasses", 1024, "Druid"),
];

/// A quest id field with an Open button (`col` may hold it negated).
fn quest_link(ui: &mut egui::Ui, q: &mut Row, col: &str, v: &View) {
    ui.horizontal(|ui| {
        let sign = if int(q, col) < 0 { -1 } else { 1 };
        fields::id(ui, col, q, col, &v.names.quests, sign);
        v.open(ui, int(q, col).abs());
    });
}

/// A limit on who can take the quest: one row of the "Who can take it" box.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    /// A class allowed (its `RequiredClasses` bit).
    Class(i64),
    /// A race allowed (its `RequiredRaces` bit).
    Race(i64),
    Skill,
    Prev,
    MinRep,
    MaxRep,
    Breadcrumb,
    Exclusive,
    Condition,
}

/// The single-value needs: (need, label, `Shown` key, columns, what it means).
const NEEDS: &[(Need, &str, &str, &[&str], &str)] = &[
    (Need::Skill, "Skill", "req_skill", &["RequiredSkill", "RequiredSkillValue"], "A profession (or other skill) the player needs, and how high, to take it."),
    (Need::Prev, "Previous quest", "req_prev", &["PrevQuestId"], "A quest the player needs first: \"done\" = turned in, \"in progress\" = in their log right now."),
    (Need::MinRep, "Min reputation", "req_minrep", &["RequiredMinRepFaction", "RequiredMinRepValue"], "The player needs at least this reputation with the faction to take it (raw points: 3000 = Friendly, 9000 = Honored, 21000 = Revered, 42000 = Exalted)."),
    (Need::MaxRep, "Max reputation", "req_maxrep", &["RequiredMaxRepFaction", "RequiredMaxRepValue"], "The player must be below this reputation with the faction to take it (raw points, as Min reputation)."),
    (Need::Breadcrumb, "Breadcrumb for", "req_breadcrumb", &["BreadcrumbForQuestId"], "This quest only leads to that one: it can't be taken once that quest is taken or done."),
    (Need::Exclusive, "Exclusive group", "req_exclusive", &["ExclusiveGroup"], "Quests sharing a positive number: only one of them can be done. Sharing a negative number: all of them must be done before the next quest opens."),
    (Need::Condition, "Condition", "req_condition", &["RequiredCondition"], "A conditions id the player must meet to take it."),
];

/// The rows of "Who can take it": each class and race the masks name (none = everyone), then
/// each other need that's set (or just added).
fn needs(q: &Row, shown: &Shown) -> Vec<Need> {
    let mut out = Vec::new();
    let classes = int(q, "RequiredClasses");
    if !crate::item_types::everyone(classes, crate::item_types::ALL_CLASSES) {
        out.extend(CLASS_BITS.iter().filter(|(_, b, _)| classes & b != 0).map(|(_, b, _)| Need::Class(*b)));
    }
    let races = int(q, "RequiredRaces");
    if !crate::item_types::everyone(races, crate::item_types::ALL_RACES) {
        out.extend(RACE_BITS.iter().filter(|(_, b, _)| races & b != 0).map(|(_, b, _)| Need::Race(*b)));
    }
    for (n, _, key, cols, _) in NEEDS {
        if int(q, cols[0]) != 0 || shown.contains(*key) {
            out.push(*n);
        }
    }
    out
}

/// Requirements: who can take it (one list box), the chain it sits in, and what it hands over at
/// the start.
fn requirements(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    heading(ui, "Requirements", None);
    who_can_take(ui, q, d, shown, v);
    end_section(ui);
    let chain: Vec<F> = vec![
        F::new("next", "Unlocks quest", "A quest that needs this one done before it can be taken (the other way round from Previous quest).", &["NextQuestId"], |ui, q, v| {
            quest_link(ui, q, "NextQuestId", v);
        }),
        F::new("chain", "Next in chain", "Offered straight after this one is turned in, at the same NPC or object. Also tells forge where the quest sits in its chain (Importance).", &["NextQuestInChain"], |ui, q, v| {
            quest_link(ui, q, "NextQuestInChain", v);
        }),
    ];
    facet_section(ui, "Chain", Some("Which quests it opens"), q, d, shown, v, &chain);
    let start: Vec<F> = vec![
        F::new("srcitem", "Item given at start", "An item put in the player's bags when they take the quest (a letter, a tool), and how many. Taken back if they abandon it.", &["SrcItemId", "SrcItemCount"], |ui, q, v| {
            ui.horizontal(|ui| {
                fields::id(ui, "src_item", q, "SrcItemId", &v.names.items, 1);
                v.edit_item(ui, int(q, "SrcItemId"));
                ui.label("×");
                fields::number(ui, q, "SrcItemCount", v.range("SrcItemCount"));
            });
        }),
        F::new("srcspell", "Spell cast at start", "A spell cast on the player when they take it.", &["SrcSpell"], |ui, q, v| {
            fields::id(ui, "src_spell", q, "SrcSpell", &v.cat.spells, 1);
        }),
    ];
    facet_section(ui, "At start", Some("What taking it gives the player"), q, d, shown, v, &start);
}

/// "Who can take it": one list box of needs. A kind with no row isn't needed: no Class rows =
/// every class, no Skill row = no skill (the item editor's "Who can use it", for quests).
fn who_can_take(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    use crate::item_types::{everyone, ALL_CLASSES, ALL_RACES};
    let rows = needs(q, shown);
    let mut add: Option<Need> = None;
    let mut add_mask: Option<i64> = None;
    let (classes, races) = (int(q, "RequiredClasses"), int(q, "RequiredRaces"));
    // A mask with a bit added (from "everyone": just that one) or taken off (none left = 0).
    let with = |mask: i64, bit: i64, all: i64| if everyone(mask, all) { bit } else { mask | bit };
    let without = |mask: i64, bit: i64| (mask & !bit).max(0);
    let mut menu = |ui: &mut egui::Ui| {
        ui.menu_button("Class", |ui| {
            for (_, b, name) in CLASS_BITS {
                let has = !everyone(classes, ALL_CLASSES) && classes & b != 0;
                if ui.add_enabled(!has, egui::Button::new(*name)).clicked() {
                    add = Some(Need::Class(*b));
                    ui.close();
                }
            }
        });
        ui.menu_button("Race", |ui| {
            for (label, mask) in [("Alliance", ALLIANCE), ("Horde", HORDE)] {
                if ui.button(format!("{label} (every {label} race)")).clicked() {
                    add_mask = Some(mask);
                    ui.close();
                }
            }
            ui.separator();
            for (_, b, name) in RACE_BITS {
                let has = !everyone(races, ALL_RACES) && races & b != 0;
                if ui.add_enabled(!has, egui::Button::new(*name)).clicked() {
                    add = Some(Need::Race(*b));
                    ui.close();
                }
            }
        });
        for (n, label, _, _, _) in NEEDS {
            if ui
                .add_enabled(!rows.contains(n), egui::Button::new(*label))
                .on_disabled_hover_text("Already in the list")
                .clicked()
            {
                add = Some(*n);
                ui.close();
            }
        }
    };
    let out = list_box(
        ui,
        "quest_who",
        "Who can take it",
        "What a player needs to be offered the quest. Each row is one need. A kind with no row isn't needed: no Class rows = every class can take it, no Race rows = every race, no Skill row = no skill needed, and so on. Level limits are on the General tab. + adds a need; - removes the picked one.",
        |ui| {
            if rows.is_empty() {
                ui.label(egui::RichText::new("everyone").weak());
            }
        },
        &[("Need", "The kind of need: class and race rows each allow one more class or race."), ("Is", "What the player needs.")],
        1,
        rows.len(),
        |c, k| {
            let n = rows[k];
            match n {
                Need::Class(b) | Need::Race(b) => {
                    let (col, bits, label, help) = match n {
                        Need::Class(_) => ("RequiredClasses", CLASS_BITS, "Class", "A class that can take it. With Class rows, only those classes can; with none, every class can."),
                        _ => ("RequiredRaces", RACE_BITS, "Race", "A race that can take it. With Race rows, only those races can; with none, every race can."),
                    };
                    c.cell(|ui| crate::help::label(ui, label, help));
                    c.cell(|ui| {
                        let name = bits.iter().find(|x| x.1 == b).map_or("?", |x| x.2);
                        let mask = int(q, col);
                        let mut pick = None;
                        egui::ComboBox::from_id_salt(("quest_who_bit", col, b))
                            .selected_text(name)
                            .show_ui(ui, |ui| {
                                for (_, o, nm) in bits {
                                    let taken = *o != b && mask & o != 0;
                                    if ui.add_enabled(!taken, egui::Button::selectable(*o == b, *nm)).clicked() && *o != b {
                                        pick = Some(*o);
                                    }
                                }
                            });
                        if let Some(o) = pick {
                            set_int(q, col, (mask & !b) | o);
                        }
                    });
                }
                _ => {
                    let (_, label, _, _, help) = NEEDS.iter().find(|x| x.0 == n).copied().unwrap_or(NEEDS[0]);
                    c.cell(|ui| crate::help::label(ui, label, help));
                    c.cell(|ui| match n {
                        Need::Skill => {
                            fields::id(ui, "req_skill", q, "RequiredSkill", &v.cat.skills, 1);
                            ui.label("at");
                            fields::number(ui, q, "RequiredSkillValue", v.range("RequiredSkillValue"));
                        }
                        Need::Prev => {
                            let p = int(q, "PrevQuestId");
                            let mut active = p < 0;
                            egui::ComboBox::from_id_salt("forge_quest_prev_kind")
                                .width(90.0)
                                .selected_text(if active { "in progress" } else { "done" })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut active, false, "done");
                                    ui.selectable_value(&mut active, true, "in progress");
                                });
                            if active != (p < 0) {
                                set_int(q, "PrevQuestId", -p);
                            }
                            quest_link(ui, q, "PrevQuestId", v);
                        }
                        Need::MinRep | Need::MaxRep => {
                            let (f, val) = if n == Need::MinRep {
                                ("RequiredMinRepFaction", "RequiredMinRepValue")
                            } else {
                                ("RequiredMaxRepFaction", "RequiredMaxRepValue")
                            };
                            fields::id(ui, f, q, f, &v.cat.factions, 1);
                            ui.label(if n == Need::MinRep { "at least" } else { "below" });
                            fields::number(ui, q, val, v.range(val));
                        }
                        Need::Breadcrumb => quest_link(ui, q, "BreadcrumbForQuestId", v),
                        Need::Exclusive => {
                            fields::number(ui, q, "ExclusiveGroup", v.range("ExclusiveGroup"));
                        }
                        Need::Condition => {
                            fields::number(ui, q, "RequiredCondition", v.range("RequiredCondition"));
                        }
                        _ => {}
                    });
                }
            }
        },
        Plus::Menu(&mut menu),
    );
    if let Some(mask) = add_mask {
        let now = int(q, "RequiredRaces");
        set_int(q, "RequiredRaces", if everyone(now, ALL_RACES) { mask } else { now | mask });
    }
    match add {
        Some(Need::Class(b)) => set_int(q, "RequiredClasses", with(classes, b, ALL_CLASSES)),
        Some(Need::Race(b)) => set_int(q, "RequiredRaces", with(races, b, ALL_RACES)),
        Some(n) => {
            if let Some((_, _, key, _, _)) = NEEDS.iter().find(|x| x.0 == n) {
                shown.insert(key.to_string());
            }
        }
        None => {}
    }
    if let Some(k) = out.remove {
        match rows[k] {
            Need::Class(b) => set_int(q, "RequiredClasses", without(classes, b)),
            Need::Race(b) => set_int(q, "RequiredRaces", without(races, b)),
            n => {
                if let Some((_, _, key, cols, _)) = NEEDS.iter().find(|x| x.0 == n) {
                    shown.remove(*key);
                    facets::clear(q, d, cols);
                }
            }
        }
    }
}

const KILL: Slots = Slots {
    salt: "kill",
    title: "Kill or use",
    help: "Creatures to kill, or objects to use, and how many. \"With spell\": the kill or use counts only when done with that spell (e.g. a quest item's spell on the target).",
    n: 4,
    cols: &["ReqCreatureOrGOId", "ReqCreatureOrGOCount", "ReqSpellCast", "ObjectiveText"],
    used: 3,
    marks: &["use"],
    full: "A quest has at most 4 kill or use objectives",
    columns: &[("Does", "Kill a creature, or use an object."), ("What", "The creature or object."), ("Count", "How many."), ("With spell", "Counts only when done with this spell; none = any way.")],
    fill: 1,
};
const COLLECT: Slots = Slots {
    salt: "collect",
    title: "Collect",
    help: "Items to bring to the ender; they're taken when it's turned in.",
    n: 4,
    cols: &["ReqItemId", "ReqItemCount"],
    used: 2,
    marks: &[],
    full: "A quest has at most 4 items to collect",
    columns: &[("Item", "The item."), ("Count", "How many."), ("Drops from", "Where it drops now (read only; loot is edited with its creature or object).")],
    fill: 0,
};
const CARRY: Slots = Slots {
    salt: "carry",
    title: "Carry",
    help: "Items the player must have in their bags (often one given at the start); taken when it's turned in.",
    n: 4,
    cols: &["ReqSourceId", "ReqSourceCount"],
    used: 2,
    marks: &[],
    full: "A quest has at most 4 carried items",
    columns: &[("Item", "The item."), ("Count", "How many.")],
    fill: 0,
};

fn objectives(ui: &mut egui::Ui, edit: &mut Record, r: usize, d: &Row, shown: &mut Shown, v: &View) {
    let list: Vec<F> = vec![
        F::new(
            "repgoal",
            "Reach reputation",
            "An objective: reach this reputation with the faction.",
            &["RepObjectiveFaction", "RepObjectiveValue"],
            |ui, q, v| {
                ui.horizontal(|ui| {
                    fields::id(ui, "rep_obj", q, "RepObjectiveFaction", &v.cat.factions, 1);
                    ui.label("at");
                    fields::number(ui, q, "RepObjectiveValue", v.range("RepObjectiveValue"));
                });
            },
        )
        .rare(),
        F::new("pay", "Pay money", "An objective: the player pays this much when turning it in.", &["RewOrReqMoney"], |ui, q, v| {
            // Stored negative: the player pays it at the end (a positive value is a reward).
            let mut c = (-int(q, "RewOrReqMoney")).max(0);
            if fields::money_value(ui, &mut c, -v.range("RewOrReqMoney").0) {
                set_int(q, "RewOrReqMoney", -c);
            }
        })
        .when(|q| int(q, "RewOrReqMoney") < 0)
        .rare(),
    ];
    heading(ui, "Objectives", Some("What the player has to do; the quest log lists each"));
    {
        let q = &mut edit.rows_mut(TEMPLATE)[r];
        KILL.draw(
            ui,
            q,
            d,
            shown,
            |c, q, shown, i| {
                let id_col = format!("ReqCreatureOrGOId{i}");
                let use_key = format!("use{i}");
                let id = int(q, &id_col);
                let mut object = id < 0 || (id == 0 && shown.contains(&use_key));
                let was = object;
                c.cell(|ui| {
                    egui::ComboBox::from_id_salt(("forge_quest_kill_kind", i))
                        .width(90.0)
                        .selected_text(if object { "Use object" } else { "Kill" })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut object, false, "Kill");
                            ui.selectable_value(&mut object, true, "Use object");
                        });
                });
                if was != object {
                    set_int(q, &id_col, -id);
                    if object {
                        shown.insert(use_key);
                    } else {
                        shown.remove(&use_key);
                    }
                }
                c.cell(|ui| {
                    let (lookup, sign, kind) = if object {
                        (&v.names.objects, -1, SpawnKind::GameObject)
                    } else {
                        (&v.names.creatures, 1, SpawnKind::Creature)
                    };
                    fields::id(ui, &id_col, q, &id_col, lookup, sign);
                    let id = int(q, &id_col).abs();
                    v.go_to(ui, kind, id);
                    if object {
                        v.edit_object(ui, id);
                    } else {
                        v.edit_npc(ui, id);
                    }
                });
                let count = format!("ReqCreatureOrGOCount{i}");
                c.cell(|ui| fields::number(ui, q, &count, v.range(&count)));
                let spell = format!("ReqSpellCast{i}");
                c.cell(|ui| fields::id(ui, &spell, q, &spell, &v.cat.spells, 1));
            },
            |q, _, i| set_int(q, &format!("ReqCreatureOrGOCount{i}"), 1),
        );
        COLLECT.draw(
            ui,
            q,
            d,
            shown,
            |c, q, _, i| {
                let id = format!("ReqItemId{i}");
                item_cells(c, q, v, &id, &format!("ReqItemCount{i}"));
                c.cell(|ui| drops_cell(ui, v, int(q, &id)));
            },
            |q, _, i| set_int(q, &format!("ReqItemCount{i}"), 1),
        );
        CARRY.draw(
            ui,
            q,
            d,
            shown,
            |c, q, _, i| item_cells(c, q, v, &format!("ReqSourceId{i}"), &format!("ReqSourceCount{i}")),
            |q, _, i| set_int(q, &format!("ReqSourceCount{i}"), 1),
        );
    }
    // Explore: the area triggers that complete it (their own table).
    let lim = v.lim.limit("areatrigger_involvedrelation", "id");
    rows_box(
        ui,
        edit,
        v,
        "areatrigger_involvedrelation",
        ("Explore", "Area triggers the player must reach; the quest is done once they've been there."),
        &[("Area trigger", "An areatrigger id (AreaTrigger.dbc): a spot in the world.")],
        0,
        &[("id", 0), ("quest", v.entry as i64)],
        |c, t, i| {
            c.cell(|ui| ui.push_id(("trigger", i), |ui| fields::number(ui, t, "id", lim)));
        },
    );
    let q = &mut edit.rows_mut(TEMPLATE)[r];
    ui.add_space(4.0);
    facets::other(ui, "Objectives", v.open_other, q, d, &list, v);
    end_section(ui);
}

/// Where a required item drops (read only; loot is edited with its creature or object): a
/// list box cell, the first two sources with ✏, the rest on hover.
fn drops_cell(ui: &mut egui::Ui, v: &View, item: i64) {
    if item <= 0 {
        ui.label("");
        return;
    }
    let found: Vec<&DropSource> = v.drops.iter().filter(|d| d.item as i64 == item).collect();
    if found.is_empty() {
        ui.label(egui::RichText::new("nothing (no loot has it)").weak());
        return;
    }
    let text = |d: &DropSource| {
        let lookup = if d.object { &v.names.objects } else { &v.names.creatures };
        let quest = if d.quest_only { ", quest only" } else { "" };
        format!("{} ({}%{quest})", lookup.name(d.source).unwrap_or("?"), d.chance)
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for d in found.iter().take(2) {
            ui.label(egui::RichText::new(text(d)).weak());
            if !d.object {
                v.edit_npc(ui, d.source as i64);
            }
        }
        if found.len() > 2 {
            let all: Vec<String> = found.iter().map(|d| text(d)).collect();
            ui.label(egui::RichText::new(format!("+{} more", found.len() - 2)).weak())
                .on_hover_text(all.join("\n"));
        }
    });
}

fn text_area(ui: &mut egui::Ui, q: &mut Row, col: &str, rows: usize) {
    fields::area(ui, q, col, rows);
}

fn texts(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    let list: Vec<F> = vec![
        F::new("details", "Description", "The story shown when the quest is offered.", &["Details"], |ui, q, _| {
            text_area(ui, q, "Details", 5)
        }),
        F::new("objtext", "Quest log objectives", "The short summary under \"Quest Objectives\" in the quest log and the offer.", &["Objectives"], |ui, q, _| {
            text_area(ui, q, "Objectives", 2)
        }),
        F::new("progress", "Progress", "What the ender says when spoken to before the quest is done (or asking for the items).", &["RequestItemsText"], |ui, q, _| {
            text_area(ui, q, "RequestItemsText", 3)
        }),
        F::new("completion", "Completion", "What the ender says when the quest is turned in, above the rewards.", &["OfferRewardText"], |ui, q, _| {
            text_area(ui, q, "OfferRewardText", 4)
        }),
        F::new("endtext", "End text", "A line the quest log shows once the objectives are done; rarely used.", &["EndText"], |ui, q, v| {
            fields::line(ui, q, "EndText", v.text_w.get());
        })
        .rare(),
        F::new("ot1", "Objective line 1", "Replaces the quest log's line for objective 1 (e.g. \"Investigate the cave\"); empty = the creature or object's name and count.", &["ObjectiveText1"], |ui, q, v| {
            fields::line(ui, q, "ObjectiveText1", v.text_w.get());
        })
        .rare(),
        F::new("ot2", "Objective line 2", "Replaces the quest log's line for objective 2; empty = the creature or object's name and count.", &["ObjectiveText2"], |ui, q, v| {
            fields::line(ui, q, "ObjectiveText2", v.text_w.get());
        })
        .rare(),
        F::new("ot3", "Objective line 3", "Replaces the quest log's line for objective 3; empty = the creature or object's name and count.", &["ObjectiveText3"], |ui, q, v| {
            fields::line(ui, q, "ObjectiveText3", v.text_w.get());
        })
        .rare(),
        F::new("ot4", "Objective line 4", "Replaces the quest log's line for objective 4; empty = the creature or object's name and count.", &["ObjectiveText4"], |ui, q, v| {
            fields::line(ui, q, "ObjectiveText4", v.text_w.get());
        })
        .rare(),
    ];
    // Full-width blocks, not grid rows: long text needs the width.
    heading(
        ui,
        "Texts",
        Some("$N name · $C class · $R race · $G male:female; · $B line break"),
    );
    facets::blocks(ui, q, d, &list, shown, v);
    facets::other(ui, "Texts", v.open_other, q, d, &list, v);
    end_section(ui);
}

/// The texts in the other clients' languages (a `locales_quest` row is made once something is
/// typed).
fn translations(ui: &mut egui::Ui, edit: &mut Record, loaded: &QuestRecord, locale: &mut usize) {
    const TABLE: &str = "locales_quest";
    if !loaded.record.defaults.contains_key(TABLE) {
        return;
    }
    heading(ui, "Translations", Some("The quest's texts in the other clients' languages"));
    if *locale == 0 {
        *locale = 1;
    }
    ui.horizontal_wrapped(|ui| {
        for &(n, name) in LOCALES {
            ui.selectable_value(locale, n, name);
        }
    });
    let had = !edit.rows(TABLE).is_empty();
    let mut t = match edit.rows(TABLE).first() {
        Some(t) => t.clone(),
        None => match loaded.record.new_row(TABLE, &[("entry", loaded.entry as i64)]) {
            Some(t) => t,
            None => return,
        },
    };
    let before = t.clone();
    let w = ui.available_width();
    for (col, label) in LOCALE_TEXTS {
        let c = format!("{col}_loc{locale}");
        if record::get(&t, &c).is_none() {
            continue;
        }
        crate::help::label(ui, label, &format!("The {} for players of this language; empty = the English one.", label.to_lowercase()));
        ui.push_id(&c, |ui| {
            if matches!(*col, "Details" | "Objectives" | "RequestItemsText" | "OfferRewardText") {
                text_area(ui, &mut t, &c, 2);
            } else {
                fields::line(ui, &mut t, &c, w);
            }
        });
    }
    if t != before {
        if had {
            edit.rows_mut(TABLE)[0] = t;
        } else {
            edit.rows_mut(TABLE).push(t);
        }
    }
    end_section(ui);
}

const CHOICE: Slots = Slots {
    salt: "choice",
    title: "Choose one of",
    help: "Items offered as a reward: the player picks one of them.",
    n: 6,
    cols: &["RewChoiceItemId", "RewChoiceItemCount"],
    used: 2,
    marks: &[],
    full: "A quest offers at most 6 items to choose from",
    columns: &[("Item", "The item."), ("Count", "How many of it.")],
    fill: 0,
};
const GIVEN: Slots = Slots {
    salt: "given",
    title: "Always given",
    help: "Items every player gets for turning it in.",
    n: 4,
    cols: &["RewItemId", "RewItemCount"],
    used: 2,
    marks: &[],
    full: "A quest gives at most 4 items",
    columns: &[("Item", "The item."), ("Count", "How many of it.")],
    fill: 0,
};
const REPUTATION: Slots = Slots {
    salt: "reputation",
    title: "Reputation",
    help: "Reputation given for turning it in.",
    n: 5,
    cols: &["RewRepFaction", "RewRepValue"],
    used: 2,
    marks: &["rewrep"],
    full: "A quest gives reputation with at most 5 factions",
    columns: &[("Faction", "The faction."), ("Gives", "How much reputation (negative takes it away).")],
    fill: 0,
};

const AMBER: egui::Color32 = egui::Color32::from_rgb(240, 160, 80);

/// The quest's importance in its story: the step Blizzard's designers picked, which sets the XP
/// (Blizzard's for that step at the quest's level, shown in Rewards), and how Blizzard rated
/// quests like this one. The raw XP is edited in Advanced; one off Blizzard's table is
/// "Unusual" and kept.
fn importance(ui: &mut egui::Ui, q: &mut Row, v: &View) {
    let (level, xp) = (int(q, "QuestLevel"), int(q, "RewXP"));
    let now = rewards::step_of(level, xp);
    ui.horizontal(|ui| {
        if rewards::xp(level, 1).is_none() {
            ui.label(format!("{xp} XP"));
            ui.label(egui::RichText::new(format!("(no Blizzard table for level {level}: set it in Advanced)")).weak());
            return;
        }
        let mut pick = now;
        let shown = match now {
            Some(s) => rewards::step_name(s),
            None => format!("Unusual: {xp} XP"),
        };
        egui::ComboBox::from_id_salt("forge_quest_importance")
            .selected_text(egui::RichText::new(shown).color(if now.is_some() {
                ui.visuals().text_color()
            } else {
                AMBER
            }))
            .show_ui(ui, |ui| {
                for s in 0..rewards::STEPS.len() {
                    let x = rewards::xp(level, s).unwrap_or(0);
                    ui.selectable_value(&mut pick, Some(s), format!("{} · {x} XP", rewards::step_name(s)))
                        .on_hover_text(rewards::STEPS[s].1);
                }
            })
            .response
            .on_hover_text(format!("Blizzard's {}: {}", v.like.what, v.like.top()));
        if let (Some(s), true) = (pick, pick != now) {
            set_step(q, level, s);
        }
    });
}

/// The XP (read only): set by the importance (Basics), raw in Advanced.
fn xp_amount(ui: &mut egui::Ui, q: &mut Row, _: &View) {
    let (level, xp) = (int(q, "QuestLevel"), int(q, "RewXP"));
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("{xp} XP"));
        match rewards::step_of(level, xp) {
            Some(s) => {
                ui.label(egui::RichText::new(format!("from its importance: {}", rewards::step_name(s))).weak());
            }
            None => {
                ui.colored_label(AMBER, "Unusual");
            }
        }
    });
}

/// Set an importance step: Blizzard's XP and level-60 money for it.
fn set_step(q: &mut Row, level: i64, step: usize) {
    if let (Some(x), Some(m)) = (rewards::xp(level, step), rewards::max_level_money(level, step)) {
        set_int(q, "RewXP", x);
        set_int(q, "RewMoneyMaxLevel", m);
    }
}

/// The money paid instead of XP at max level: follows the step (read only).
fn max_level_money(ui: &mut egui::Ui, q: &mut Row, _: &View) {
    let (level, stored) = (int(q, "QuestLevel"), int(q, "RewMoneyMaxLevel"));
    ui.horizontal_wrapped(|ui| {
        ui.label(money_text(stored));
        let table = rewards::step_of(level, int(q, "RewXP")).and_then(|s| rewards::max_level_money(level, s));
        if let Some(t) = table.filter(|t| *t != stored) {
            ui.colored_label(AMBER, "Unusual")
                .on_hover_text(format!("Blizzard's amount for this step is {}; kept as it is", money_text(t)));
        }
    });
}

/// "1× · 18s".
fn money_label(level: i64, choice: usize) -> String {
    match choice {
        0 => "None".to_string(),
        c => format!(
            "{} · {}",
            rewards::MONEY[c].0,
            money_text(rewards::money(level, c).unwrap_or(0))
        ),
    }
}

/// The money reward: none or a multiple of what Blizzard's quests of the level usually gave.
fn reward_money(ui: &mut egui::Ui, q: &mut Row, v: &View) {
    let (level, m) = (int(q, "QuestLevel"), int(q, "RewOrReqMoney"));
    if m < 0 {
        // The same column holds money to pay: say so rather than offer a choice over it.
        ui.label(
            egui::RichText::new(format!(
                "None: the player pays {} (Objectives › Other › Pay money)",
                money_text(-m)
            ))
            .weak(),
        );
        return;
    }
    if rewards::usual_money(level).is_none() {
        ui.label(format!("{} (no Blizzard table for level {level}: set it in Advanced)", money_text(m)));
        return;
    }
    let now = rewards::money_choice(level, m);
    ui.horizontal_wrapped(|ui| {
        let mut pick = now;
        let shown = match now {
            Some(c) => money_label(level, c),
            None => format!("Unusual: {}", money_text(m)),
        };
        egui::ComboBox::from_id_salt("forge_quest_money")
            .selected_text(egui::RichText::new(shown).color(if now.is_some() {
                ui.visuals().text_color()
            } else {
                AMBER
            }))
            .show_ui(ui, |ui| {
                for c in 0..rewards::MONEY.len() {
                    ui.selectable_value(&mut pick, Some(c), money_label(level, c));
                }
            })
            .response
            .on_hover_text(format!(
                "Blizzard gave money in {}% of {}",
                v.like.money * 100 / v.like.quests.max(1),
                v.like.what
            ));
        if let (Some(c), true) = (pick, pick != now) {
            set_int(q, "RewOrReqMoney", rewards::money(level, c).unwrap_or(0));
        }
    });
}

/// After an edit moved the quest level: XP and money on Blizzard's tables follow it (an
/// unusual value stays as it is).
fn follow_level(q: &mut Row, before: (i64, Option<usize>, Option<usize>)) {
    let (old, step, money) = before;
    let level = int(q, "QuestLevel");
    if level == old {
        return;
    }
    if let Some(s) = step.filter(|_| rewards::xp(level, 1).is_some()) {
        set_step(q, level, s);
    }
    if let Some(m) = rewards::money(level, money.unwrap_or(0)).filter(|_| money.is_some_and(|c| c > 0)) {
        set_int(q, "RewOrReqMoney", m);
    }
}

fn rewards(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    let list: Vec<F> = vec![
        F::new("xp", "XP", "The XP for turning it in, Blizzard's amount for its importance (Basics) at its level. Unusual = not one of Blizzard's steps, kept as it is. The raw number is in Advanced.", &["RewXP"], xp_amount).always(),
        F::new("maxmoney", "Instead of XP at level 60", "Paid only to a level 60 player, in place of the XP they can't earn (patch 1.10). Follows the importance (Basics); Unusual = not Blizzard's amount for it. The raw number is in Advanced.", &["RewMoneyMaxLevel"], max_level_money)
            .always(),
        F::new("money", "Money", "Money for turning it in, as a multiple of what Blizzard's quests of this level usually gave. Unusual = not one of the choices, kept until you pick one. Hover the box for how often Blizzard gave money for quests like this.", &["RewOrReqMoney"], reward_money)
            .when(|q| int(q, "RewOrReqMoney") > 0)
            .always(),
        F::new("spell", "Spell taught", "A spell taught when it's turned in.", &["RewSpell"], |ui, q, v| {
            fields::id(ui, "rew_spell", q, "RewSpell", &v.cat.spells, 1);
        }),
        F::new("spellcast", "Spell cast on the player", "A spell cast on the player when it's turned in (a buff, a teleport).", &["RewSpellCast"], |ui, q, v| {
            fields::id(ui, "rew_spell_cast", q, "RewSpellCast", &v.cat.spells, 1);
        })
        .rare(),
        F::new("mail", "Mail template", "A mail template sent to the player after turning it in; 0 = none.", &["RewMailTemplateId"], |ui, q, v| {
            fields::number(ui, q, "RewMailTemplateId", v.range("RewMailTemplateId"));
        })
        .rare(),
        F::new("maildelay", "Mail sent after (s)", "Seconds after turning it in before that mail arrives.", &["RewMailDelaySecs"], |ui, q, v| {
            fields::number(ui, q, "RewMailDelaySecs", v.range("RewMailDelaySecs"));
        })
        .rare(),
        F::new("mailmoney", "Mail money", "Money attached to that mail.", &["RewMailMoney"], |ui, q, v| {
            fields::money(ui, q, "RewMailMoney", v.range("RewMailMoney"));
        })
        .rare(),
        F::new("spill", "Reputation spillover", "A bit mask that changes how its reputation reward spreads to related factions; 0 = the usual.", &["RewRepSpilloverMask"], |ui, q, v| {
            fields::number(ui, q, "RewRepSpilloverMask", v.range("RewRepSpilloverMask"));
        })
        .rare(),
    ];
    heading(ui, "Rewards", None);
    facets::grid(ui, "Rewards", |ui| facets::rows(ui, q, d, &list, shown, v));
    CHOICE.draw(
        ui,
        q,
        d,
        shown,
        |c, q, _, i| item_cells(c, q, v, &format!("RewChoiceItemId{i}"), &format!("RewChoiceItemCount{i}")),
        |q, _, i| set_int(q, &format!("RewChoiceItemCount{i}"), 1),
    );
    GIVEN.draw(
        ui,
        q,
        d,
        shown,
        |c, q, _, i| item_cells(c, q, v, &format!("RewItemId{i}"), &format!("RewItemCount{i}")),
        |q, _, i| set_int(q, &format!("RewItemCount{i}"), 1),
    );
    REPUTATION.draw(
        ui,
        q,
        d,
        shown,
        |c, q, _, i| {
            let (f, val) = (format!("RewRepFaction{i}"), format!("RewRepValue{i}"));
            c.cell(|ui| fields::id(ui, &f, q, &f, &v.cat.factions, 1));
            c.cell(|ui| fields::number(ui, q, &val, v.range(&val)));
        },
        |_, shown, i| {
            shown.insert(format!("rewrep{i}"));
        },
    );
    ui.add_space(4.0);
    facets::other(ui, "Rewards", v.open_other, q, d, &list, v);
    end_section(ui);
}

const OFFER_EMOTES: Slots = Slots {
    salt: "offer_emotes",
    title: "Emotes when offered",
    help: "Emotes the giver plays while offering the quest, in order.",
    n: 4,
    cols: &["DetailsEmote", "DetailsEmoteDelay"],
    used: 2,
    marks: &[],
    full: "At most 4 emotes",
    columns: &[("Emote", "The emote."), ("After (ms)", "Milliseconds after the one before.")],
    fill: 0,
};
const TURNIN_EMOTES: Slots = Slots {
    salt: "turnin_emotes",
    title: "Emotes when turned in",
    help: "Emotes the ender plays when it's turned in, in order.",
    n: 4,
    cols: &["OfferRewardEmote", "OfferRewardEmoteDelay"],
    used: 2,
    marks: &[],
    full: "At most 4 emotes",
    columns: &[("Emote", "The emote."), ("After (ms)", "Milliseconds after the one before.")],
    fill: 0,
};

/// Emotes, game events, map point and scripts.
fn more(ui: &mut egui::Ui, edit: &mut Record, r: usize, d: &Row, shown: &mut Shown, v: &View) {
    let list: Vec<F> = vec![
        F::new("incomplete", "Emote while not done", "The emote the ender plays when spoken to before the quest is done.", &["IncompleteEmote"], |ui, q, v| {
            fields::choice(ui, "IncompleteEmote", q, "IncompleteEmote", &v.emotes);
        }),
        F::new("complete", "Emote when done", "The emote the ender plays when the quest is turned in.", &["CompleteEmote"], |ui, q, v| {
            fields::choice(ui, "CompleteEmote", q, "CompleteEmote", &v.emotes);
        }),
        F::new(
            "point",
            "Map point",
            "A point of interest for the quest: map id, x and y, and an option; 0 = none.",
            &["PointMapId", "PointX", "PointY", "PointOpt"],
            |ui, q, v| {
                ui.horizontal(|ui| {
                    ui.label("map");
                    fields::number(ui, q, "PointMapId", v.range("PointMapId"));
                    ui.label("x");
                    fields::decimal(ui, q, "PointX");
                    ui.label("y");
                    fields::decimal(ui, q, "PointY");
                    ui.label("option");
                    fields::number(ui, q, "PointOpt", v.range("PointOpt"));
                });
            },
        )
        .rare(),
        F::new("startscript", "Start script", "A quest_start_scripts id run when the quest is taken; 0 = none. Steps are read only here.", &["StartScript"], |ui, q, v| {
            script(ui, q, "StartScript", "quest_start_scripts", v)
        })
        .rare(),
        F::new("endscript", "Complete script", "A quest_end_scripts id run when it's turned in; 0 = none. Steps are read only here.", &["CompleteScript"], |ui, q, v| {
            script(ui, q, "CompleteScript", "quest_end_scripts", v)
        })
        .rare(),
    ];
    heading(ui, "More", None);
    {
        let q = &mut edit.rows_mut(TEMPLATE)[r];
        facets::grid(ui, "More", |ui| facets::rows(ui, q, d, &list, shown, v));
        for slots in [&OFFER_EMOTES, &TURNIN_EMOTES] {
            let (emote, delay) = (slots.cols[0], slots.cols[1]);
            slots.draw(
                ui,
                q,
                d,
                shown,
                |cells, q, _, i| {
                    let (c, dc) = (format!("{emote}{i}"), format!("{delay}{i}"));
                    cells.cell(|ui| fields::choice(ui, &c, q, &c, &v.emotes));
                    cells.cell(|ui| fields::number(ui, q, &dc, v.range(&dc)));
                },
                // Talk, the usual one.
                |q, _, i| set_int(q, &format!("{emote}{i}"), 1),
            );
        }
    }
    let lim = v.lim.limit("game_event_quest", "event");
    rows_box(
        ui,
        edit,
        v,
        "game_event_quest",
        ("Only during game events", "The quest can be taken only while one of these game events runs (holidays, fairs); none = always."),
        &[("Event", "A game_event id."), ("From patch", "The first patch (0–10) the link applies from.")],
        1,
        &[("quest", v.entry as i64), ("event", 0)],
        |c, e, i| {
            c.cell(|ui| ui.push_id(("event", i), |ui| fields::number(ui, e, "event", lim)));
            c.cell(|ui| ui.push_id(("event_patch", i), |ui| fields::number(ui, e, "patch_min", (0, 10))));
        },
    );
    let q = &mut edit.rows_mut(TEMPLATE)[r];
    ui.add_space(4.0);
    facets::other(ui, "More", v.open_other, q, d, &list, v);
    end_section(ui);
}

/// A script id and, read only, how many steps it has (hover for them).
fn script(ui: &mut egui::Ui, q: &mut Row, col: &str, table: &str, v: &View) {
    ui.horizontal(|ui| {
        fields::number(ui, q, col, v.range(col));
        let steps = v
            .scripts
            .iter()
            .find(|(t, _)| t == table)
            .map(|(_, rows)| rows.as_slice())
            .unwrap_or(&[]);
        if !steps.is_empty() {
            let lines: Vec<String> = steps
                .iter()
                .map(|s| {
                    format!(
                        "{} ms: command {} ({})",
                        fields::cell(s, "delay"),
                        fields::cell(s, "command"),
                        fields::cell(s, "comments")
                    )
                })
                .collect();
            ui.label(
                egui::RichText::new(format!("{} steps (read only)", steps.len())).weak(),
            )
            .on_hover_text(lines.join("\n"));
        }
    });
}

/// Every column of the row, for anything the sections don't name.
fn all_columns(ui: &mut egui::Ui, q: &mut Row, v: &View) {
    let cols: Vec<(String, mysql::Value)> = q.clone();
    egui::Grid::new("forge_quest_all")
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
                        fields::line(ui, q, &c, 360.0);
                    }
                    _ if c == "entry" || c == "patch" => {
                        // The key: changing it would make another row.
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
    #[test]
    fn a_starting_item_is_kept_only_when_collected_or_given() {
        let mut q: Row = vec![
            ("ReqItemId1".into(), mysql::Value::Int(0)),
            ("ReqItemId2".into(), mysql::Value::Int(0)),
            ("ReqItemId3".into(), mysql::Value::Int(0)),
            ("ReqItemId4".into(), mysql::Value::Int(0)),
            ("SrcItemId".into(), mysql::Value::Int(0)),
            ("ReqSourceId1".into(), mysql::Value::Int(25819)),
        ];
        assert!(super::takes_starter(&q, 25819), "Carry doesn't keep it");
        set_int(&mut q, "ReqItemId2", 25819);
        assert!(!super::takes_starter(&q, 25819));
        set_int(&mut q, "ReqItemId2", 0);
        set_int(&mut q, "SrcItemId", 25819);
        assert!(!super::takes_starter(&q, 25819));
    }

    use super::*;
    use mysql::Value;

    fn row(cols: &[(&str, i64)]) -> Row {
        cols.iter().map(|(c, v)| (c.to_string(), Value::Int(*v))).collect()
    }

    #[test]
    fn the_summary_says_what_the_quest_is() {
        let q = row(&[
            ("QuestLevel", 10),
            ("MinLevel", 6),
            ("Type", 1),
            ("ReqCreatureOrGOId1", 6),
            ("RewXP", 450),
        ]);
        let (parts, starter) = summary(&q, &Record::default(), &[], &Names::default());
        assert_eq!(
            parts,
            vec![
                ("Level 10 (from 6)".to_string(), Tab::Basics),
                ("no starter".to_string(), Tab::StartEnd),
                ("Elite".to_string(), Tab::Basics),
            ]
        );
        assert_eq!(starter, None);
    }

    #[test]
    fn removing_a_slot_moves_the_later_ones_up() {
        let d = row(&[
            ("ReqItemId1", 0),
            ("ReqItemCount1", 0),
            ("ReqItemId2", 0),
            ("ReqItemCount2", 0),
            ("ReqItemId3", 0),
            ("ReqItemCount3", 0),
            ("ReqItemId4", 0),
            ("ReqItemCount4", 0),
        ]);
        let mut q = row(&[
            ("ReqItemId1", 11),
            ("ReqItemCount1", 1),
            ("ReqItemId2", 22),
            ("ReqItemCount2", 2),
            ("ReqItemId3", 0),
            ("ReqItemCount3", 0),
            ("ReqItemId4", 44),
            ("ReqItemCount4", 4),
        ]);
        let mut shown = Shown::new();
        assert_eq!(COLLECT.used(&q, &d, &shown), vec![1, 2, 4]);
        COLLECT.remove(&mut q, &d, &mut shown, 1);
        assert_eq!(COLLECT.used(&q, &d, &shown), vec![1, 3]);
        assert_eq!(int(&q, "ReqItemId1"), 22);
        assert_eq!(int(&q, "ReqItemCount3"), 4);
        assert_eq!(int(&q, "ReqItemId4"), 0);
        // A mark moves with its slot.
        let mut shown: Shown = ["rewrep3".to_string()].into_iter().collect();
        let mut r = row(&[("RewRepFaction1", 0), ("RewRepValue1", 0)]);
        for i in 2..=5 {
            r.push((format!("RewRepFaction{i}"), Value::Int(0)));
            r.push((format!("RewRepValue{i}"), Value::Int(0)));
        }
        let dr = r.clone();
        assert_eq!(REPUTATION.used(&r, &dr, &shown), vec![3]);
        REPUTATION.remove(&mut r, &dr, &mut shown, 1);
        assert_eq!(REPUTATION.used(&r, &dr, &shown), vec![2]);
    }

    #[test]
    fn every_field_search_entry_names_a_real_tab_once() {
        let mut seen = HashSet::new();
        for (label, tab, rare) in FIELDS {
            assert!(seen.insert(*label), "{label} twice");
            if *tab == Tab::StartEnd || *tab == Tab::Advanced {
                assert!(!rare, "{label}: Start & end and Advanced have no Other");
            }
        }
        for t in Tab::ALL {
            assert!(FIELDS.iter().any(|f| f.1 == *t), "{} has no fields", t.name());
        }
    }
}
