//! Editors › Items…: built on the editor template ([`crate::editor_shell`], as the creature and
//! gameobject editors are): every item on the left (search by id or name, in its quality
//! colour), the selected one on the right with its header (name in its quality colour; quality,
//! kind, slot and level), tabs (Basics · Who can use it · Stats · Spells · Contents · More ·
//! Comes from · Advanced) and "Find a field".
//!
//! The pane edits a copy of the item's record ([`crate::items`]); Save writes the differences,
//! and its lists edited in place (what opening it gives, what disenchanting it gives:
//! [`crate::creature_drops::loot_box`]), to the sandbox as one history entry. Every field shows,
//! the rarely used ones under a collapsed "Other"; the damage ranges, stats and spells are list
//! boxes of their fixed slots. Leaving with unsaved changes asks first. "Where it comes from"
//! (loot, vendors, quests) is read only.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::catalog::{Catalogs, Lookup};
use crate::copy::copy_icon;
use crate::db::Db;
use crate::editor_shell::{self as shell, Tabs};
use crate::facets::{self, Facet, Shown};
use crate::fields;
use crate::history::Row;
use crate::item_types as it;
use crate::items::{ItemRecord, ItemSummary, LOCALES as LOCALE_TABLE, TEMPLATE};
use crate::list_editor::Owner;
use crate::lists::{self, ListKind};
use crate::quest_editor::{end_section, heading, Slots, LOCALES};
use crate::record::{self, int, set_int, Record};

pub struct ItemEditorPlugin;

impl Plugin for ItemEditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ItemEditor>();
    }
}

const WARN: egui::Color32 = egui::Color32::from_rgb(240, 200, 90);
const RED: egui::Color32 = egui::Color32::from_rgb(240, 120, 100);

/// The item editor's state.
#[derive(Resource, Default)]
pub struct ItemEditor {
    pub open: bool,
    /// Open with this item (from the list editor's "Used by", another editor's ✏).
    pub open_request: Option<u32>,
    /// The list's search ([`crate::editor_shell::record_list`]).
    search: shell::ListSearch,
    /// The tab shown, "Find a field", and a rare field found (open the tab's Other).
    tab: Tab,
    find: String,
    open_other: bool,
    /// Its contents and disenchant table, edited in place and saved with it.
    inline: crate::creature_drops::Inline,
    /// [`Db::history_gen`] when the record was last read: an undo or redo re-reads it.
    gen: u64,
    selected: Option<u32>,
    loaded: Option<ItemRecord>,
    edit: Option<Record>,
    /// The `item_template` row being edited.
    row: usize,
    ask: Option<Leave>,
    after_save: Option<Leave>,
    /// The delete prompt: checking, then its plan.
    deleting: Option<shell::Deleting>,
    /// Closed to make way for another window: [`crate::windows`] opens it.
    pub then_open: Option<crate::windows::Win>,
    asked: bool,
    locale: usize,
    shown: Shown,
    names: ItemNames,
    wizard: crate::item_wizard::Wizard,
    /// Its lock, edited in place under Contents › Lock ([`crate::lock_edit`]).
    lock: crate::lock_edit::LockEdit,
}

/// The item editor's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum Tab {
    #[default]
    Basics,
    /// Weapon, defence and stat bonuses.
    Stats,
    Spells,
    /// What opening it and disenchanting it give, its lock.
    Contents,
    More,
    /// Where it comes from (read only).
    Sources,
    /// Every column.
    Advanced,
}

impl Tabs for Tab {
    const ALL: &'static [Tab] = &[
        Tab::Basics,
        Tab::Stats,
        Tab::Spells,
        Tab::Contents,
        Tab::More,
        Tab::Sources,
        Tab::Advanced,
    ];

    fn name(self) -> &'static str {
        match self {
            Tab::Basics => "General",
            Tab::Stats => "Stats",
            Tab::Spells => "Spells",
            Tab::Contents => "Contents",
            Tab::More => "More",
            Tab::Sources => "Comes from",
            Tab::Advanced => "Advanced",
        }
    }
}

/// Every field, for "Find a field" (the weapon's are added for weapons, [`find_fields`]).
const FIELDS: &[shell::Field<Tab>] = &[
    ("Name", Tab::Basics, false),
    ("Quality", Tab::Basics, false),
    ("Kind", Tab::Basics, false),
    ("Worn in", Tab::Basics, false),
    ("Model", Tab::Basics, false),
    ("Item level", Tab::Basics, false),
    ("Required level", Tab::Basics, false),
    ("Buy price", Tab::Basics, false),
    ("Sell price", Tab::Basics, false),
    ("Binds", Tab::Basics, false),
    ("Stacks to", Tab::Basics, false),
    ("Description", Tab::Basics, false),
    ("Flags", Tab::Basics, false),
    ("Sold in lots of", Tab::Basics, true),
    ("Unique", Tab::Basics, true),
    ("Lasts", Tab::Basics, true),
    ("Server flags", Tab::Basics, true),
    ("Equipment sound", Tab::Basics, false),
    ("Translations", Tab::Basics, false),
    ("Who can use it (class, race, skill, spell, reputation, PvP rank, zone, map)", Tab::Basics, false),
    ("Armor", Tab::Stats, false),
    ("Block", Tab::Stats, false),
    ("Holy resistance", Tab::Stats, true),
    ("Fire resistance", Tab::Stats, true),
    ("Nature resistance", Tab::Stats, true),
    ("Frost resistance", Tab::Stats, true),
    ("Shadow resistance", Tab::Stats, true),
    ("Arcane resistance", Tab::Stats, true),
    ("Stat bonuses", Tab::Stats, false),
    ("Spells", Tab::Spells, false),
    ("Uses", Tab::Spells, false),
    ("Cooldown", Tab::Spells, false),
    ("Shares a cooldown with", Tab::Spells, false),
    ("Lock", Tab::Contents, false),
    ("Money inside", Tab::Contents, false),
    ("Opens into", Tab::Contents, false),
    ("Disenchants into", Tab::Contents, false),
    ("Starts quest", Tab::More, false),
    ("Set", Tab::More, false),
    ("Durability", Tab::More, false),
    ("Bag slots", Tab::More, false),
    ("Text", Tab::More, false),
    ("Pet food", Tab::More, false),
    ("Random suffix", Tab::More, true),
    ("Where it comes from", Tab::Sources, false),
    ("Every column", Tab::Advanced, false),
];

/// The weapon's fields (Stats, shown for weapons, ammo and anything with damage).
const WEAPON_FIELDS: &[shell::Field<Tab>] = &[
    ("Speed", Tab::Stats, false),
    ("Damage", Tab::Stats, false),
    ("Fires", Tab::Stats, false),
    ("Carried", Tab::Stats, false),
    ("Range bonus", Tab::Stats, true),
];

/// "Find a field" for an item: every field, and the weapon's when it is one.
fn find_fields(weapon: bool) -> Vec<shell::Field<Tab>> {
    let mut out = FIELDS.to_vec();
    if weapon {
        out.extend_from_slice(WEAPON_FIELDS);
    }
    out
}

/// It's a weapon (or ammo), or has damage: Stats shows the Weapon section.
fn is_weapon(q: &Row, d: &Row) -> bool {
    matches!(int(q, "class"), 2 | 6) || !DAMAGE.used(q, d, &Shown::default()).is_empty()
}

/// The lists edited in place and the column naming each (the contents are its own, by entry).
fn item_kinds() -> Vec<(&'static ListKind, &'static str)> {
    vec![(&lists::ITEM_LOOT, lists::BY_ENTRY), (&lists::DISENCHANT, "disenchant_id")]
}

/// Names from the database and the client, rebuilt when they change.
#[derive(Default)]
pub struct ItemNames {
    pub quests: Lookup,
    pub creatures: Lookup,
    pub items: Lookup,
    /// Every lock in Lock.dbc as what opens it, for the lock field's search.
    pub locks: Lookup,
    /// `item_display_info` id → its icon and an item using it: "INV_Sword_04 · Short Sword".
    pub displays: Lookup,
    /// Cooldown groups (`spellcategory`) items use, each with its items (entry, name) by entry.
    pub groups: Vec<(u32, Vec<(u32, String)>)>,
    built: (usize, usize, usize, usize, u64),
}

/// Ways of leaving the item being edited; with unsaved changes each asks first.
#[derive(Clone, Copy)]
enum Leave {
    Close,
    Switch(u32),
    Open(crate::windows::Win),
    /// Open a quest in the quest editor.
    Quest(u32),
    /// Open a creature (a dropper, a vendor) in the creature editor.
    Creature(u32),
    /// Open a gameobject (a chest with it) in the gameobject editor.
    Object(u32),
}

impl ItemEditor {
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
            let label = format!("Edit item {} ({})", self.name(), l.entry);
            let lists = self.inline.saves(l.entry, self.row);
            let lock = self.lock.save(TEMPLATE, self.row, "lock_id");
            db.save_item(l.clone(), e.clone(), lists, lock, label);
        }
    }

    fn leave(&mut self, how: Leave, db: &mut Db, others: &mut Others) {
        if self.dirty() {
            self.ask = Some(how);
        } else {
            self.go(how, db, others);
        }
    }

    /// Close to make way for another window, asking first when there are unsaved changes.
    pub fn leave_for(&mut self, w: crate::windows::Win) {
        if self.dirty() {
            self.ask = Some(Leave::Open(w));
        } else {
            self.close();
            self.then_open = Some(w);
        }
    }

    fn go(&mut self, how: Leave, db: &mut Db, others: &mut Others) {
        match how {
            Leave::Close => self.close(),
            Leave::Switch(entry) => self.open_item(db, entry),
            Leave::Open(w) => {
                self.close();
                self.then_open = Some(w);
            }
            Leave::Quest(q) => {
                self.close();
                others.quests.open = true;
                others.quests.open_request = Some(q);
            }
            Leave::Creature(e) => {
                self.close();
                others.creatures.open_request = Some(e);
            }
            Leave::Object(e) => {
                self.close();
                others.gos.open_request = Some(e);
            }
        }
    }

    fn close(&mut self) {
        self.wizard.close();
        self.open = false;
        self.ask = None;
        self.after_save = None;
        self.deleting = None;
    }

    fn dirty(&self) -> bool {
        match (&self.loaded, &self.edit) {
            (Some(l), Some(e)) => {
                l.record.parts != e.parts || self.inline.dirty(l.entry) || self.lock.dirty()
            }
            _ => false,
        }
    }

    /// Why the edits can't be saved yet.
    fn blocker(&self) -> Option<String> {
        let e = self.edit.as_ref()?;
        save_blocker(e, self.row).or_else(|| {
            let entry = self.loaded.as_ref()?.entry;
            self.inline.blocker(entry).or_else(|| self.lock.blocker(("item", entry)))
        })
    }

    fn open_item(&mut self, db: &mut Db, entry: u32) {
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
        db.load_item(entry);
    }
}

/// The other editors an item can lead to.
struct Others<'a> {
    quests: &'a mut crate::quest_editor::QuestEditor,
    creatures: &'a mut crate::creature_editor::CreatureEditor,
    gos: &'a mut crate::go_editor::GoEditor,
}

fn ptr<T>(a: &Arc<T>) -> usize {
    Arc::as_ptr(a) as *const u8 as usize
}

fn rebuild_names(names: &mut ItemNames, db: &Db, cat: &Catalogs) {
    let key = (
        ptr(&db.item_list),
        ptr(&db.quests),
        ptr(&db.creatures),
        ptr(&db.item_displays),
        db.lock_gen,
    );
    if names.built == key {
        return;
    }
    names.built = key;
    names.quests = Lookup::new(db.quests.iter().map(|q| (q.entry, q.title.clone())).collect());
    names.creatures =
        Lookup::new(db.creatures.iter().map(|c| (c.entry, c.name.clone())).collect());
    names.items = Lookup::new(db.item_list.iter().map(|i| (i.entry, i.name.clone())).collect());
    names.locks = Lookup::new(
        cat.locks
            .keys()
            .filter_map(|&id| Some((id, cat.lock_text(id, &names.items)?)))
            .collect(),
    );
    let mut groups: HashMap<u32, Vec<(u32, String)>> = HashMap::new();
    for i in db.item_list.iter() {
        for &c in &i.categories {
            let g = groups.entry(c).or_default();
            if g.last().map(|l| l.0) != Some(i.entry) {
                g.push((i.entry, i.name.clone()));
            }
        }
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|g| g.0);
    names.groups = groups;
    // A display reads as its icon and an item that uses it.
    let mut user: HashMap<u32, &str> = HashMap::new();
    for i in db.item_list.iter() {
        user.entry(i.display).or_insert(&i.name);
    }
    names.displays = Lookup::new(
        db.item_displays
            .iter()
            .map(|(id, icon)| {
                let name = match user.get(id) {
                    Some(u) if !u.is_empty() => format!("{icon} · {u}"),
                    _ => icon.clone(),
                };
                (*id, name)
            })
            .collect(),
    );
}

/// The window.
#[allow(clippy::too_many_arguments)]
pub fn item_window(
    mut contexts: EguiContexts,
    mut ed: ResMut<ItemEditor>,
    mut db: ResMut<Db>,
    catalogs: Res<Catalogs>,
    mut sounds: ResMut<crate::sound::Sounds>,
    (mut quests, mut creatures, mut gos): (
        ResMut<crate::quest_editor::QuestEditor>,
        ResMut<crate::creature_editor::CreatureEditor>,
        ResMut<crate::go_editor::GoEditor>,
    ),
) -> Result {
    // An item another editor asked for (it closed itself).
    if let Some(entry) = quests
        .item_wanted
        .take()
        .or_else(|| gos.item_wanted.take())
        .or_else(|| creatures.item_wanted.take())
    {
        ed.open_request = Some(entry);
    }
    if let Some(entry) = ed.open_request.take() {
        ed.open = true;
        ed.open_item(&mut db, entry);
    }
    if !ed.open {
        return Ok(());
    }
    // The history moved (undo, redo, another save): show what the sandbox has now, unless
    // there are unsaved edits (Revert reads it again).
    if shell::history_moved(db.history_gen, &mut ed.gen) {
        if let (Some(entry), true) = (ed.selected, ed.loaded.is_some() && !ed.dirty()) {
            db.load_item(entry);
        }
    }
    let ed = &mut *ed;
    let mut others = Others {
        quests: &mut quests,
        creatures: &mut creatures,
        gos: &mut gos,
    };
    if !ed.asked && db.is_connected() {
        db.load_item_catalog();
        // Quest names come with the quest catalog, creature names with the creature catalog.
        if db.quests.is_empty() {
            db.load_quest_catalog();
        }
        if db.creatures.is_empty() {
            db.load_creature_catalog();
        }
        ed.asked = true;
    }
    // A delete done: it's gone from the editor; a shared disenchant table it kept is named.
    if let Some(done) = db.item_deleted.take() {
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
            Err(e) => db.notices.push(format!("Couldn't delete the item: {e}")),
        }
    }
    if let Some(answer) = db.item.take() {
        let saved = db.item_saved.take();
        let after = if saved.is_some() { ed.after_save.take() } else { None };
        match answer {
            _ if saved == Some(false) => {}
            Ok(i) if Some(i.entry) == ed.selected => {
                let keep_row = ed.loaded.as_ref().is_some_and(|l| l.entry == i.entry)
                    && ed.row < i.record.rows(TEMPLATE).len();
                if !keep_row {
                    ed.row = i.effective().unwrap_or(0);
                    ed.shown.clear();
                }
                if !keep_row || saved == Some(true) {
                    // Saved (or another item): its lists are read again.
                    ed.inline.clear();
                }
                ed.edit = Some(i.record.clone());
                ed.loaded = Some(*i);
                ed.lock.reset();
            }
            Ok(_) => {}
            Err(e) => db.notices.push(format!("Item: {e}")),
        }
        if let (Some(how), Some(true)) = (after, saved) {
            if !ed.dirty() {
                ed.go(how, &mut db, &mut others);
            }
        }
    }
    if !ed.open {
        return Ok(());
    }
    {
        let row = ed.edit.as_ref().and_then(|e| e.rows(TEMPLATE).get(ed.row));
        ed.inline.sync(&mut db, row, Owner::Item, &item_kinds());
    }
    rebuild_names(&mut ed.names, &db, &catalogs);

    let ctx = contexts.ctx_mut()?.clone();
    let busy = shell::busy(db.item_busy, db.reads.item > 0, "the item").or_else(|| {
        (db.is_connected() && ed.inline.waiting()).then(|| "Reading its lists…".to_string())
    });
    let open = shell::window(
        &ctx,
        "forge_item_editor",
        "Item editor",
        LIST_WIDTH,
        busy.as_deref(),
        |left, right| {
            list(left, ed, &mut db, &mut others);
            if detail(right, ed, &mut db, &catalogs, &mut others, &mut sounds) {
                ed.wizard.start(&mut db, ed.loaded.as_ref());
            }
        },
    );
    if let Some(entry) = crate::item_wizard::window(&ctx, &mut ed.wizard, &ed.names, &mut db) {
        ed.open_item(&mut db, entry);
    }
    if !open && ed.ask.is_none() && ed.deleting.is_none() {
        ed.leave(Leave::Close, &mut db, &mut others);
    }
    leave_prompt(&ctx, ed, &mut db, &mut others);
    delete_prompt(&ctx, ed, &mut db, &catalogs);
    Ok(())
}

/// Leaving with unsaved changes: save, keep editing, or revert.
fn leave_prompt(ctx: &egui::Context, ed: &mut ItemEditor, db: &mut Db, others: &mut Others) {
    let Some(how) = ed.ask else { return };
    let verb = match how {
        Leave::Switch(_) => "switch",
        _ => "close",
    };
    let ok = shell::save_ok(db.sandbox_ready(), ed.blocker(), db.item_busy);
    match shell::unsaved_prompt(ctx, "forge_item_unsaved", "This item", verb, ok) {
        Some(shell::Unsaved::Save) => {
            ed.save(db);
            ed.after_save = Some(how);
            ed.ask = None;
        }
        Some(shell::Unsaved::Keep) => ed.ask = None,
        Some(shell::Unsaved::Revert) => {
            ed.ask = None;
            ed.revert();
            ed.go(how, db, others);
        }
        None => {}
    }
}

/// "Delete <Name>?" ([`shell::delete_prompt`]), once the plan has come; the locks it's the
/// key of (Lock.dbc, which only the editor reads) are added to its blockers.
fn delete_prompt(ctx: &egui::Context, ed: &mut ItemEditor, db: &mut Db, cat: &Catalogs) {
    if let (Some(shell::Deleting::Checking(entry)), Some(answer)) = (&ed.deleting, db.item_delete_plan.take()) {
        let entry = *entry;
        ed.deleting = match answer {
            Ok(mut p) if p.entry == entry => {
                p.blockers.extend(crate::item_delete::lock_blockers(cat, entry));
                Some(shell::Deleting::Plan(p))
            }
            Ok(_) => None,
            Err(e) => {
                db.notices.push(format!("Can't delete item {entry}: {e}"));
                None
            }
        };
    }
    let Some(state) = &ed.deleting else { return };
    match shell::delete_prompt(ctx, "forge_item_delete", "item", state, db.item_busy) {
        Some(shell::DeleteAnswer::Delete(with_lists)) => {
            if let shell::Deleting::Plan(p) = state {
                db.delete_item(p.entry, with_lists);
            }
            ed.deleting = None;
        }
        Some(shell::DeleteAnswer::Cancel) => ed.deleting = None,
        None => {}
    }
}

/// Why the edits can't be saved yet.
fn save_blocker(edit: &Record, row: usize) -> Option<String> {
    let r = edit.rows(TEMPLATE).get(row)?;
    if record::text(r, "name").trim().is_empty() {
        return Some("It needs a name".into());
    }
    if int(r, "display_id") == 0 {
        return Some("It needs a model (a display under Basics)".into());
    }
    for k in 1..=DAMAGE.n {
        if record::float(r, &format!("dmg_min{k}")) > record::float(r, &format!("dmg_max{k}")) {
            return Some(format!("Damage {k}: the least is more than the most"));
        }
    }
    None
}

const LIST_WIDTH: f32 = 300.0;

fn list(ui: &mut egui::Ui, ed: &mut ItemEditor, db: &mut Db, others: &mut Others) {
    let items: Arc<Vec<ItemSummary>> = db.item_list.clone();
    let pick = shell::record_list(
        ui,
        "items",
        "Search: id or name",
        "items",
        &mut ed.search,
        &items,
        db.is_connected(),
        ed.selected,
        |s| s.entry,
        |s, q| s.name_lc.contains(q),
        |s| {
            let kind = it::kind_name(s.class, s.subclass);
            shell::ListRow {
                text: if s.name.is_empty() { "(unnamed)".to_string() } else { s.name.clone() },
                color: Some(it::quality_color(s.quality)),
                more: Some(if s.slot == 0 { kind } else { format!("{kind} · {}", it::slot_name(s.slot)) }),
            }
        },
    );
    if let Some(e) = pick {
        if ed.dirty() && ed.selected != Some(e) {
            ed.leave(Leave::Switch(e), db, others);
        } else {
            ed.open_item(db, e);
        }
    }
}

/// What the sections read besides the rows they edit.
pub(crate) struct View<'a> {
    lim: &'a Record,
    names: &'a ItemNames,
    cat: &'a Catalogs,
    /// One-line text boxes' width: the value column.
    text_w: Cell<f32>,
    entry: u32,
    /// Its name (as edited).
    name: String,
    /// An Open / ✏ asked for (another editor, or another item).
    leave: Cell<Option<Leave>>,
    /// An item a loot row's ✏ asked to open.
    item: Cell<Option<u32>>,
    /// Its lock as edited (Contents › Lock's box).
    lock: std::cell::RefCell<&'a mut crate::lock_edit::LockEdit>,
    pages: &'a [String],
    /// "Find a field" asked for a rare field: open the tab's "Other".
    open_other: bool,
    /// The list indexes the Contents tab needs (Same as …, shared drop lists), once read.
    indexes: HashMap<&'static str, Arc<Vec<lists::ListSummary>>>,
    /// The names forge gives shared lists.
    list_names: Arc<HashMap<(String, u32), String>>,
    /// Blizzard's usual loot chances (Suggest), once read.
    loot_stats: Option<Arc<crate::loot_suggest::LootStats>>,
    /// What materials sound like (Sound's ▶), once the client's tables are read.
    sounds: Option<Arc<crate::sound::ItemSounds>>,
    /// A sound ▶ asked for (its files).
    play: std::cell::RefCell<Option<Vec<String>>>,
}

impl View<'_> {
    fn range(&self, column: &str) -> (i64, i64) {
        self.lim.limit(TEMPLATE, column)
    }

    /// What the loot boxes need from this editor.
    fn host(&self) -> crate::creature_drops::Host<'_> {
        crate::creature_drops::Host {
            owner: Owner::Item,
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

/// A kind in a few words: the subclass when the class has several ("Plate", "Sword (two-hand)"),
/// else the class ("Quest").
fn kind_short(class: i64, subclass: i64) -> String {
    let subs = it::subclasses(class);
    match subs.iter().find(|x| x.0 == subclass) {
        Some((_, n)) if subs.len() > 1 => n.to_string(),
        _ => it::class_name(class),
    }
}

/// The header's summary (identity only, Jacob's rule): quality and kind, where it's worn, the
/// level needed to use it (else its item level).
fn summary(q: &Row) -> Vec<(String, Tab)> {
    let quality = it::QUALITIES.iter().find(|x| x.0 == int(q, "quality")).map_or("?", |x| x.1);
    let mut out = vec![(format!("{quality} {}", kind_short(int(q, "class"), int(q, "subclass")).to_lowercase()), Tab::Basics)];
    let slot = int(q, "inventory_type");
    if slot != 0 {
        out.push((it::slot_name(slot), Tab::Basics));
    }
    let need = int(q, "required_level");
    if need > 0 {
        out.push((format!("Level {need}"), Tab::Basics));
    } else if int(q, "item_level") > 0 {
        out.push((format!("Item level {}", int(q, "item_level")), Tab::Basics));
    }
    out
}

/// The right side; returns whether "New item" was clicked.
fn detail(
    ui: &mut egui::Ui,
    ed: &mut ItemEditor,
    db: &mut Db,
    cat: &Catalogs,
    others: &mut Others,
    sounds: &mut crate::sound::Sounds,
) -> bool {
    // The lock box's lock: the one its lock field names now.
    let lock_id = ed.edit.as_ref().and_then(|e| e.rows(TEMPLATE).get(ed.row)).map_or(0, |r| int(r, "lock_id"));
    ed.lock.prepare(db, lock_id.max(0) as u32);
    let dirty = ed.dirty();
    let ready = db.sandbox_ready();
    let blocker = ed.blocker();
    // Line 1: what's open (in its quality colour), Revert │ Save │ ✚ New item.
    let out = {
        let ItemEditor { loaded, edit, row, selected, .. } = &mut *ed;
        let rows = edit.as_ref().map(|e| e.rows(TEMPLATE)).unwrap_or(&[]);
        let current = edit.as_ref().and_then(|e| e.rows(TEMPLATE).get(*row));
        let name = match (loaded.as_ref(), current) {
            (Some(_), Some(r)) => Some(record::text(r, "name")),
            (Some(_), None) => Some(String::new()),
            _ => None,
        };
        shell::header(
            ui,
            shell::Header {
                noun: "item",
                name,
                color: current.map(|r| it::quality_color(int(r, "quality"))),
                entry: loaded.as_ref().map_or(0, |l| l.entry),
                rows,
                row,
                effective: loaded.as_ref().and_then(|l| l.effective()),
                selected: selected.is_some(),
                dirty,
                ready,
                busy: db.item_busy,
                blocker,
                new_hover: "Make an item step by step (starting from the one open)",
            },
        )
    };
    let new_item = out.new;
    if out.save {
        ed.save(db);
    }
    if out.revert {
        ed.revert();
    }
    // Line 2: delete it.
    if let Some(entry) = ed.loaded.as_ref().map(|l| l.entry) {
        let mut delete = false;
        ui.horizontal(|ui| {
            delete = shell::small_action(
                ui,
                "🗑 Delete item",
                ready && !dirty,
                "Delete this item (asks first, and says what goes and what stays)",
                if !ready { crate::editing::NEEDS_SANDBOX } else { "Save or revert your changes first" },
            );
        });
        if delete {
            db.plan_item_delete(entry);
            ed.deleting = Some(shell::Deleting::Checking(entry));
        }
    }
    // The summary line (each part opens its tab), the tabs and "Find a field".
    let defaults = ed
        .loaded
        .as_ref()
        .and_then(|l| l.record.defaults.get(TEMPLATE).cloned())
        .unwrap_or_default();
    let is_a_weapon = match ed.edit.as_ref().and_then(|e| e.rows(TEMPLATE).get(ed.row)) {
        Some(q) => {
            if let Some(t) = shell::summary(ui, &summary(q), &mut |_, _| {}) {
                ed.tab = t;
            }
            is_weapon(q, &defaults)
        }
        None => false,
    };
    shell::tabs(ui, &mut ed.tab, &mut ed.find, &find_fields(is_a_weapon), &mut ed.open_other);
    let tab = ed.tab;
    let open_other = std::mem::take(&mut ed.open_other);
    let contents = tab == Tab::Contents;
    let indexes = if contents {
        crate::creature_drops::indexes(db, &[lists::DISENCHANT.key, lists::REFERENCE.key])
    } else {
        HashMap::new()
    };
    let list_names = db.list_names();
    let loot_stats = if contents { db.loot_stats() } else { None };
    let name = ed.name();
    let ItemEditor {
        loaded,
        edit,
        row,
        names,
        locale,
        shown,
        inline,
        lock,
        ..
    } = ed;
    let (Some(loaded), Some(edit)) = (loaded.as_ref(), edit.as_mut()) else {
        return new_item;
    };
    let view = View {
        lim: &loaded.record,
        names,
        cat,
        text_w: Cell::new(300.0),
        entry: loaded.entry,
        name,
        leave: Cell::new(None),
        item: Cell::new(None),
        pages: &loaded.pages,
        open_other,
        indexes,
        list_names,
        loot_stats,
        lock: std::cell::RefCell::new(lock),
        sounds: sounds.items.clone(),
        play: std::cell::RefCell::new(None),
    };
    // The header above stays put; the tab's sections scroll (up and down only).
    facets::every(|| {
        {
        let out = fields::scroll()
            .id_salt(("forge_item_detail", tab.name()))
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
                        who_can_use(ui, &mut edit.rows_mut(TEMPLATE)[r], shown, &view);
                        translations(ui, edit, loaded, locale);
                    }
                    Tab::Stats => {
                        let q = &mut edit.rows_mut(TEMPLATE)[r];
                        if is_weapon(q, d) {
                            weapon(ui, q, d, shown, &view);
                        }
                        defence(ui, q, d, shown, &view);
                        stats(ui, q, d, shown, &view);
                    }
                    Tab::Spells => spells(ui, &mut edit.rows_mut(TEMPLATE)[r], d, shown, &view),
                    Tab::Contents => contents_tab(ui, &mut edit.rows_mut(TEMPLATE)[r], &view, inline),
                    Tab::More => more(ui, &mut edit.rows_mut(TEMPLATE)[r], d, shown, &view),
                    Tab::Sources => sources(ui, loaded, &view),
                    Tab::Advanced => {
                        heading(ui, "Every column", Some("The item_template row as it is stored"));
                        all_columns(ui, &mut edit.rows_mut(TEMPLATE)[r], &view);
                    }
                }
            });
        crate::table::guard(ui, &out, &format!("Item editor › {}", tab.name()));
        out.inner
    };
    });
    let how = view.leave.get().or_else(|| view.item.get().map(Leave::Switch));
    if let Some(files) = view.play.take() {
        sounds.play(&files);
    }
    drop(view);
    if let Some(how) = how {
        ed.leave(how, db, others);
    }
    new_item
}

fn opts(list: &[(i64, &str)]) -> Vec<(i64, String)> {
    list.iter().map(|(n, s)| (*n, s.to_string())).collect()
}

type F<'a> = Facet<View<'a>>;

fn price(ui: &mut egui::Ui, q: &mut Row, col: &str, v: &View) {
    fields::money(ui, q, col, v.range(col));
}

fn basics(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    let list: Vec<F> = vec![
        F::new("name", "Name", "What players see in bags, tooltips, chat links and loot windows. It shows in the colour of its quality.", &["name"], |ui, q, v| {
            fields::line(ui, q, "name", v.text_w.get());
        }),
        F::new("quality", "Quality", "Poor (grey), Common (white), Uncommon (green), Rare (blue), Epic (purple), Legendary (orange) or Artifact. It colours the name, sets the group loot threshold it rolls under, and decides what disenchanting gives (only Uncommon and better can be disenchanted).", &["quality"], |ui, q, _| {
            let now = int(q, "quality");
            egui::ComboBox::from_id_salt("item_quality")
                .selected_text(
                    egui::RichText::new(it::QUALITIES.iter().find(|x| x.0 == now).map_or("?", |x| x.1))
                        .color(it::quality_color(now)),
                )
                .show_ui(ui, |ui| {
                    for (n, name, _) in it::QUALITIES {
                        let text = egui::RichText::new(*name).color(it::quality_color(*n));
                        if ui.selectable_label(*n == now, text).clicked() {
                            set_int(q, "quality", *n);
                        }
                    }
                });
        }),
        F::new("kind", "Kind", "Its class and subclass (Weapon › Sword, Armor › Plate, Consumable › Potion …). The game uses it for the tooltip's type line, for which weapon and armour skills a player needs to use it, and for the auction house's categories.", &["class", "subclass"], |ui, q, _| {
            kind_choice(ui, "item_kind", q);
        }),
        F::new("slot", "Worn in", "Where it's worn or held (Head, Chest, One-hand, Two-hand, Ranged, Bag …). \"Non-equippable\" for anything that isn't worn. One-hand, Main hand and Off hand also decide which hands a weapon can go in.", &["inventory_type"], |ui, q, _| {
            fields::choice(ui, "item_slot", q, "inventory_type", &opts(it::SLOTS));
        }),
        F::new("display", "Model", "Its look: the icon in bags and, for things that are worn or held, the model on the character (an ItemDisplayInfo.dbc id). The name after the box is the icon file and the first item using the same look.", &["display_id"], |ui, q, v| {
            fields::id(ui, "item_display", q, "display_id", &v.names.displays, 1);
        }),
        F::new("level", "Item level", "How powerful it is, used by the server for disenchanting results and random suffix stats, and by forge's damage Suggest. The 1.12 tooltip doesn't show it.", &["item_level"], |ui, q, v| {
            fields::number(ui, q, "item_level", v.range("item_level"));
        }),
        F::new("req_level", "Required level", "The level a player needs to equip or use it. 0 = any level.", &["required_level"], |ui, q, v| {
            fields::number(ui, q, "required_level", v.range("required_level"));
        }),
        F::new("buy", "Buy price", "What a vendor charges for it (for a whole lot when \"Sold in lots of\" is more than 1). Friendly reputation and better lower it, as in the game.", &["buy_price"], |ui, q, v| price(ui, q, "buy_price", v)),
        F::new("sell", "Sell price", "What a vendor pays a player for it. 0 = vendors won't buy it.", &["sell_price"], |ui, q, v| price(ui, q, "sell_price", v)),
        F::new("bonding", "Binds", "When it becomes soulbound (can't be traded): when picked up, when equipped, when used, or as a quest item. Quest items are also soulbound.", &["bonding"], |ui, q, _| {
            fields::choice(ui, "item_bonding", q, "bonding", &opts(it::BONDING));
        }),
        F::new("stack", "Stacks to", "How many fit in one bag slot. 1 = each takes its own slot.", &["stackable"], |ui, q, v| {
            fields::number(ui, q, "stackable", v.range("stackable"));
        }),
        F::new("desc", "Description", "The yellow line in quotes at the bottom of its tooltip. Empty = none.", &["description"], |ui, q, v| {
            fields::line(ui, q, "description", v.text_w.get());
        }),
        F::new("flags", "Flags", it::FLAG_HELP, &["flags"], |ui, q, _| {
            ui.vertical(|ui| {
                fields::tags(ui, "item_flags", q, it::FLAGS, &[]);
            });
        }),
        F::new("material", "Equipment sound", "The sounds it makes while equipped, picked by what it's made of: a weapon's or shield's sound when drawn and put away (metal or wood), whether its hits ring as metal, and, for chest armor, the rustle of walking in it (chain, plate and leather; cloth is silent). ▶ plays it. Only equipped items make these sounds: for an item that isn't worn (Worn in: Not equipped) it's greyed out. Picking it up and putting it down sound by its model, not this.", &["material"], |ui, q, v| {
            ui.horizontal(|ui| {
                let worn = int(q, "inventory_type") != 0;
                ui.add_enabled_ui(worn, |ui| {
                    fields::choice(ui, "item_material", q, "material", &opts(it::MATERIALS));
                });
                let heard = v
                    .sounds
                    .as_ref()
                    .and_then(|t| t.of(int(q, "class"), int(q, "subclass"), int(q, "material")));
                let why = if !worn {
                    "It isn't equipped, so it makes no equipment sound"
                } else if v.sounds.is_none() {
                    "The client's sound tables aren't read yet"
                } else {
                    "This material makes no sound on this kind of item"
                };
                let hover = heard.as_ref().map_or(String::new(), |(_, when)| format!("Play the sound it makes {when}"));
                if ui
                    .add_enabled(worn && heard.is_some(), egui::Button::new("▶"))
                    .on_hover_text(hover)
                    .on_disabled_hover_text(why)
                    .clicked()
                {
                    if let Some((files, _)) = heard {
                        *v.play.borrow_mut() = Some(files);
                    }
                }
            });
        }),
        F::new("buy_count", "Sold in lots of", "How many a vendor hands over per purchase (arrows come 200 at a time). The buy price is for the whole lot.", &["buy_count"], |ui, q, v| {
            fields::number(ui, q, "buy_count", v.range("buy_count"));
        })
        .rare(),
        F::new("unique", "Unique", "How many of it one character may carry at once. 0 = no limit; 1 = the tooltip says \"Unique\"; more = \"Unique (N)\". Looting, buying or a quest reward fails once a player has that many.", &["max_count"], |ui, q, v| {
            ui.horizontal(|ui| {
                fields::number(ui, q, "max_count", v.range("max_count"));
                let says = match int(q, "max_count") {
                    n if n <= 0 => "no limit".to_string(),
                    1 => "\"Unique\"".to_string(),
                    n => format!("\"Unique ({n})\""),
                };
                ui.label(egui::RichText::new(says).weak());
            });
        })
        .rare(),
        F::new("duration", "Lasts", "Seconds until it vanishes from the player's bags. 0 = it lasts for ever.", &["duration"], |ui, q, v| {
            ui.horizontal(|ui| {
                fields::number(ui, q, "duration", v.range("duration"));
                ui.label("s");
            });
        })
        .rare(),
        F::new("extra", "Server flags", "Flags only the server reads. Mail stationery: it can be used as a letter's background. Drops whatever the quest status: a quest drop that drops even for players not on the quest. Not obtainable: kept out of loot and vendors (a test or removed item).", &["extra_flags"], |ui, q, _| {
            fields::tags(ui, "item_extra_flags", q, it::EXTRA_FLAGS, &[]);
        })
        .rare(),
    ];
    shell::facet_section(ui, "General", None, v.open_other, q, d, shown, v, &list);
}

/// The class and subclass dropdowns; a new class takes its first subclass.
pub(crate) fn kind_choice(ui: &mut egui::Ui, salt: &str, q: &mut Row) {
    ui.horizontal(|ui| {
        let c = int(q, "class");
        egui::ComboBox::from_id_salt((salt, "class"))
            .selected_text(it::class_name(c))
            .height(400.0)
            .show_ui(ui, |ui| {
                for (n, name, subs) in it::CLASSES {
                    if ui.selectable_label(*n == c, *name).clicked() && *n != c {
                        set_int(q, "class", *n);
                        set_int(q, "subclass", subs.first().map_or(0, |s| s.0));
                    }
                }
            });
        let subs = it::subclasses(int(q, "class"));
        if subs.len() > 1 {
            fields::choice(ui, &format!("{salt}_sub"), q, "subclass", &opts(subs));
        }
    });
}

/// Classes or races: "Everyone" with + to narrow it, else the tags.
/// A limit on who can use the item: one row of the "Who can use it" box.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Limit {
    /// A class allowed (its `allowable_class` bit).
    Class(i64),
    /// A race allowed (its `allowable_race` bit).
    Race(i64),
    Skill,
    Spell,
    Reputation,
    Honor,
    Zone,
    Map,
}

/// The single-value limits: (limit, label, `Shown` key, columns, what it means).
const LIMITS: &[(Limit, &str, &str, &[&str], &str)] = &[
    (Limit::Skill, "Skill", "who_skill", &["required_skill", "required_skill_rank"], "A profession or weapon skill the player needs, and the rank in it (Engineering 200, say)."),
    (Limit::Spell, "Knows spell", "who_spell", &["required_spell"], "A spell the player must know (a profession specialisation such as Gnomish Engineer, say)."),
    (Limit::Reputation, "Reputation", "who_rep", &["required_reputation_faction", "required_reputation_rank"], "A faction and the standing a player needs with it (Honored with the Argent Dawn, say)."),
    (Limit::Honor, "PvP rank", "who_honor", &["required_honor_rank"], "The PvP rank a player needs (Knight-Lieutenant, say): the old honor system's rewards."),
    (Limit::Zone, "Only in zone", "who_zone", &["area_bound"], "It can only be used in this zone (quest items for one place)."),
    (Limit::Map, "Only on map", "who_map", &["map_bound"], "It can only be used on this map (an instance's id, say)."),
];

/// The rows of "Who can use it": a class or race the mask allows (none = every one), then each
/// other limit that's set (or just added).
fn limits(q: &Row, shown: &Shown) -> Vec<Limit> {
    let mut out = Vec::new();
    let classes = int(q, "allowable_class");
    if !it::everyone(classes, it::ALL_CLASSES) {
        out.extend(it::CLASS_BITS.iter().filter(|(_, b, _)| classes & b != 0).map(|(_, b, _)| Limit::Class(*b)));
    }
    let races = int(q, "allowable_race");
    if !it::everyone(races, it::ALL_RACES) {
        out.extend(it::RACE_BITS.iter().filter(|(_, b, _)| races & b != 0).map(|(_, b, _)| Limit::Race(*b)));
    }
    for (l, _, key, cols, _) in LIMITS {
        if int(q, cols[0]) != 0 || shown.contains(*key) {
            out.push(*l);
        }
    }
    out
}

/// A mask with `bit` taken off: none left = everyone again (−1).
fn without(mask: i64, bit: i64) -> i64 {
    let m = mask & !bit;
    if m == 0 { -1 } else { m }
}

/// A mask with `bit` added: from "everyone", just that one.
fn with(mask: i64, bit: i64, all: i64) -> i64 {
    if it::everyone(mask, all) { bit } else { mask | bit }
}

/// General › Who can use it: one list box of limits. A kind with no row isn't limited: no class
/// rows = every class, no skill row = no skill needed (Jacob's rule: missing = 0 = everyone).
fn who_can_use(ui: &mut egui::Ui, q: &mut Row, shown: &mut Shown, v: &View) {
    let rows = limits(q, shown);
    let mut add: Option<Limit> = None;
    let mut add_mask: Option<(&str, i64)> = None;
    let (classes, races) = (int(q, "allowable_class"), int(q, "allowable_race"));
    let mut menu = |ui: &mut egui::Ui| {
        ui.menu_button("Class", |ui| {
            for (_, b, name) in it::CLASS_BITS {
                let has = !it::everyone(classes, it::ALL_CLASSES) && classes & b != 0;
                if ui.add_enabled(!has, egui::Button::new(*name)).clicked() {
                    add = Some(Limit::Class(*b));
                    ui.close();
                }
            }
        });
        ui.menu_button("Race", |ui| {
            for (label, mask) in [("Alliance", it::ALLIANCE), ("Horde", it::HORDE)] {
                if ui.button(format!("{label} (every {label} race)")).clicked() {
                    add_mask = Some(("allowable_race", mask));
                    ui.close();
                }
            }
            ui.separator();
            for (_, b, name) in it::RACE_BITS {
                let has = !it::everyone(races, it::ALL_RACES) && races & b != 0;
                if ui.add_enabled(!has, egui::Button::new(*name)).clicked() {
                    add = Some(Limit::Race(*b));
                    ui.close();
                }
            }
        });
        for (l, label, _, _, _) in LIMITS {
            let has = rows.contains(l);
            if ui
                .add_enabled(!has, egui::Button::new(*label))
                .on_disabled_hover_text("Already in the list")
                .clicked()
            {
                add = Some(*l);
                ui.close();
            }
        }
    };
    let out = crate::listbox::list_box(
        ui,
        "item_who",
        "Who can use it",
        "What a player needs to use (or equip) it. Each row is one limit. A kind with no row isn't limited: no Class rows = every class can use it, no Race rows = every race, no Skill row = no skill needed, and so on. Players who don't qualify see it in red. + adds a limit; - removes the picked one.",
        |ui| {
            if rows.is_empty() {
                ui.label(egui::RichText::new("everyone").weak());
            }
        },
        &[
            ("Limit", "The kind of limit; its ? in the + menu's list says the same as here: class and race rows each allow one more class or race."),
            ("Needs", "What the player needs."),
        ],
        1,
        rows.len(),
        |c, k| {
            let l = rows[k];
            match l {
                Limit::Class(b) | Limit::Race(b) => {
                    let (col, bits, all, label) = match l {
                        Limit::Class(_) => ("allowable_class", it::CLASS_BITS, it::ALL_CLASSES, "Class"),
                        _ => ("allowable_race", it::RACE_BITS, it::ALL_RACES, "Race"),
                    };
                    c.cell(|ui| crate::help::label(ui, label, if label == "Class" {
                        "A class that can use it. With Class rows, only those classes can; with none, every class can."
                    } else {
                        "A race that can use it. With Race rows, only those races can; with none, every race can."
                    }));
                    c.cell(|ui| {
                        let name = bits.iter().find(|x| x.1 == b).map_or("?", |x| x.2);
                        let mut pick = None;
                        let mask = int(q, col);
                        egui::ComboBox::from_id_salt(("item_who_bit", col, b))
                            .selected_text(name)
                            .show_ui(ui, |ui| {
                                for (_, o, n) in bits {
                                    let taken = *o != b && mask & o != 0;
                                    if ui.add_enabled(!taken, egui::Button::selectable(*o == b, *n)).clicked() && *o != b {
                                        pick = Some(*o);
                                    }
                                }
                            });
                        if let Some(o) = pick {
                            set_int(q, col, with(without(mask, b).max(0), o, all));
                        }
                    });
                }
                _ => {
                    let (_, label, _, _, help) = LIMITS.iter().find(|x| x.0 == l).copied().unwrap_or(LIMITS[0]);
                    c.cell(|ui| crate::help::label(ui, label, help));
                    c.cell(|ui| match l {
                        Limit::Skill => {
                            fields::id(ui, "item_skill", q, "required_skill", &v.cat.skills, 1);
                            ui.label("at");
                            fields::number(ui, q, "required_skill_rank", v.range("required_skill_rank"));
                        }
                        Limit::Spell => {
                            fields::id(ui, "item_req_spell", q, "required_spell", &v.cat.spells, 1);
                        }
                        Limit::Reputation => {
                            fields::id(ui, "item_rep", q, "required_reputation_faction", &v.cat.factions, 1);
                            ui.label("at least");
                            fields::choice(ui, "item_rep_rank", q, "required_reputation_rank", &opts(it::REP_RANKS));
                        }
                        Limit::Honor => {
                            fields::choice(ui, "item_honor", q, "required_honor_rank", &opts(it::HONOR_RANKS));
                        }
                        Limit::Zone => {
                            fields::id(ui, "item_area", q, "area_bound", &v.cat.zones, 1);
                        }
                        Limit::Map => {
                            fields::number(ui, q, "map_bound", v.range("map_bound"));
                        }
                        _ => {}
                    });
                }
            }
        },
        crate::listbox::Plus::Menu(&mut menu),
    );
    if let Some((col, mask)) = add_mask {
        let now = int(q, col);
        set_int(q, col, if it::everyone(now, it::ALL_RACES) { mask } else { now | mask });
    }
    match add {
        Some(Limit::Class(b)) => {
            let m = int(q, "allowable_class");
            set_int(q, "allowable_class", with(m, b, it::ALL_CLASSES));
        }
        Some(Limit::Race(b)) => {
            let m = int(q, "allowable_race");
            set_int(q, "allowable_race", with(m, b, it::ALL_RACES));
        }
        Some(l) => {
            if let Some((_, _, key, _, _)) = LIMITS.iter().find(|x| x.0 == l) {
                shown.insert(key.to_string());
            }
            if l == Limit::Honor && int(q, "required_honor_rank") == 0 {
                set_int(q, "required_honor_rank", 5);
            }
        }
        None => {}
    }
    if let Some(k) = out.remove {
        match rows[k] {
            Limit::Class(b) => {
                let m = int(q, "allowable_class");
                set_int(q, "allowable_class", without(m, b));
            }
            Limit::Race(b) => {
                let m = int(q, "allowable_race");
                set_int(q, "allowable_race", without(m, b));
            }
            l => {
                if let Some((_, _, key, cols, _)) = LIMITS.iter().find(|x| x.0 == l) {
                    shown.remove(*key);
                    for c in cols.iter() {
                        set_int(q, c, 0);
                    }
                }
            }
        }
    }
}

/// The damage ranges (5 slots).
const DAMAGE: Slots = Slots {
    salt: "item_damage",
    title: "Damage",
    help: "What each hit does: every range rolls on each hit and they add up. The first is the weapon's own damage; the others add damage of another school (a fire sword's extra fire). At most 5.",
    n: 5,
    cols: &["dmg_min", "dmg_max", "dmg_type"],
    used: 2,
    marks: &["dmg"],
    full: "A weapon has at most 5 damage ranges",
    columns: &[
        ("Damage", "The least and most one hit does (a random amount in between)."),
        ("School", "The kind of damage: physical (lowered by armor) or a magic school (lowered by that resistance)."),
    ],
    fill: 0,
};

/// The stat bonuses (10 slots).
const STATS: Slots = Slots {
    salt: "item_stats",
    title: "Stat bonuses",
    help: "The \"+N Stat\" lines on its tooltip, on while it's worn (Stamina, Strength, Agility, Intellect, Spirit, Health, Mana). A negative number takes some away. At most 10.",
    n: 10,
    cols: &["stat_type", "stat_value"],
    used: 2,
    marks: &[],
    full: "An item has at most 10 stat bonuses",
    columns: &[("Gives", "How much of the stat it adds (negative = takes away)."), ("Stat", "Which stat.")],
    fill: 1,
};

/// The spells (5 slots).
const SPELLS: Slots = Slots {
    salt: "item_spells",
    title: "Spells",
    help: "Spells the item casts or gives. Use: right-clicking it casts the spell (potions, trinkets). Equip: the spell is on while it's worn (\"Equip: +12 spell damage\"). Chance on hit: a weapon's proc, cast on hitting at a rate per minute. At most 5.",
    n: 5,
    cols: &[
        "spellid_",
        "spelltrigger_",
        "spellcharges_",
        "spellppmrate_",
        "spellcooldown_",
        "spellcategory_",
        "spellcategorycooldown_",
    ],
    used: 1,
    marks: &["spell"],
    full: "An item has at most 5 spells",
    columns: &[
        ("Spell", "The spell (Spell.dbc)."),
        ("When", "What casts it. Use: right-clicking the item. Equip: on while it's worn. Chance on hit: a weapon's proc, about N times a minute (0 = the spell's own chance)."),
        ("Uses and cooldown", "For Use spells: how many times it can be used, and how long before it can be used again. Equip and Chance on hit spells need none of this."),
    ],
    fill: 0,
};

/// Weapon: speed, the damage ranges, damage per second, what it fires and how it's carried.
fn weapon(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    heading(ui, "Weapon", None);
    facets::grid(ui, "item_speed", |ui| {
        facets::label(
            ui,
            "Speed",
            "Seconds between its swings or shots. Faster weapons hit more often for less; the damage per second stays the same.",
        );
        facets::value(ui, |ui| {
            ui.horizontal(|ui| {
                let mut s = int(q, "delay") as f64 / 1000.0;
                let r = ui.add(egui::DragValue::new(&mut s).range(0.0..=65.0).max_decimals(2).speed(0.0));
                crate::tabbing::field(ui, &r);
                if r.changed() {
                    set_int(q, "delay", (s * 1000.0).round() as i64);
                }
                ui.label("s");
            });
        });
        ui.label("");
        ui.end_row();
    });
    DAMAGE.draw(
        ui,
        q,
        d,
        shown,
        |cells, q, _, k| {
            let (min, max, school) = (format!("dmg_min{k}"), format!("dmg_max{k}"), format!("dmg_type{k}"));
            cells.cell(|ui| ui.push_id(("dmg", k), |ui| {
                ui.horizontal(|ui| {
                    fields::decimal(ui, q, &min);
                    ui.label("–");
                    fields::decimal(ui, q, &max);
                    if record::float(q, &min) > record::float(q, &max) {
                        ui.colored_label(RED, "backwards");
                    }
                });
            }));
            cells.cell(|ui| fields::choice(ui, &format!("item_school{k}"), q, &school, &opts(it::SCHOOLS)));
        },
        |_, shown, k| {
            shown.insert(format!("dmg{k}"));
        },
    );
    let list: Vec<F> = vec![
        F::new("ammo", "Fires", "For bows, guns and crossbows: the ammo it fires (arrows or bullets). For ammo itself: what kind it is.", &["ammo_type"], |ui, q, _| {
            fields::choice(ui, "item_ammo_type", q, "ammo_type", &opts(it::AMMO));
        }),
        F::new("sheath", "Carried", "How the model carries it when it isn't drawn: on the back, at the hip, a shield on the back.", &["sheath"], |ui, q, _| {
            fields::choice(ui, "item_sheath", q, "sheath", &opts(it::SHEATHS));
        }),
        F::new("range_mod", "Range bonus", "Raises a ranged weapon's range by this percentage. Blizzard's bows and guns leave it at 0 or 100.", &["range_mod"], |ui, q, _| {
            ui.horizontal(|ui| {
                fields::decimal(ui, q, "range_mod");
                ui.label("%");
            });
        })
        .rare(),
    ];
    facets::grid(ui, "item_weapon", |ui| {
        let ranges: Vec<(f64, f64)> = (1..=DAMAGE.n)
            .map(|k| (record::float(q, &format!("dmg_min{k}")), record::float(q, &format!("dmg_max{k}"))))
            .collect();
        // Its damage per second, with Blizzard's usual for a weapon like it: Suggest, and
        // "Unusual" when it's far off.
        let now = it::dps(&ranges, int(q, "delay"));
        let h = crate::weapon_damage::hand(int(q, "inventory_type"), int(q, "subclass"))
            .filter(|_| int(q, "class") == 2);
        if now.is_some() || h.is_some() {
            facets::label(
                ui,
                "Per second",
                "Its damage per second: the average hit of all its damage ranges divided by its speed. \
                 Amber Unusual: more than 10% off what Blizzard's weapons of its quality, hand and item \
                 level do. Suggest sets the first damage range to Blizzard's usual at its speed (hover it \
                 for the numbers); the other ranges stay.",
            );
            facets::value(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let text = match now {
                        Some(dps) => format!("{dps:.1} damage per second"),
                        None => "no damage yet".to_string(),
                    };
                    ui.label(egui::RichText::new(text).weak());
                    if let Some(h) = h {
                        usual_damage(ui, q, h, now);
                    }
                });
            });
            ui.label("");
            ui.end_row();
        }
        facets::rows(ui, q, d, &list, shown, v);
    });
    facets::other(ui, "item_weapon", v.open_other, q, d, &list, v);
    end_section(ui);
}

/// Beside its damage per second: amber "Unusual" when it's more than 10% off Blizzard's usual
/// for a weapon of its quality, hand and item level, and Suggest, which sets the first damage
/// range to that at the weapon's speed (the other ranges kept). Hovers say the numbers.
fn usual_damage(ui: &mut egui::Ui, q: &mut Row, h: u8, now: Option<f64>) {
    use crate::weapon_damage as wd;
    let il = int(q, "item_level");
    let Some(u) = wd::usual(int(q, "quality"), h, il) else {
        let why = if il <= 0 { "Set its item level (Basics) first" } else { "No Blizzard weapon like it" };
        ui.add_enabled(false, egui::Button::new("Suggest").small()).on_disabled_hover_text(why);
        return;
    };
    let speed = int(q, "delay") as f64 / 1000.0;
    if let Some(n) = now.filter(|n| wd::unusual(*n, u.dps)) {
        let _ = n;
        ui.colored_label(WARN, "Unusual");
    }
    // The other ranges stay; the first makes up the rest.
    let others = if speed > 0.0 {
        (2..=DAMAGE.n)
            .map(|k| (record::float(q, &format!("dmg_min{k}")) + record::float(q, &format!("dmg_max{k}"))) / 2.0)
            .sum::<f64>()
            / speed
    } else {
        0.0
    };
    let (lo, hi) = wd::range((u.dps - others).max(0.1), speed, h);
    let b = ui
        .add_enabled(speed > 0.0, egui::Button::new("Suggest").small())
        .on_hover_text(format!(
            "Damage {lo:.0}–{hi:.0} at {speed:.2} s a swing: Blizzard's usual {:.1} per second, {}",
            u.dps, u.why
        ))
        .on_disabled_hover_text("Set its speed first");
    if b.clicked() {
        record::set_float(q, "dmg_min1", lo);
        record::set_float(q, "dmg_max1", hi);
    }
}

fn defence(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    let list: Vec<F> = vec![
        F::new("armor", "Armor", "Armor it adds when worn: it lowers the physical damage the wearer takes.", &["armor"], |ui, q, v| {
            fields::number(ui, q, "armor", v.range("armor"));
        }),
        F::new("block", "Block", "For shields: how much damage a successful block stops.", &["block"], |ui, q, v| {
            fields::number(ui, q, "block", v.range("block"));
        }),
        F::new("holy", "Holy resistance", "Holy resistance it adds when worn.", &["holy_res"], |ui, q, v| {
            fields::number(ui, q, "holy_res", v.range("holy_res"));
        })
        .rare(),
        F::new("fire", "Fire resistance", "Fire resistance it adds when worn: less fire damage taken, and fire spells resisted more often.", &["fire_res"], |ui, q, v| {
            fields::number(ui, q, "fire_res", v.range("fire_res"));
        })
        .rare(),
        F::new("nature", "Nature resistance", "Nature resistance it adds when worn: less nature damage taken, and nature spells resisted more often.", &["nature_res"], |ui, q, v| {
            fields::number(ui, q, "nature_res", v.range("nature_res"));
        })
        .rare(),
        F::new("frost", "Frost resistance", "Frost resistance it adds when worn: less frost damage taken, and frost spells resisted more often.", &["frost_res"], |ui, q, v| {
            fields::number(ui, q, "frost_res", v.range("frost_res"));
        })
        .rare(),
        F::new("shadow", "Shadow resistance", "Shadow resistance it adds when worn: less shadow damage taken, and shadow spells resisted more often.", &["shadow_res"], |ui, q, v| {
            fields::number(ui, q, "shadow_res", v.range("shadow_res"));
        })
        .rare(),
        F::new("arcane", "Arcane resistance", "Arcane resistance it adds when worn: less arcane damage taken, and arcane spells resisted more often.", &["arcane_res"], |ui, q, v| {
            fields::number(ui, q, "arcane_res", v.range("arcane_res"));
        })
        .rare(),
    ];
    shell::facet_section(ui, "Defence", None, v.open_other, q, d, shown, v, &list);
}

/// The stat bonuses: "+N Stat" lines, a list box of 10 slots.
fn stats(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    heading(ui, "Stat bonuses", None);
    STATS.draw(
        ui,
        q,
        d,
        shown,
        |cells, q, _, k| {
            let (t, val) = (format!("stat_type{k}"), format!("stat_value{k}"));
            cells.cell(|ui| ui.push_id(("stat", k), |ui| fields::number(ui, q, &val, v.range(&val))));
            cells.cell(|ui| fields::choice(ui, &format!("item_stat{k}"), q, &t, &opts(it::STATS)));
        },
        |q, _, k| {
            // Stamina +1 to start with: both can be changed in the row.
            set_int(q, &format!("stat_type{k}"), it::STATS[0].0);
            set_int(q, &format!("stat_value{k}"), 1);
        },
    );
    end_section(ui);
}

/// The spells: a list box of 5 slots (spell, when it's cast, and for Use: uses and cooldowns).
fn spells(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    heading(ui, "Spells", None);
    SPELLS.draw(
        ui,
        q,
        d,
        shown,
        |cells, q, _, k| {
            let c = |n: &str| format!("{n}_{k}");
            cells.cell(|ui| ui.push_id(("spell", k), |ui| {
                fields::id(ui, &c("spellid"), q, &c("spellid"), &v.cat.spells, 1);
            }));
            cells.cell(|ui| ui.push_id(("when", k), |ui| ui.vertical(|ui| {
                fields::choice(ui, &c("item_trigger"), q, &c("spelltrigger"), &opts(it::TRIGGERS));
                if int(q, &c("spelltrigger")) == 2 {
                    ui.horizontal(|ui| {
                        fields::decimal(ui, q, &c("spellppmrate"));
                        ui.label("times a minute");
                    });
                }
            })));
            let use_cols = ["spellcharges", "spellcooldown", "spellcategory", "spellcategorycooldown"];
            let on_use = int(q, &c("spelltrigger")) == 0;
            cells.cell(|ui| ui.push_id(("uses", k), |ui| {
                if on_use || use_cols.iter().any(|n| facets::differs(q, d, &c(n))) {
                    use_lines(ui, q, k, v);
                } else {
                    ui.label(egui::RichText::new("—").weak());
                }
            }));
        },
        |_, shown, k| {
            shown.insert(format!("spell{k}"));
        },
    );
    end_section(ui);
}

/// A Use spell's uses, its cooldown and the group it shares one with.
fn use_lines(ui: &mut egui::Ui, q: &mut Row, k: usize, v: &View) {
    let c = |n: &str| format!("{n}_{k}");
    egui::Grid::new(("item_use", k)).num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
        crate::help::label(ui, "Uses", "How many times it can be used. Unlimited: as often as the cooldown allows. Limited, then it stays: after the last use it's still there, just spent (a wand-like trinket). Limited, then used up: it disappears with its last use (a potion: 1).");
        ui.horizontal(|ui| charges(ui, q, &c("spellcharges")));
        ui.end_row();
        crate::help::label(ui, "Cooldown", "How long before this item can be used again. The spell's own: the cooldown the spell has. Its own: a time set here (0 = none).");
        ui.horizontal(|ui| cooldown(ui, q, &c("spellcooldown"), ("own", k)));
        ui.end_row();
        crate::help::label(ui, "Shares a cooldown with", "Items in one group share a cooldown: using one puts the others on cooldown too (every healing potion, say). The spell's group: the group the spell itself is in, if any. The time below is how long the others are locked.");
        group(ui, q, &c("spellcategory"), v);
        ui.end_row();
        crate::help::label(ui, "For", "How long using it locks the rest of its group. The spell's own: the spell's time. Its own: a time set here (0 = none).");
        ui.horizontal(|ui| cooldown(ui, q, &c("spellcategorycooldown"), ("shared", k)));
        ui.end_row();
    });
}

/// `spellcharges`: 0 = unlimited, N > 0 = N uses then it stays, −N = N uses then it's used up.
fn charges(ui: &mut egui::Ui, q: &mut Row, col: &str) {
    let n = int(q, col);
    let kinds = ["Unlimited", "Limited, then it stays", "Limited, then used up"];
    let mut kind = match n {
        0 => 0,
        n if n > 0 => 1,
        _ => 2,
    };
    let before = kind;
    egui::ComboBox::from_id_salt(("charges", col))
        .selected_text(kinds[kind])
        .show_ui(ui, |ui| {
            for (i, k) in kinds.iter().enumerate() {
                ui.selectable_value(&mut kind, i, *k);
            }
        });
    let count = n.abs().max(1);
    if kind != before {
        set_int(q, col, match kind {
            0 => 0,
            1 => count,
            _ => -count,
        });
    }
    if kind != 0 {
        let mut c = count;
        let r = ui.add(egui::DragValue::new(&mut c).range(1..=255).speed(0.0));
        crate::tabbing::field(ui, &r);
        if r.changed() {
            set_int(q, col, if kind == 1 { c } else { -c });
        }
        ui.label(if c == 1 { "use" } else { "uses" });
    }
}

/// A cooldown in ms: "The spell's own" (−1) or its own time, shown in seconds.
fn cooldown(ui: &mut egui::Ui, q: &mut Row, col: &str, salt: impl std::hash::Hash) {
    let ms = int(q, col);
    let mut own = ms >= 0;
    let before = own;
    egui::ComboBox::from_id_salt(("cooldown", salt))
        .selected_text(if own { "Its own" } else { "The spell's own" })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut own, false, "The spell's own");
            ui.selectable_value(&mut own, true, "Its own");
        });
    if own != before {
        set_int(q, col, if own { 0 } else { -1 });
    }
    if own {
        let mut s = ms.max(0) as f64 / 1000.0;
        let r = ui.add(egui::DragValue::new(&mut s).range(0.0..=2_000_000.0).max_decimals(1).speed(0.0));
        crate::tabbing::field(ui, &r);
        if r.changed() {
            set_int(q, col, (s * 1000.0).round() as i64);
        }
        ui.label("s");
    }
}

/// The cooldown group (`spellcategory`, 0 = the spell's own), named by the items in it.
fn group(ui: &mut egui::Ui, q: &mut Row, col: &str, v: &View) {
    let now = int(q, col).max(0) as u32;
    let title = |id: u32| -> String {
        if id == 0 {
            return "The spell's group".to_string();
        }
        let others: Vec<&str> = v
            .names
            .groups
            .iter()
            .find(|g| g.0 == id)
            .map(|g| g.1.iter().filter(|i| i.0 != v.entry).map(|i| i.1.as_str()).collect())
            .unwrap_or_default();
        match others.as_slice() {
            [] => format!("Group {id} (no other item)"),
            [one] => one.to_string(),
            [first, rest @ ..] => format!("{first} and {} more", rest.len()),
        }
    };
    let mut pick = now;
    egui::ComboBox::from_id_salt(("group", col))
        .selected_text(title(now))
        .width(220.0)
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut pick, 0, title(0));
            for g in &v.names.groups {
                let r = ui.selectable_value(&mut pick, g.0, title(g.0));
                if g.1.len() > 1 {
                    let all: Vec<&str> = g.1.iter().take(12).map(|i| i.1.as_str()).collect();
                    let more = g.1.len().saturating_sub(12);
                    let tail = if more > 0 { format!("\nand {more} more") } else { String::new() };
                    r.on_hover_text(format!("{}{tail}", all.join("\n")));
                }
            }
        });
    if pick != now {
        set_int(q, col, i64::from(pick));
    }
}

/// Contents: its lock, the money and items opening it gives (its own list, edited in place),
/// what disenchanting it gives (a shared table: Custom │ Same as …).
fn contents_tab(ui: &mut egui::Ui, q: &mut Row, v: &View, inl: &mut crate::creature_drops::Inline) {
    heading(
        ui,
        "Contents",
        Some("What opening it gives (a bag of goodies, a lockbox, a clam) and what disenchanting it gives."),
    );
    facets::grid(ui, "item_contents", |ui| {
        facets::label(
            ui,
            "Lock",
            "A lock (Lock.dbc) players must open before they can loot it: a key item, or a skill such as Lockpicking at some rank. What opens it is shown under the box; 🔍 searches the game's locks by that. 0 = no lock. The box under it edits the lock itself (a lock others use asks first).",
        );
        facets::value(ui, |ui| lock_cell(ui, q, "lock_id", v));
        ui.label("");
        ui.end_row();
    });
    // The lock itself, edited in place, the section's full width.
    {
        let mut lock = v.lock.borrow_mut();
        if let Some(i) = crate::lock_edit::lock_box(ui, &mut lock, ("item", v.entry), &v.name, v.cat, &v.names.items) {
            v.leave.set(Some(Leave::Switch(i)));
        }
    }
    facets::grid(ui, "item_contents_money", |ui| {
        facets::label(
            ui,
            "Money inside",
            "Money a player finds when opening it, picked at random between the two amounts. 0 = none.",
        );
        facets::value(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                fields::money(ui, q, "min_money_loot", v.range("min_money_loot"));
                ui.label("to");
                fields::money(ui, q, "max_money_loot", v.range("max_money_loot"));
            });
        });
        ui.label("");
        ui.end_row();
    });
    if int(q, "max_money_loot") < int(q, "min_money_loot") {
        let m = int(q, "min_money_loot");
        set_int(q, "max_money_loot", m);
    }
    let host = v.host();
    ui.push_id("item_loot", |ui| {
        crate::creature_drops::loot_box(ui, q, &host, inl, &lists::ITEM_LOOT, lists::BY_ENTRY, "Opens into", None);
    });
    let openable = int(q, "flags") & 0x4 != 0 || int(q, "lock_id") != 0;
    let gives = inl.rows(&lists::ITEM_LOOT) > 0 || int(q, "max_money_loot") > 0;
    if gives && !openable {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(WARN, "Players can't open it.");
            if ui
                .small_button("Turn on \"Can be opened\"")
                .on_hover_text("The flag that lets players right-click it open (General › Flags)")
                .clicked()
            {
                set_int(q, "flags", int(q, "flags") | 0x4);
            }
        });
    }
    ui.push_id("item_disenchant", |ui| {
        crate::creature_drops::loot_box(ui, q, &host, inl, &lists::DISENCHANT, "disenchant_id", "Disenchants into", None);
    });
    end_section(ui);
}

fn more(ui: &mut egui::Ui, q: &mut Row, d: &Row, shown: &mut Shown, v: &View) {
    let list: Vec<F> = vec![
        F::new("quest", "Starts quest", "Right-clicking the item offers this quest (its tooltip says \"This Item Begins a Quest\"). 0 = none.", &["start_quest"], |ui, q, v| {
            ui.horizontal(|ui| {
                fields::id(ui, "item_start_quest", q, "start_quest", &v.names.quests, 1);
                let id = int(q, "start_quest");
                if id > 0 && fields::edit_button(ui, "Open it in the quest editor") {
                    v.leave.set(Some(Leave::Quest(id as u32)));
                }
            });
        }),
        F::new("set", "Set", "The item set it belongs to (ItemSet.dbc): wearing several pieces of the set gives its set bonuses. 0 = none.", &["set_id"], |ui, q, v| {
            fields::id(ui, "item_set", q, "set_id", &v.cat.item_sets, 1);
        }),
        F::new("durability", "Durability", "How much wear it takes before it breaks; it loses some on death and in combat, and repairs cost more the higher it is. 0 = it never wears out.", &["max_durability"], |ui, q, v| {
            fields::number(ui, q, "max_durability", v.range("max_durability"));
        }),
        F::new("bag", "Bag slots", "For bags: how many slots it has, and what it may hold (any item, or only arrows, bullets, soul shards, herbs, enchanting materials …). 0 = not a bag.", &["container_slots", "bag_family"], |ui, q, v| {
            ui.horizontal(|ui| {
                fields::number(ui, q, "container_slots", v.range("container_slots"));
                ui.label("for");
                fields::choice(ui, "item_bag_family", q, "bag_family", &opts(it::BAG_FAMILIES));
            });
        }),
        F::new("page", "Text", "Text it shows when read (letters, books, notes): its first page (a page_text id; each page names the next), the background it's drawn on, and the language. 0 = nothing to read. The line under it shows the start of the text.", &["page_text", "page_language", "page_material"], |ui, q, v| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label("page");
                    fields::number(ui, q, "page_text", v.range("page_text"));
                    ui.label("on");
                    fields::choice(ui, "item_page_material", q, "page_material", &opts(it::PAGE_MATERIALS));
                });
                if !v.pages.is_empty() {
                    let n = v.pages.len();
                    let first: String = v.pages[0].chars().take(80).collect();
                    ui.label(egui::RichText::new(format!(
                        "{} · \"{first}…\"",
                        if n == 1 { "1 page".to_string() } else { format!("{n} pages") }
                    )).weak())
                    .on_hover_text(v.pages.join("\n\n— next page —\n\n"));
                }
            });
        }),
        F::new("food", "Pet food", "What a hunter's pet eats it as (meat, fish, cheese, bread, fungus, fruit, raw meat, raw fish). None = pets won't eat it.", &["food_type"], |ui, q, _| {
            fields::choice(ui, "item_food", q, "food_type", &opts(it::FOODS));
        }),
        F::new("random", "Random suffix", "A random suffix (\"of the Bear\" and so on, an item_enchantment_template id): when it drops it gets one of that list's suffixes and their stats. 0 = none.", &["random_property"], |ui, q, v| {
            fields::number(ui, q, "random_property", v.range("random_property"));
        })
        .rare(),
    ];
    shell::facet_section(ui, "More", None, v.open_other, q, d, shown, v, &list);
}

/// A lock id: the box, 🔍 (search by what opens it) and 📋 (the lock's ways to open it are the
/// box under the row, [`crate::lock_edit`]).
fn lock_cell(ui: &mut egui::Ui, q: &mut Row, col: &str, v: &View) {
    {
        ui.horizontal(|ui| {
            fields::number(ui, q, col, (0, v.range(col).1));
            let hover = "Search the game's locks by what opens them (\"pick lock 150\", a key's name) or id";
            if let Some(i) = fields::id_search(ui, "item_lock", &v.names.locks, "What opens it, or id", hover) {
                set_int(q, col, i as i64);
            }
            let id = int(q, col);
            if id != 0 {
                copy_icon(ui, (col.to_string(), id), id.to_string());
            } else {
                ui.label(egui::RichText::new("none").weak());
            }
        });
    }
}

/// Where it comes from and what wants it (read only); each opens in its editor.
fn sources(ui: &mut egui::Ui, loaded: &ItemRecord, v: &View) {
    let s = &loaded.sources;
    heading(
        ui,
        "Where it comes from",
        Some("Read when the item opened. Loot, vendor lists and quests are edited in their own editors."),
    );
    if s.is_empty() {
        ui.label(egui::RichText::new("Nothing drops, sells or rewards it.").weak());
        end_section(ui);
        return;
    }
    const SHOWN: usize = 8;
    // One line per kind: the first few as buttons, the rest on hover.
    let line = |ui: &mut egui::Ui, label: &str, entries: Vec<(String, Leave)>, more: bool| {
        if entries.is_empty() {
            return;
        }
        facets::label(ui, label, source_help(label));
        facets::value(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (text, how) in entries.iter().take(SHOWN) {
                    if fields::name_edit(ui, text, "Open it in its editor") {
                        v.leave.set(Some(*how));
                    }
                }
                if entries.len() > SHOWN || more {
                    let rest: Vec<&str> = entries[SHOWN.min(entries.len())..].iter().take(40).map(|(t, _)| t.as_str()).collect();
                    let n = entries.len().saturating_sub(SHOWN);
                    let text = if more { format!("and {n}+ more") } else { format!("and {n} more") };
                    ui.label(text).on_hover_text(rest.join("\n"));
                }
            });
        });
        ui.label("");
        ui.end_row();
    };
    facets::grid(ui, "item_sources", |ui| {
        for how in ["drop", "pickpocket", "skinning"] {
            let label = match how {
                "drop" => "Dropped by",
                "pickpocket" => "Pickpocketed from",
                _ => "Skinned from",
            };
            let entries = s
                .creatures
                .iter()
                .filter(|c| c.2 == how)
                .map(|(e, n, _)| (format!("{n} ({e})"), Leave::Creature(*e)))
                .collect();
            line(ui, label, entries, s.more.contains(&"creatures"));
        }
        line(
            ui,
            "Found in",
            s.objects.iter().map(|(e, n)| (format!("{n} (object {e})"), Leave::Object(*e))).collect(),
            s.more.contains(&"objects"),
        );
        line(
            ui,
            "Inside",
            s.containers.iter().map(|(e, n)| (format!("{n} ({e})"), Leave::Switch(*e))).collect(),
            s.more.contains(&"items"),
        );
        line(
            ui,
            "Sold by",
            s.vendors.iter().map(|(e, n)| (format!("{n} ({e})"), Leave::Creature(*e))).collect(),
            s.more.contains(&"vendors"),
        );
        for how in ["reward", "choice of reward", "needed", "given at the start"] {
            let label = match how {
                "reward" => "Quest reward",
                "choice of reward" => "Quest reward (choice)",
                "needed" => "Quests need it",
                _ => "Given by quest",
            };
            let entries = s
                .quests
                .iter()
                .filter(|q| q.2 == how)
                .map(|(e, n, _)| (format!("{n} ({e})"), Leave::Quest(*e)))
                .collect();
            line(ui, label, entries, s.more.contains(&"quests"));
        }
        if !s.shared_lists.is_empty() {
            facets::label(
                ui,
                "In shared drop lists",
                "Shared drop lists holding it: whoever rolls one of these lists can drop it. A loot table's row opens one in place.",
            );
            facets::value(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for &id in s.shared_lists.iter().take(SHOWN) {
                        let title = lists::list_title(&v.list_names, &lists::REFERENCE, id);
                        ui.label(title);
                    }
                    if s.shared_lists.len() > SHOWN {
                        ui.label(format!("and {} more", s.shared_lists.len() - SHOWN));
                    }
                });
            });
            ui.label("");
            ui.end_row();
        }
    });
    end_section(ui);
}

/// What a "Where it comes from" line means.
fn source_help(label: &str) -> &'static str {
    match label {
        "Dropped by" => "Creatures whose kill loot holds it (not counting shared drop lists, which have their own line). Click one to open it.",
        "Pickpocketed from" => "Creatures a rogue can pickpocket it from. Click one to open it.",
        "Skinned from" => "Creatures that give it when skinned (or mined, herbed or engineered). Click one to open it.",
        "Found in" => "Objects (chests, nodes, fishing pools …) whose loot holds it. Click one to open it.",
        "Inside" => "Items that give it when opened. Click one to open it.",
        "Sold by" => "Vendors that sell it, from their own lists. Click one to open it.",
        "Quest reward" => "Quests that always give it as a reward. Click one to open it.",
        "Quest reward (choice)" => "Quests that offer it as one of the rewards to choose from. Click one to open it.",
        "Quests need it" => "Quests that ask the player to bring it. Click one to open it.",
        _ => "Quests that hand it to the player when accepted. Click one to open it.",
    }
}

/// Its name and description in the other clients' languages (a `locales_item` row is made once
/// something is typed).
fn translations(ui: &mut egui::Ui, edit: &mut Record, loaded: &ItemRecord, locale: &mut usize) {
    if !loaded.record.defaults.contains_key(LOCALE_TABLE) {
        return;
    }
    heading(ui, "Translations", Some("Its name and description in the other clients' languages"));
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
    facets::grid(ui, "item_locales", |ui| {
        for (col, label) in [("name", "Name"), ("description", "Description")] {
            let c = format!("{col}_loc{locale}");
            if record::get(&t, &c).is_some() {
                let help = if col == "name" {
                    "Its name in the picked language, for players whose client uses it. Empty = the English name."
                } else {
                    "Its description in the picked language. Empty = the English one."
                };
                facets::label(ui, label, help);
                facets::value(ui, |ui| {
                    ui.push_id(&c, |ui| fields::line(ui, &mut t, &c, w));
                });
                ui.label("");
                ui.end_row();
            }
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
    egui::Grid::new("forge_item_all").num_columns(2).striped(true).show(ui, |ui| {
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
                // Money as gold, silver and copper.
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

    fn row(cols: &[(&str, i64)]) -> Row {
        cols.iter().map(|(c, v)| (c.to_string(), Value::Int(*v))).collect()
    }

    #[test]
    fn find_a_field_names_each_field_once() {
        for weapon in [false, true] {
            let fs = find_fields(weapon);
            let mut labels: Vec<&str> = fs.iter().map(|f| f.0).collect();
            labels.sort_unstable();
            let n = labels.len();
            labels.dedup();
            assert_eq!(labels.len(), n, "a label twice");
            for t in Tab::ALL {
                assert!(fs.iter().any(|f| f.1 == *t), "{} has no field", t.name());
            }
        }
    }

    #[test]
    fn the_summary_is_quality_kind_slot_and_level() {
        let sword = row(&[("quality", 3), ("class", 2), ("subclass", 8), ("inventory_type", 17), ("required_level", 58), ("item_level", 63)]);
        let parts: Vec<String> = summary(&sword).into_iter().map(|p| p.0).collect();
        assert_eq!(parts[0], format!("Rare {}", kind_short(2, 8).to_lowercase()));
        assert_eq!(parts[1], it::slot_name(17));
        assert_eq!(parts[2], "Level 58");
        // No slot, no level needed: its item level.
        let letter = row(&[("quality", 1), ("class", 12), ("subclass", 0), ("inventory_type", 0), ("required_level", 0), ("item_level", 1)]);
        let parts: Vec<String> = summary(&letter).into_iter().map(|p| p.0).collect();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1], "Item level 1");
    }

    #[test]
    fn weapons_and_damage_show_the_weapon_section() {
        let d = row(&[("class", 0), ("dmg_min1", 0), ("dmg_max1", 0), ("dmg_type1", 0)]);
        assert!(!is_weapon(&row(&[("class", 4), ("dmg_min1", 0), ("dmg_max1", 0), ("dmg_type1", 0)]), &d));
        assert!(is_weapon(&row(&[("class", 2), ("dmg_min1", 0), ("dmg_max1", 0), ("dmg_type1", 0)]), &d));
        assert!(is_weapon(&row(&[("class", 4), ("dmg_min1", 3), ("dmg_max1", 5), ("dmg_type1", 0)]), &d));
    }
}
