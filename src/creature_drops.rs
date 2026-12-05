//! Lists an editor edits in place: the creature's kill, pickpocket and skinning loot (Drops)
//! and weapons (Fight), a chest's loot (the gameobject editor's Loot), an item's contents and
//! disenchant table (the item editor's Contents; the contents are its own by entry,
//! [`lists::BY_ENTRY`]). They're read beside the
//! record ([`Inline::sync`]) and saved with it as one history entry
//! ([`crate::lists::save_attached`]).
//!
//! A record only names a list by id and many may name the same one (Jacob's rule). The box
//! says which it is: **Custom** (only this record uses it; an empty one is id 0, one with rows
//! gets an unused id on Save) or **Same as <others>** (shared: every record using it shows
//! that). The first change to a shared list asks in a popup: "Change it for all N", "Just for
//! <Name>" (a copy under a new id, made on Save) or Cancel. The id shows with 📋.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use bevy_egui::egui;

use crate::catalog::{Catalogs, Lookup};
use crate::copy::copy_icon;
use crate::creature_editor::View;
use crate::list_editor::Owner;
use crate::lists::AttachedSave;
use crate::db::Db;
use crate::facets;
use crate::fields;
use crate::history::Row;
use crate::lists::{self, ListKind, ListRecord, ListSummary, User};
use crate::quest_editor::{end_section, heading};
use crate::record::{int, set_int, Record};

const WARN: egui::Color32 = egui::Color32::from_rgb(240, 200, 90);

/// The kinds edited in place.
pub(crate) const KINDS: [&ListKind; 5] =
    [&lists::LOOT, &lists::PICKPOCKET, &lists::SKINNING, &lists::EQUIPMENT, &lists::SPELLS];

/// The drop kinds with what Drops calls them.
const DROPS: [(&ListKind, &str); 3] = [
    (&lists::LOOT, "Kill loot"),
    (&lists::PICKPOCKET, "Pickpocket loot"),
    (&lists::SKINNING, "Skinning loot"),
];

/// What a change to a shared list does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Choice {
    /// Not asked yet (and nothing changed, or nobody else uses it).
    Undecided,
    /// Change it for every creature using it.
    All,
    /// A copy of its own, made on Save.
    Own,
}

/// The record the lists belong to, and what their boxes need from its editor.
pub(crate) struct Host<'a> {
    pub(crate) owner: Owner,
    pub(crate) entry: u32,
    /// Its name (as edited).
    pub(crate) name: &'a str,
    /// The list indexes (Same as …, shared drop lists), once read.
    pub(crate) indexes: &'a HashMap<&'static str, Arc<Vec<ListSummary>>>,
    pub(crate) items: &'a Lookup,
    /// An item an ✏ asked to open.
    pub(crate) open_item: &'a Cell<Option<u32>>,
    pub(crate) cat: &'a Catalogs,
    /// The names forge gives shared lists.
    pub(crate) list_names: &'a HashMap<(String, u32), String>,
    /// Blizzard's usual loot chances (Suggest), once read.
    pub(crate) loot: Option<&'a crate::loot_suggest::LootStats>,
}

impl Host<'_> {
    fn me(&self) -> Me {
        (self.owner, self.entry)
    }

    /// "creature", "object".
    fn noun(&self) -> &'static str {
        match self.owner {
            Owner::Creature => "creature",
            Owner::Object => "object",
            Owner::Item => "item",
        }
    }
}

/// The owner of the lists: its kind and entry.
type Me = (Owner, u32);

/// A list shown in place.
pub(crate) struct Attached {
    pub(crate) kind: &'static ListKind,
    /// As read (id 0: none yet, its own rows start here).
    pub(crate) loaded: ListRecord,
    pub(crate) edit: Record,
    pub(crate) choice: Choice,
}

impl Attached {
    fn new(loaded: ListRecord) -> Self {
        Attached {
            kind: loaded.kind,
            edit: loaded.record.clone(),
            choice: if loaded.id == 0 { Choice::Own } else { Choice::Undecided },
            loaded,
        }
    }

    fn rows(&self) -> &[Row] {
        self.edit.rows(self.kind.table)
    }

    fn changed(&self) -> bool {
        self.edit.parts != self.loaded.record.parts
    }

    /// Not in the database yet (it had none).
    fn fresh(&self) -> bool {
        self.loaded.id == 0
    }

    /// The others using it (creatures, objects, items).
    fn others(&self, me: Me) -> Vec<&User> {
        self.loaded.users.iter().filter(|u| !u.is(me.0, me.1)).collect()
    }

    fn shared(&self, me: Me) -> bool {
        !self.fresh() && !self.others(me).is_empty()
    }

    /// Changed while shared, and not yet told for whom.
    fn needs_choice(&self, me: Me) -> bool {
        self.changed() && self.shared(me) && self.choice == Choice::Undecided
    }

    /// Whether Save has something to write for it.
    fn pending(&self, me: Me) -> bool {
        if self.fresh() {
            !self.rows().is_empty()
        } else {
            self.changed() || (self.choice == Choice::Own && self.shared(me))
        }
    }

    /// A copy of its own on Save (a fresh list, "Just for …").
    fn own(&self, me: Me) -> bool {
        self.fresh() || (self.choice == Choice::Own && self.shared(me))
    }
}

/// The inline lists of the record being edited.
#[derive(Default)]
pub(crate) struct Inline {
    /// Whose lists they are (set by [`Inline::sync`]).
    owner: Owner,
    /// The record's column naming each kind it has now (kind key, column).
    columns: Vec<(&'static str, &'static str)>,
    lists: Vec<Attached>,
    /// Asked for, not come yet: (kind key, id).
    waiting: Vec<(&'static str, u32)>,
    /// Kinds to start empty (no list yet, one to fill).
    want: Vec<&'static ListKind>,
    /// [`Db::history_gen`] when last synced: another change re-reads the untouched lists.
    gen: u64,
    ref_search: String,
    /// "Same as" another creature's own vendor items or trainer spells, made a shared list on
    /// Save: (shared kind key, that creature's entry, the column's value before).
    promote: Vec<(&'static str, u32, i64)>,
    /// Lists opened inside another: the gossip menus an option opens (stepped into), the shared
    /// drop lists a loot row rolls (opened under its box). Saved with the rest.
    nested: Vec<Nested>,
    /// Asked for, not come yet: (kind key, id, the list it's inside).
    nested_waiting: Vec<(&'static str, u32, (&'static str, u32))>,
    /// The gossip menus stepped into from the record's own, in order.
    trail: Vec<u32>,
    /// Shared drop lists shown open: (the list whose row rolls it: kind key, id; its id).
    open_refs: Vec<((&'static str, u32), u32)>,
    /// Nested lists wanted, read at the next sync: (kind, id, parent).
    nested_ask: Vec<(&'static ListKind, u32, (&'static str, u32))>,
    /// The next `npc_text` / `broadcast_text` ids new gossip texts take (one for all menus).
    alloc: Option<crate::list_gossip::Alloc>,
    /// The gossip translations' language.
    locale: usize,
    /// A shared drop list's name being typed, and names to save (id, name).
    name_edit: String,
    renames: Vec<(u32, String)>,
    /// The record's entry (from its row, at sync).
    entry: u32,
}

/// A list opened inside another.
pub(crate) struct Nested {
    a: Attached,
    /// The list it's inside: (kind key, id).
    parent: (&'static str, u32),
}

impl Nested {
    fn pending(&self) -> bool {
        self.a.changed() || self.a.choice == Choice::Own
    }

    /// The others using it besides the list it's inside.
    fn others(&self) -> Vec<&User> {
        self.a
            .loaded
            .users
            .iter()
            .filter(|u| !matches!(u, User::List(k, id) if (*k, *id) == self.parent))
            .collect()
    }
}

impl Inline {
    /// Lists asked for and not read yet.
    pub fn waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.lists.clear();
        self.waiting.clear();
        self.want.clear();
        self.promote.clear();
        self.nested.clear();
        self.nested_waiting.clear();
        self.trail.clear();
        self.open_refs.clear();
        self.nested_ask.clear();
        self.alloc = None;
    }

    /// How many rows a kind's list has as edited (0 while it isn't read).
    pub(crate) fn rows(&self, kind: &ListKind) -> usize {
        self.get(kind).map_or(0, |a| a.rows().len())
    }

    fn get(&self, kind: &ListKind) -> Option<&Attached> {
        self.lists.iter().find(|a| a.kind.key == kind.key)
    }

    fn drop_kind(&mut self, kind: &ListKind) {
        self.lists.retain(|a| a.kind.key != kind.key);
        self.want.retain(|k| k.key != kind.key);
    }

    /// Unsaved edits in any of them.
    pub(crate) fn dirty(&self, entry: u32) -> bool {
        !self.promote.is_empty()
            || self.lists.iter().any(|a| a.pending((self.owner, entry)))
            || self.nested.iter().any(Nested::pending)
    }

    /// Back to what was read (an empty new list goes).
    pub(crate) fn revert(&mut self) {
        self.lists.retain(|a| !a.fresh());
        self.want.clear();
        self.promote.clear();
        self.nested.clear();
        self.nested_waiting.clear();
        for a in &mut self.lists {
            a.edit = a.loaded.record.clone();
            a.choice = Choice::Undecided;
        }
    }

    /// Why Save must wait: a row with nothing picked, or a shared list not yet told for whom.
    pub(crate) fn blocker(&self, entry: u32) -> Option<String> {
        let me = (self.owner, entry);
        for a in &self.lists {
            let what = title(a.kind);
            if a.pending(me) {
                if let Some(b) = rows_blocker(a) {
                    return Some(format!("{what}: {b}"));
                }
            }
            if a.needs_choice(me) {
                return Some(format!(
                    "{what} is shared: choose whether the change is for all of them or just this one"
                ));
            }
        }
        for n in &self.nested {
            let what = nested_title(n);
            if n.pending() {
                if let Some(b) = rows_blocker(&n.a) {
                    return Some(format!("{what}: {b}"));
                }
            }
            if self.nested_needs_choice(n) {
                return Some(format!(
                    "{what} is shared: choose whether the change is for all of them or just this one"
                ));
            }
        }
        None
    }

    /// The list `p` (kind key, id): the record's own or one opened inside it.
    fn find(&self, p: (&'static str, u32)) -> Option<&Attached> {
        self.lists
            .iter()
            .find(|a| (a.kind.key, a.loaded.id) == p)
            .or_else(|| self.nested.iter().find(|n| (n.a.kind.key, n.a.loaded.id) == p).map(|n| &n.a))
    }

    /// Whether a change to the list `p` reaches others: it's shared (and not being made its
    /// own), or it sits inside one that is.
    fn reaches_others(&self, p: (&'static str, u32)) -> bool {
        let mut at = p;
        for _ in 0..16 {
            if let Some(a) = self.lists.iter().find(|a| (a.kind.key, a.loaded.id) == at) {
                return a.shared((self.owner, self.entry)) && a.choice != Choice::Own;
            }
            let Some(n) = self.nested.iter().find(|n| (n.a.kind.key, n.a.loaded.id) == at) else {
                return false;
            };
            if n.a.choice == Choice::Own {
                return false;
            }
            if !n.others().is_empty() {
                return true;
            }
            at = n.parent;
        }
        false
    }

    /// Changed, used by others (or inside a list that is), and not yet told for whom.
    fn nested_needs_choice(&self, n: &Nested) -> bool {
        n.a.changed()
            && n.a.choice == Choice::Undecided
            && (!n.others().is_empty() || self.reaches_others(n.parent))
    }

    /// How deep a nested list sits (1 = inside the record's own).
    fn depth(&self, n: &Nested) -> usize {
        let mut d = 1;
        let mut at = n.parent;
        while let Some(p) = self.nested.iter().find(|x| (x.a.kind.key, x.a.loaded.id) == at) {
            d += 1;
            at = p.parent;
            if d > 16 {
                break;
            }
        }
        d
    }

    /// What Save writes with the record (its template row `row`).
    pub(crate) fn saves(&self, entry: u32, row: usize) -> Vec<AttachedSave> {
        let me = (self.owner, entry);
        // A list whose nested copy points at a new id must be saved too.
        let copies: Vec<(&'static str, u32)> =
            self.nested.iter().filter(|n| n.a.choice == Choice::Own).map(|n| n.parent).collect();
        let mut nested: Vec<&Nested> = self
            .nested
            .iter()
            .filter(|n| n.pending() || copies.contains(&(n.a.kind.key, n.a.loaded.id)))
            .collect();
        // Deepest first: a copy is made before the list pointing at it is saved.
        nested.sort_by_key(|n| std::cmp::Reverse(self.depth(n)));
        let mut out: Vec<AttachedSave> = nested
            .into_iter()
            .map(|n| AttachedSave {
                before: n.a.loaded.clone(),
                after: n.a.edit.clone(),
                own: n.a.choice == Choice::Own,
                row,
                column: lists::BY_ENTRY,
                owner: self.owner,
                entry,
                parent: Some(n.parent),
            })
            .collect();
        out.extend(
            self.lists
                .iter()
                .filter(|a| a.pending(me) || copies.contains(&(a.kind.key, a.loaded.id)))
                .filter_map(|a| {
                    let column = self.columns.iter().find(|(k, _)| *k == a.kind.key)?.1;
                    Some(AttachedSave {
                        before: a.loaded.clone(),
                        after: a.edit.clone(),
                        own: a.own(me),
                        row,
                        column,
                        owner: self.owner,
                        entry,
                        parent: None,
                    })
                }),
        );
        out
    }

    /// A list inside another, read (at the next sync) if it isn't yet.
    fn want_nested(&mut self, kind: &'static ListKind, id: u32, parent: (&'static str, u32)) {
        if id == 0
            || (kind.key, id) == parent
            || self.find((kind.key, id)).is_some()
            || self.nested_waiting.iter().any(|w| (w.0, w.1) == (kind.key, id))
            || self.nested_ask.iter().any(|w| (w.0.key, w.1) == (kind.key, id))
        {
            return;
        }
        self.nested_ask.push((kind, id, parent));
    }

    fn nested_at(&self, key: &str, id: u32) -> Option<usize> {
        self.nested.iter().position(|n| n.a.kind.key == key && n.a.loaded.id == id)
    }

    /// One allocator for every gossip menu's new texts: the highest next ids seen.
    fn note_alloc(&mut self, l: &ListRecord) {
        if let Some(g) = &l.gossip {
            let fresh = crate::list_gossip::Alloc::from(g);
            self.alloc = Some(match self.alloc {
                Some(a) => crate::list_gossip::Alloc {
                    text: a.text.max(fresh.text),
                    broadcast: a.broadcast.max(fresh.broadcast),
                },
                None => fresh,
            });
        }
    }

    /// Other creatures' own rows made shared lists on Save (the record's template row `row`).
    pub(crate) fn promotes(&self, row: usize) -> Vec<lists::Promote> {
        self.promote
            .iter()
            .filter_map(|&(key, from, _)| {
                let t = TRADES.iter().find(|t| t.shared.key == key)?;
                Some(lists::Promote { own: t.own, shared: t.shared, from, row })
            })
            .collect()
    }

    /// Keeps the lists in step with the ids the record's row names (`kinds`: each kind it can
    /// have now and the column naming it): reads the ones it names, lets go of the ones it no
    /// longer names (or can't have: a chest turned into a door), re-reads untouched ones after
    /// a history change.
    pub(crate) fn sync(
        &mut self,
        db: &mut Db,
        row: Option<&Row>,
        owner: Owner,
        kinds: &[(&'static ListKind, &'static str)],
    ) {
        self.owner = owner;
        self.columns = kinds.iter().map(|(k, c)| (k.key, *c)).collect();
        self.lists.retain(|a| kinds.iter().any(|(k, _)| k.key == a.kind.key));
        self.want.retain(|w| kinds.iter().any(|(k, _)| k.key == w.key));
        if db.history_gen != self.gen {
            self.gen = db.history_gen;
            self.lists.retain(|a| a.changed() || a.fresh() || a.choice == Choice::Own);
            self.nested.retain(Nested::pending);
        }
        for (id, name) in self.renames.drain(..) {
            db.set_list_name(lists::REFERENCE.key, id, name);
        }
        for (kind, id, parent) in std::mem::take(&mut self.nested_ask) {
            if self.find((kind.key, id)).is_none()
                && !self.nested_waiting.iter().any(|w| (w.0, w.1) == (kind.key, id))
            {
                self.nested_waiting.push((kind.key, id, parent));
                db.load_attached(kind.key, id);
            }
        }
        for (key, id, l) in std::mem::take(&mut db.attached) {
            if let Some(at) = self.nested_waiting.iter().position(|w| (w.0, w.1) == (key, id)) {
                let (_, _, parent) = self.nested_waiting.remove(at);
                match l {
                    Ok(l) if self.nested_at(key, id).is_none() => {
                        self.note_alloc(&l);
                        self.nested.push(Nested { a: Attached::new(*l), parent });
                    }
                    Ok(_) => {}
                    Err(e) => db.notices.push(format!("Reading {}: {e}", title_of(key))),
                }
                continue;
            }
            let Some(at) = self.waiting.iter().position(|w| *w == (key, id)) else { continue };
            self.waiting.remove(at);
            match l {
                Ok(l) if self.get(l.kind).is_none() => {
                    if id == 0 {
                        self.want.retain(|k| k.key != key);
                    }
                    self.note_alloc(&l);
                    self.lists.push(Attached::new(*l));
                }
                Ok(_) => {}
                Err(e) => db.notices.push(format!("Reading {}: {e}", title_of(key))),
            }
        }
        let Some(row) = row else { return };
        self.entry = int(row, "entry").max(0) as u32;
        for &(kind, col) in kinds {
            let current = int(row, col).max(0) as u32;
            if let Some(i) = self.lists.iter().position(|a| a.kind.key == kind.key) {
                let a = &self.lists[i];
                let stale = if a.fresh() { current != 0 } else { a.loaded.id != current };
                if !stale {
                    continue;
                }
                self.lists.remove(i);
            }
            let ask = if current != 0 {
                Some(current)
            } else if self.want.iter().any(|k| k.key == kind.key) {
                Some(0)
            } else {
                None
            };
            if let Some(id) = ask {
                if !self.waiting.contains(&(kind.key, id)) {
                    self.waiting.push((kind.key, id));
                    db.load_attached(kind.key, id);
                }
            }
        }
    }
}

/// Why a list's rows can't be saved yet, by its layout.
fn rows_blocker(a: &Attached) -> Option<String> {
    match a.kind.layout {
        lists::Layout::Spells => crate::list_spells::blocker(&a.edit),
        lists::Layout::AiEvents => crate::list_ai::blocker(&a.edit),
        lists::Layout::Gossip => crate::list_gossip::blocker(&a.edit),
        _ => lists::blocker(a.kind, a.rows()),
    }
}

/// "Menu 42", "Shared drop list 24000" (or its name).
fn nested_title(n: &Nested) -> String {
    if n.a.kind.layout == lists::Layout::Gossip {
        format!("Menu {}", n.a.loaded.id)
    } else {
        format!("{} {}", n.a.kind.title, n.a.loaded.id)
    }
}

fn title(kind: &ListKind) -> &'static str {
    if kind.key == lists::EQUIPMENT.key {
        return "Weapons";
    }
    DROPS.iter().find(|(k, _)| k.key == kind.key).map_or(kind.title, |(_, t)| t)
}

fn title_of(key: &str) -> &'static str {
    lists::kind(key).map_or("a list", title)
}

/// The creature's inline kinds and the `creature_template` columns naming them (its own
/// vendor items and trainer spells by its entry).
pub(crate) fn creature_kinds() -> Vec<(&'static ListKind, &'static str)> {
    let mut kinds: Vec<_> = KINDS.iter().filter_map(|k| Some((*k, k.column?))).collect();
    kinds.push((&lists::AI_EVENTS, lists::BY_ENTRY));
    kinds.push((&lists::GOSSIP, "gossip_menu_id"));
    for t in TRADES {
        kinds.push((t.own, lists::BY_ENTRY));
        kinds.push((t.shared, t.shared.column.unwrap_or_default()));
    }
    kinds
}

/// "Hogger, Gnoll Brute and 3 more" from the users (all on hover).
fn users_text(users: &[&User]) -> (String, String) {
    let names: Vec<String> = users
        .iter()
        .map(|u| match u {
            User::Creature(_, n) | User::Object(_, n) | User::Item(_, n) => n.clone(),
            User::List(k, id) => format!("{k} {id}"),
        })
        .collect();
    let short = match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        2 => format!("{} and {}", names[0], names[1]),
        n => format!("{}, {} and {} more", names[0], names[1], n - 2),
    };
    let mut hover: Vec<String> = users.iter().take(40).map(|u| u.text()).collect();
    if users.len() > 40 {
        hover.push(format!("… and {} more", users.len() - 40));
    }
    (short, hover.join("\n"))
}

/// The first change to a list others use asks, in a popup, whom it's for: **Change it for
/// all N** (white), **Just for <Name>** (a copy of its own, made on Save) or **Cancel** (the
/// change is put back; also Esc).
fn shared_prompt(ui: &mut egui::Ui, a: &mut Attached, v: &Host) {
    let others = a.others(v.me());
    let n = others.len();
    let (short, hover) = users_text(&others);
    let ctx = ui.ctx().clone();
    let id = egui::Id::new(("forge_shared_list", a.kind.key));
    if crate::esc::closes(&ctx, id) {
        a.edit = a.loaded.record.clone();
        return;
    }
    egui::Modal::new(id).show(&ctx, |ui| {
        ui.set_width(480.0);
        ui.heading(format!("Change a shared {}?", a.kind.noun));
        ui.add_space(6.0);
        ui.label(format!(
            "{} {} is also used by {short} ({n} other{}). A change here changes it for {} too.",
            title(a.kind),
            a.loaded.id,
            if n == 1 { "" } else { "s" },
            if n == 1 { "it" } else { "all of them" },
        ))
        .on_hover_text(hover);
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            let all = egui::Button::new(
                egui::RichText::new(format!("Change it for all {}", n + 1)).color(egui::Color32::BLACK),
            )
            .fill(egui::Color32::WHITE);
            if ui.add(all).clicked() {
                a.choice = Choice::All;
            }
            if ui
                .button(format!("Just for {}", v.name))
                .on_hover_text(format!("Save makes a copy under a new id that only this {} uses", v.noun()))
                .clicked()
            {
                a.choice = Choice::Own;
            }
            if ui.button("Cancel").on_hover_text("Put the change back").clicked() {
                a.edit = a.loaded.record.clone();
            }
        });
    });
}

/// What the line under a list's title says about whom it's shared with and what Save does.
fn shared_note(ui: &mut egui::Ui, a: &mut Attached, v: &Host) {
    if !a.shared(v.me()) {
        return;
    }
    let others = a.others(v.me());
    let (short, hover) = users_text(&others);
    match a.choice {
        Choice::Own => {
            ui.label(
                egui::RichText::new(format!("a copy just for {} is made on Save", v.name)).weak(),
            );
            if ui
                .small_button("Keep sharing")
                .on_hover_text(format!("Edit the list {short} use too"))
                .clicked()
            {
                a.choice = if a.changed() { Choice::All } else { Choice::Undecided };
            }
        }
        Choice::All if a.changed() => {
            ui.colored_label(WARN, format!("changes it for {} too", short)).on_hover_text(hover);
        }
        _ => {}
    }
}

/// The list's id 📋.
fn list_id(ui: &mut egui::Ui, kind: &'static ListKind, id: u32) {
    if id == 0 {
        return;
    }
    ui.label(egui::RichText::new(format!("#{id}")).monospace().weak());
    copy_icon(ui, (kind.key, id), id.to_string());
}

/// A list's header: **Custom** (its own list, the default) │ **Same as …** (another
/// creature's), who it's shared with, its id. Returns what was picked.
fn source(
    ui: &mut egui::Ui,
    inl: &mut Inline,
    kind: &'static ListKind,
    current: u32,
    v: &Host,
) -> Option<Pick> {
    let a = inl.lists.iter().position(|a| a.kind.key == kind.key);
    let same = a.is_some_and(|i| {
        let a = &inl.lists[i];
        a.shared(v.me()) && a.choice != Choice::Own
    });
    let mut pick = None;
    if ui
        .selectable_label(!same, "Custom")
        .on_hover_text(format!("Its own list: only this {} uses it", v.noun()))
        .clicked()
        && same
    {
        pick = Some(Pick::Custom);
    }
    let who = a.filter(|_| same).map(|i| users_text(&inl.lists[i].others(v.me())).0);
    if let Some(id) = same_as_menu(ui, kind, current, who.as_deref(), v) {
        pick = Some(Pick::Same(id));
    }
    if let Some(i) = a {
        shared_note(ui, &mut inl.lists[i], v);
    }
    list_id(ui, kind, current);
    pick
}

/// What a list's header asked for.
enum Pick {
    /// Its own copy (made on Save).
    Custom,
    /// Use this list instead.
    Same(u32),
}

/// Applies a header's pick: Custom makes the shared list its own on Save; Same as points the
/// record at that list (read next frame).
fn apply(pick: Pick, q: &mut Row, inl: &mut Inline, kind: &'static ListKind, col: &str) {
    match pick {
        Pick::Custom => {
            if let Some(a) = inl.lists.iter_mut().find(|a| a.kind.key == kind.key) {
                a.choice = Choice::Own;
            }
        }
        Pick::Same(id) => {
            set_int(q, col, id as i64);
            inl.drop_kind(kind);
            if kind.layout == lists::Layout::Gossip {
                inl.trail.clear();
            }
        }
    }
}

/// With no list yet, an empty one of its own to fill (made on Save when it has rows).
fn want_empty(q: &Row, inl: &mut Inline, kind: &'static ListKind, col: &str) {
    if int(q, col) == 0
        && inl.get(kind).is_none()
        && !inl.want.iter().any(|k| k.key == kind.key)
    {
        inl.want.push(kind);
    }
}

/// "Same as …": a searchable menu of the kind's lists by who uses them; returns the id picked.
fn same_as_menu(
    ui: &mut egui::Ui,
    kind: &'static ListKind,
    current: u32,
    selected_as: Option<&str>,
    v: &Host,
) -> Option<u32> {
    let mut picked = None;
    let search_id = egui::Id::new(("forge_same_as", kind.key));
    let text = match selected_as {
        Some(who) => egui::RichText::new(format!("Same as {who} ⏷")).strong().underline(),
        None => egui::RichText::new("Same as …"),
    };
    ui.menu_button(text, |ui| {
        let mut q: String = ui.data(|d| d.get_temp(search_id)).unwrap_or_default();
        let r = ui.add(
            egui::TextEdit::singleline(&mut q)
                .hint_text("Who uses it, or the id")
                .desired_width(280.0),
        );
        r.request_focus();
        match v.indexes.get(kind.key) {
            None => {
                ui.label("Reading the lists…");
            }
            Some(all) => {
                let ql = q.trim().to_lowercase();
                let number = ql.parse::<u32>().ok();
                fields::scroll().max_height(300.0).show(ui, |ui| {
                    let mut shown = 0;
                    for s in all.iter() {
                        if s.id == current
                            || !(ql.is_empty() || Some(s.id) == number || s.names_lc.contains(&ql))
                        {
                            continue;
                        }
                        if ui.button(summary_text(s)).clicked() {
                            picked = Some(s.id);
                            ui.close();
                        }
                        shown += 1;
                        if shown >= 60 {
                            break;
                        }
                    }
                    if shown == 0 {
                        ui.label(egui::RichText::new("None found").weak());
                    }
                });
            }
        }
        ui.data_mut(|d| d.insert_temp(search_id, q));
    })
    .response
    .on_hover_text("Use another one's list (changes to it reach both)");
    picked
}

fn summary_text(s: &ListSummary) -> String {
    let who = match s.users {
        0 => "unused".to_string(),
        1 => s.first.clone(),
        n => format!("{} +{}", s.first, n - 1),
    };
    let rows = if s.rows == 1 { "1 row".to_string() } else { format!("{} rows", s.rows) };
    format!("{who} · {rows} · #{}", s.id)
}

/// Drops: kill, pickpocket and skinning loot (each a list box, empty = drops nothing), its
/// money.
pub(crate) fn drops(
    ui: &mut egui::Ui,
    q: &mut Row,
    v: &View,
    inl: &mut Inline,
) {
    heading(ui, "Drops", None);
    let host = v.host();
    // Kill loot: this creature's rank (as edited) for Suggest.
    let rank = int(q, "rank").clamp(0, 255) as u8;
    for (kind, label) in DROPS {
        let col = kind.column.unwrap_or_default();
        let rank = (kind.key == lists::LOOT.key).then_some(rank);
        ui.push_id(kind.key, |ui| loot_box(ui, q, &host, inl, kind, col, label, rank));
    }
    facets::grid(ui, "loot_money", |ui| {
        facets::label(
            ui,
            "Money",
            "Money its corpse drops, picked at random between the two amounts. 0 = none.",
        );
        facets::value(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                fields::money(ui, q, "gold_min", v.range("gold_min"));
                ui.label("to");
                fields::money(ui, q, "gold_max", v.range("gold_max"));
            });
        });
        ui.label("");
        ui.end_row();
    });
    if int(q, "gold_max") < int(q, "gold_min") {
        let m = int(q, "gold_min");
        set_int(q, "gold_max", m);
    }
    end_section(ui);
}

/// A loot list's box, edited in place: `col` = the record's column naming it; `rank` = the
/// rank of the creature dropping it (Suggest), if it's a creature's kill loot.
#[allow(clippy::too_many_arguments)]
pub(crate) fn loot_box(
    ui: &mut egui::Ui,
    q: &mut Row,
    v: &Host,
    inl: &mut Inline,
    kind: &'static ListKind,
    col: &str,
    label: &str,
    rank: Option<u8>,
) {
    let current = int(q, col).max(0) as u32;
    want_empty(q, inl, kind, col);
    let Some(i) = inl.lists.iter().position(|a| a.kind.key == kind.key) else {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(format!("{label}: reading…")).weak());
        });
        return;
    };
    if inl.lists[i].needs_choice(v.me()) {
        shared_prompt(ui, &mut inl.lists[i], v);
    }
    let refs = v.indexes.get(lists::REFERENCE.key).map(|a| a.as_ref());
    let mut open = None;
    let mut pick = None;
    {
        // The header borrows the lists apart from the one being drawn: take it out meanwhile.
        let mut a = inl.lists.remove(i);
        let names = crate::list_editor::Names {
            items: v.items,
            open_item: v.open_item,
            cat: v.cat,
            refs: &a.loaded.references,
            list_names: v.list_names,
            loot: v.loot,
            rank,
        };
        let id = a.loaded.id;
        let mut search = std::mem::take(&mut inl.ref_search);
        let shared = a.shared(v.me()) && a.choice != Choice::Own;
        let others = users_text(&a.others(v.me())).0;
        let by_entry = col == lists::BY_ENTRY;
        let header = |ui: &mut egui::Ui| {
            pick = header_for(ui, kind, current, shared, &others, by_entry, v);
        };
        let shown = inl.open_under((kind.key, id));
        crate::list_editor::loot(ui, &mut a.edit, kind, id, &names, refs, &mut search, &mut open, &shown, label, header);
        inl.ref_search = search;
        inl.lists.insert(i, a);
        if let Some(r) = open {
            inl.toggle_ref((kind.key, id), r);
        }
        ref_boxes(ui, inl, v, (kind.key, id), 1);
    }
    if let Some(p) = pick {
        apply(p, q, inl, kind, col);
    }
}

impl Inline {
    /// The shared drop lists shown open under the list `parent`.
    fn open_under(&self, parent: (&'static str, u32)) -> Vec<u32> {
        self.open_refs.iter().filter(|(p, _)| *p == parent).map(|(_, r)| *r).collect()
    }

    /// Opens (reads) or hides a shared drop list under the list `parent`.
    fn toggle_ref(&mut self, parent: (&'static str, u32), r: u32) {
        if let Some(at) = self.open_refs.iter().position(|x| *x == (parent, r)) {
            self.open_refs.remove(at);
        } else {
            self.open_refs.push((parent, r));
            self.want_nested(&lists::REFERENCE, r, parent);
        }
    }
}

/// The shared drop lists open under the list `parent`, each a loot box of its own, indented
/// (and those open under them, a few levels deep).
fn ref_boxes(ui: &mut egui::Ui, inl: &mut Inline, v: &Host, parent: (&'static str, u32), depth: usize) {
    let refs_index = v.indexes.get(lists::REFERENCE.key).map(|a| a.as_ref());
    for r in inl.open_under(parent) {
        inl.want_nested(&lists::REFERENCE, r, parent);
        ui.indent(("forge_ref_box", parent, r), |ui| {
            let Some(j) = inl.nested_at(lists::REFERENCE.key, r) else {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(format!("{}: reading…", lists::list_title(v.list_names, &lists::REFERENCE, r))).weak());
                });
                return;
            };
            if inl.nested_needs_choice(&inl.nested[j]) {
                let can_own = !inl.reaches_others(inl.nested[j].parent);
                nested_prompt(ui, &mut inl.nested[j], can_own, v);
            }
            let mut n = inl.nested.remove(j);
            let title = lists::list_title(v.list_names, &lists::REFERENCE, r);
            let suggest = crate::list_editor::suggested_name(&n.a.loaded);
            let mut name_edit = std::mem::take(&mut inl.name_edit);
            let mut rename = None;
            let mut keep_sharing = false;
            let mut open = None;
            {
                let names = crate::list_editor::Names {
                    items: v.items,
                    open_item: v.open_item,
                    cat: v.cat,
                    refs: &n.a.loaded.references,
                    list_names: v.list_names,
                    loot: v.loot,
                    rank: None,
                };
                let (short, hover) = users_text(&n.others());
                let shared_with = !n.others().is_empty();
                let copying = n.a.choice == Choice::Own;
                let changed = n.a.changed();
                let header = |ui: &mut egui::Ui| {
                    ui.label(egui::RichText::new(format!("#{r}")).monospace().weak());
                    copy_icon(ui, ("forge_ref_id", r), r.to_string());
                    if !copying {
                        rename = crate::list_editor::name_button(ui, &mut name_edit, v.list_names, r, &suggest);
                    }
                    if copying {
                        ui.label(egui::RichText::new(format!("a copy just for {} is made on Save", v.name)).weak());
                        if ui.small_button("Keep sharing").clicked() {
                            keep_sharing = true;
                        }
                    } else if shared_with {
                        let text = if changed { format!("changes it for {short} too") } else { format!("also rolled by {short}") };
                        let color = if changed { WARN } else { ui.visuals().weak_text_color() };
                        ui.colored_label(color, text).on_hover_text(hover);
                    }
                };
                let shown = if depth < 4 { inl.open_under((lists::REFERENCE.key, r)) } else { Vec::new() };
                let mut search = std::mem::take(&mut inl.ref_search);
                crate::list_editor::loot(
                    ui,
                    &mut n.a.edit,
                    &lists::REFERENCE,
                    r,
                    &names,
                    refs_index,
                    &mut search,
                    &mut open,
                    &shown,
                    &title,
                    header,
                );
                inl.ref_search = search;
            }
            if keep_sharing {
                n.a.choice = if n.a.changed() { Choice::All } else { Choice::Undecided };
            }
            inl.name_edit = name_edit;
            if let Some(x) = rename {
                inl.renames.push(x);
            }
            inl.nested.insert(j, n);
            if let Some(x) = open {
                if depth < 4 {
                    inl.toggle_ref((lists::REFERENCE.key, r), x);
                }
            }
            if depth < 4 {
                ref_boxes(ui, inl, v, (lists::REFERENCE.key, r), depth + 1);
            }
        });
    }
}

/// The first change to a list opened inside another, when others use it (or the list it's in
/// is shared): **Change it for all** (white), **Just for <Name>** (a copy the list it's in
/// points at, made on Save; only when that list is this record's own) or **Cancel**.
fn nested_prompt(ui: &mut egui::Ui, n: &mut Nested, can_own: bool, v: &Host) {
    let others = n.others();
    let (short, hover) = users_text(&others);
    let what = nested_title(n);
    let ctx = ui.ctx().clone();
    let id = egui::Id::new(("forge_nested_shared", n.a.kind.key, n.a.loaded.id));
    if crate::esc::closes(&ctx, id) {
        n.a.edit = n.a.loaded.record.clone();
        return;
    }
    let mut choice = None;
    let mut cancel = false;
    egui::Modal::new(id).show(&ctx, |ui| {
        ui.set_width(480.0);
        ui.heading(format!("Change a shared {}?", n.a.kind.noun));
        ui.add_space(6.0);
        if others.is_empty() {
            ui.label(format!("{what} sits inside a list other {}s use too: a change here reaches them.", v.noun()));
        } else {
            ui.label(format!("{what} is also used by {short}. A change here changes it for them too."))
                .on_hover_text(hover);
        }
        if !can_own {
            ui.label(
                egui::RichText::new(format!(
                    "To change it just for {}, first make the list it's in its own (Custom).",
                    v.name
                ))
                .weak(),
            );
        }
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            let all = egui::Button::new(egui::RichText::new("Change it for all").color(egui::Color32::BLACK))
                .fill(egui::Color32::WHITE);
            if ui.add(all).clicked() {
                choice = Some(Choice::All);
            }
            if can_own
                && ui
                    .button(format!("Just for {}", v.name))
                    .on_hover_text("Save makes a copy under a new id, used only from here")
                    .clicked()
            {
                choice = Some(Choice::Own);
            }
            if ui.button("Cancel").on_hover_text("Put the change back").clicked() {
                cancel = true;
            }
        });
    });
    if let Some(c) = choice {
        n.a.choice = c;
    }
    if cancel {
        n.a.edit = n.a.loaded.record.clone();
    }
}

/// The header of a list box whose list is out of `Inline` while drawn: Custom │ Same as … │ id.
/// A list owned by the entry itself (`by_entry`: an item's contents) is only ever its own: just
/// the id.
#[allow(clippy::too_many_arguments)]
fn header_for(
    ui: &mut egui::Ui,
    kind: &'static ListKind,
    current: u32,
    shared: bool,
    others: &str,
    by_entry: bool,
    v: &Host,
) -> Option<Pick> {
    let mut pick = None;
    if by_entry {
        ui.label(egui::RichText::new(format!("#{current}")).monospace().weak())
            .on_hover_text(format!("Its own {}, kept under its entry", kind.noun));
        copy_icon(ui, (kind.key, current), current.to_string());
        return None;
    }
    if ui
        .selectable_label(!shared, "Custom")
        .on_hover_text(format!(
            "Its own list: only this {} uses it (a shared one is copied on Save)",
            v.noun()
        ))
        .clicked()
        && shared
    {
        pick = Some(Pick::Custom);
    }
    if let Some(id) = same_as_menu(ui, kind, current, shared.then_some(others), v) {
        pick = Some(Pick::Same(id));
    }
    if current != 0 {
        ui.label(egui::RichText::new(format!("#{current}")).monospace().weak());
        copy_icon(ui, (kind.key, current), current.to_string());
    }
    pick
}

/// Fight's weapons: main hand, off hand and ranged as item pickers (an equipment set of one
/// row), in a box with Custom │ Same as …. A set of several rows (a spawn picks one) goes to the
/// list editor.
pub(crate) fn weapons(ui: &mut egui::Ui, q: &mut Row, cv: &View, inl: &mut Inline) {
    let host = cv.host();
    let v = &host;
    let kind = &lists::EQUIPMENT;
    let col = kind.column.unwrap_or_default();
    let current = int(q, col).max(0) as u32;
    want_empty(q, inl, kind, col);
    let mut pick = None;
    ui.add_space(6.0);
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Weapons").strong());
                crate::help::mark(
                    ui,
                    "What it holds (a weapon set, creature_equip_template). Only the kind of item \
                     counts on the server, never its stats: a weapon in the off hand makes it \
                     dual-wield (off hand at half damage); a main-hand weapon lets players disarm \
                     it. Custom = its own set; Same as … = another creature's, shared.",
                );
                pick = source(ui, inl, kind, current, v);
            });
            ui.separator();
            let Some(i) = inl.lists.iter().position(|a| a.kind.key == kind.key) else {
                ui.label(egui::RichText::new("Reading…").weak());
                return;
            };
            let a = &mut inl.lists[i];
            if a.needs_choice(v.me()) {
                shared_prompt(ui, a, v);
            }
            let n = a.rows().len();
            if n > 1 {
                ui.label(format!(
                    "One of {n} weapon sets (each spawn picks one by chance): ✏ List editor edits them"
                ));
                return;
            }
            let id = a.loaded.id;
            let template = a.edit.new_row(kind.table, &[]);
            let rows = a.edit.rows_mut(kind.table);
            let mut scratch = match rows.first() {
                Some(r) => r.clone(),
                None => match template {
                    Some(mut r) => {
                        set_int(&mut r, kind.id_column, id as i64);
                        r
                    }
                    None => return,
                },
            };
            let mut changed = false;
            facets::grid(ui, "weapons", |ui| {
                for (c, name, help) in [
                    ("item1", "Main hand", "The item in its right hand. A weapon here lets players disarm it. 0 = empty-handed."),
                    ("item2", "Off hand", "The item in its left hand: a shield, an off-hand item or a weapon. A weapon here makes it dual-wield. 0 = empty."),
                    ("item3", "Ranged", "A bow, gun, crossbow or thrown weapon, shown on its back. 0 = none."),
                ] {
                    facets::label(ui, name, help);
                    facets::value(ui, |ui| {
                        ui.horizontal(|ui| {
                            changed |= fields::id(ui, &format!("weapon_{c}"), &mut scratch, c, v.items, 1);
                            if fields::open_item(ui, int(&scratch, c), v.items) {
                                v.open_item.set(Some(int(&scratch, c) as u32));
                            }
                        });
                    });
                    ui.label("");
                    ui.end_row();
                }
            });
            if changed {
                let empty = (1..=3).all(|k| int(&scratch, &format!("item{k}")) == 0);
                if empty {
                    rows.clear();
                } else if rows.is_empty() {
                    rows.push(scratch);
                } else {
                    rows[0] = scratch;
                }
            }
        });
    if let Some(p) = pick {
        apply(p, q, inl, kind, col);
    }
}

/// The lists Drops or Look need named, read once (`None` until they come).
pub(crate) fn indexes(db: &mut Db, keys: &[&'static str]) -> HashMap<&'static str, Arc<Vec<ListSummary>>> {
    keys.iter()
        .filter_map(|k| db.list_index(k).map(|l| (*k, l)))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Sells and Teaches.

/// A creature's vendor or trainer lists: its own rows (by its entry) and the shared list it
/// names. One box shows them: **Custom** = its own rows (the id shown is its entry),
/// **Same as …** = a shared list. A creature with both gets a second box ("Also sells").
pub(crate) struct Trade {
    pub(crate) own: &'static ListKind,
    pub(crate) shared: &'static ListKind,
    heading: &'static str,
    also: &'static str,
    help: &'static str,
    also_help: &'static str,
    /// The `npc_flags` bit that makes it one (Vendor, Trainer).
    flag: i64,
    /// "items", "spells".
    things: &'static str,
    /// "sell", "teach".
    verb: &'static str,
}

pub(crate) const SELLS: Trade = Trade {
    own: &lists::VENDOR,
    shared: &lists::VENDOR_TEMPLATE,
    heading: "Sells",
    also: "Also sells",
    help: "What it sells, in the order its window shows them. Custom = its own items (npc_vendor rows under its entry); Same as … = a list it shares with other vendors (npc_vendor_template): a change to a shared list asks whether it's for all of them or just this one. Picking another vendor's own items makes them a shared list both use, on Save.",
    also_help: "A shared vendor list (npc_vendor_template) it sells after its own items. Same as … picks another; 🗑 stops using it.",
    flag: 0x4,
    things: "items",
    verb: "sell",
};

pub(crate) const TEACHES: Trade = Trade {
    own: &lists::TRAINER,
    shared: &lists::TRAINER_TEMPLATE,
    heading: "Teaches",
    also: "Also teaches",
    help: "The spells it teaches. Custom = its own spells (npc_trainer rows under its entry); Same as … = a list it shares with other trainers (npc_trainer_template): a change to a shared list asks whether it's for all of them or just this one. Picking another trainer's own spells makes them a shared list both use, on Save.",
    also_help: "A shared trainer list (npc_trainer_template) it teaches as well as its own spells. Same as … picks another; 🗑 stops using it.",
    flag: 0x10,
    things: "spells",
    verb: "teach",
};

const TRADES: [&Trade; 2] = [&SELLS, &TEACHES];

/// What a Sells/Teaches header asked for.
enum TradePick {
    /// Its own rows.
    Custom,
    /// That shared list.
    Shared(u32),
    /// That creature's own rows (made a shared list on Save).
    Theirs(u32),
    /// Stop using the shared list (the "Also" box's 🗑).
    Drop,
}

/// Sells or Teaches, shown for a vendor (trainer) or one with something to sell (teach); `top`
/// draws what comes first (what kind of trainer it is).
pub(crate) fn trade(
    ui: &mut egui::Ui,
    q: &mut Row,
    cv: &View,
    inl: &mut Inline,
    t: &Trade,
    top: impl FnOnce(&mut egui::Ui, &mut Row),
) {
    let host = cv.host();
    let v = &host;
    let col = t.shared.column.unwrap_or_default();
    let shared_id = int(q, col).max(0) as u32;
    let promoting = inl.promote.iter().find(|p| p.0 == t.shared.key).copied();
    let own_rows = inl.rows(t.own);
    if int(q, "npc_flags") & t.flag == 0 && shared_id == 0 && own_rows == 0 && promoting.is_none() {
        return;
    }
    heading(ui, t.heading, None);
    top(ui, q);
    ui.push_id(t.heading, |ui| {
        let Some(oi) = inl.lists.iter().position(|a| a.kind.key == t.own.key) else {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(format!("{}: reading…", t.heading)).weak());
            });
            return;
        };
        let names_refs = HashMap::new();
        let names = crate::list_editor::Names {
            items: v.items,
            open_item: v.open_item,
            cat: v.cat,
            refs: &names_refs,
            list_names: v.list_names,
            loot: None,
            rank: None,
        };
        let mut pick = None;
        if let Some((_, from, _)) = promoting {
            // "Same as" another creature's own rows, not saved yet.
            let summary = v.indexes.get(t.own.key).and_then(|all| all.iter().find(|s| s.id == from).cloned());
            let who = summary.as_ref().map_or_else(|| format!("creature {from}"), |s| s.first.clone());
            let rows = summary.as_ref().map_or(0, |s| s.rows);
            egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(t.heading).strong());
                    crate::help::mark(ui, t.help);
                    pick = trade_header(ui, t, 0, Some(&who), false, v);
                });
                ui.separator();
                ui.label(
                    egui::RichText::new(format!(
                        "On Save, {who}'s {rows} {} become a shared list that both {}.",
                        t.things, t.verb
                    ))
                    .weak(),
                );
            });
        } else if shared_id == 0 || own_rows > 0 {
            // Its own rows (Custom).
            let mut a = inl.lists.remove(oi);
            let entry = a.loaded.id;
            let shown_id = if a.rows().is_empty() { 0 } else { entry };
            let header = |ui: &mut egui::Ui| {
                pick = trade_header(ui, t, shown_id, None, false, v);
            };
            trade_rows(ui, &mut a, &names, t.heading, t.help, header);
            inl.lists.insert(oi, a);
            if shared_id != 0 {
                let also = shared_box(ui, inl, t, t.also, t.also_help, true, &names, v);
                if also.is_some() {
                    pick = also;
                }
            }
        } else if let Some(p) = shared_box(ui, inl, t, t.heading, t.help, false, &names, v) {
            pick = Some(p);
        }
        // "Just for <Name>" on the one box showing a shared list: it becomes its own rows.
        if shared_id != 0 && own_rows == 0 && promoting.is_none() {
            if let Some(si) = inl.lists.iter().position(|a| a.kind.key == t.shared.key) {
                if inl.lists[si].choice == Choice::Own && inl.lists[si].shared(v.me()) {
                    pick = Some(TradePick::Custom);
                }
            }
        }
        if let Some(p) = pick {
            apply_trade(p, q, inl, t, col, v.entry);
        }
    });
    end_section(ui);
}

/// The shared list's box (the only box, or `also` the second one); returns what its header
/// asked for. Reading it: a placeholder.
#[allow(clippy::too_many_arguments)]
fn shared_box(
    ui: &mut egui::Ui,
    inl: &mut Inline,
    t: &Trade,
    title: &str,
    help: &str,
    also: bool,
    names: &crate::list_editor::Names,
    v: &Host,
) -> Option<TradePick> {
    let Some(si) = inl.lists.iter().position(|a| a.kind.key == t.shared.key) else {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(format!("{title}: reading…")).weak());
        });
        return None;
    };
    if inl.lists[si].needs_choice(v.me()) {
        shared_prompt(ui, &mut inl.lists[si], v);
    }
    let mut a = inl.lists.remove(si);
    let id = a.loaded.id;
    let shared = a.shared(v.me()) && a.choice != Choice::Own;
    let others = users_text(&a.others(v.me())).0;
    let mut pick = None;
    let copying = a.choice == Choice::Own && a.shared(v.me());
    {
        let header = |ui: &mut egui::Ui| {
            pick = trade_header(ui, t, id, shared.then_some(others.as_str()), also, v);
            if also && copying {
                ui.label(egui::RichText::new(format!("a copy just for {} is made on Save", v.name)).weak());
            }
        };
        trade_rows(ui, &mut a, names, title, help, header);
    }
    inl.lists.insert(si, a);
    pick
}

/// The rows of a vendor or trainer list as its list box.
fn trade_rows(
    ui: &mut egui::Ui,
    a: &mut Attached,
    names: &crate::list_editor::Names,
    title: &str,
    help: &str,
    header: impl FnOnce(&mut egui::Ui),
) {
    let id = a.loaded.id;
    match a.kind.layout {
        lists::Layout::Trainer => crate::list_editor::trainer_box(ui, &mut a.edit, a.kind, id, names, title, help, header),
        _ => crate::list_editor::vendor_box(ui, &mut a.edit, a.kind, id, names, title, help, header),
    }
}

/// A Sells/Teaches header: **Custom** │ **Same as …** │ the id 📋 (`id` 0: none shown).
/// `same_as` = who it's the same as (Same as is then the one picked); `also` = the second box
/// (a 🗑 to stop using the shared list instead of Custom).
fn trade_header(
    ui: &mut egui::Ui,
    t: &Trade,
    id: u32,
    same_as: Option<&str>,
    also: bool,
    v: &Host,
) -> Option<TradePick> {
    let mut pick = None;
    if !also
        && ui
            .selectable_label(same_as.is_none(), "Custom")
            .on_hover_text(format!(
                "Its own {}: only this creature {}s them (a shared list's are copied in)",
                t.things, t.verb
            ))
            .clicked()
        && same_as.is_some()
    {
        pick = Some(TradePick::Custom);
    }
    if let Some(p) = trade_same_as(ui, t, id, same_as, v) {
        pick = Some(p);
    }
    if id != 0 {
        ui.label(egui::RichText::new(format!("#{id}")).monospace().weak());
        copy_icon(ui, (t.heading, id), id.to_string());
    }
    if also && ui.small_button("🗑").on_hover_text("Stop using this shared list").clicked() {
        pick = Some(TradePick::Drop);
    }
    pick
}

/// "Same as …" for vendors and trainers: the shared lists, then other creatures' own rows.
fn trade_same_as(
    ui: &mut egui::Ui,
    t: &Trade,
    current: u32,
    selected_as: Option<&str>,
    v: &Host,
) -> Option<TradePick> {
    let mut picked = None;
    let search_id = egui::Id::new(("forge_same_as", t.shared.key));
    let text = match selected_as {
        Some(who) => egui::RichText::new(format!("Same as {who} ⏷")).strong().underline(),
        None => egui::RichText::new("Same as …"),
    };
    ui.menu_button(text, |ui| {
        let mut q: String = ui.data(|d| d.get_temp(search_id)).unwrap_or_default();
        let r = ui.add(
            egui::TextEdit::singleline(&mut q)
                .hint_text("Who uses it, or the id")
                .desired_width(280.0),
        );
        r.request_focus();
        let (Some(shared), Some(own)) = (v.indexes.get(t.shared.key), v.indexes.get(t.own.key)) else {
            ui.label("Reading the lists…");
            ui.data_mut(|d| d.insert_temp(search_id, q));
            return;
        };
        let ql = q.trim().to_lowercase();
        let number = ql.parse::<u32>().ok();
        let fits = |s: &ListSummary| ql.is_empty() || Some(s.id) == number || s.names_lc.contains(&ql);
        fields::scroll().max_height(300.0).show(ui, |ui| {
            let mut shown = 0;
            for s in shared.iter().filter(|s| s.id != current && fits(s)) {
                if ui.button(summary_text(s)).on_hover_text("A shared list").clicked() {
                    picked = Some(TradePick::Shared(s.id));
                    ui.close();
                }
                shown += 1;
                if shown >= 40 {
                    break;
                }
            }
            for s in own.iter().filter(|s| s.id != v.entry && s.rows > 0 && fits(s)) {
                if ui
                    .button(format!("{} · {} {} · its own", s.first, s.rows, t.things))
                    .on_hover_text(format!(
                        "On Save its {} become a shared list that both {}",
                        t.things, t.verb
                    ))
                    .clicked()
                {
                    picked = Some(TradePick::Theirs(s.id));
                    ui.close();
                }
                shown += 1;
                if shown >= 80 {
                    break;
                }
            }
            if shown == 0 {
                ui.label(egui::RichText::new("None found").weak());
            }
        });
        ui.data_mut(|d| d.insert_temp(search_id, q));
    })
    .response
    .on_hover_text(format!("{} what another {} does (changes to it reach both)", capital(t.verb), if t.verb == "sell" { "vendor" } else { "trainer" }));
    picked
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// Applies a Sells/Teaches pick. Its own rows are replaced by a shared list it picks (they go
/// on Save); Custom takes a shared list's rows in as its own (or undoes a pending "Same as"
/// another creature's own rows).
fn apply_trade(p: TradePick, q: &mut Row, inl: &mut Inline, t: &Trade, col: &str, entry: u32) {
    let clear_own = |inl: &mut Inline| {
        if let Some(a) = inl.lists.iter_mut().find(|a| a.kind.key == t.own.key) {
            a.edit.rows_mut(t.own.table).clear();
        }
    };
    match p {
        TradePick::Shared(id) => {
            if let Some(at) = inl.promote.iter().position(|x| x.0 == t.shared.key) {
                inl.promote.remove(at);
            }
            clear_own(inl);
            set_int(q, col, id as i64);
            inl.drop_kind(t.shared);
        }
        TradePick::Theirs(from) => {
            inl.promote.retain(|x| x.0 != t.shared.key);
            inl.promote.push((t.shared.key, from, int(q, col)));
            clear_own(inl);
            set_int(q, col, 0);
            inl.drop_kind(t.shared);
        }
        TradePick::Drop => {
            set_int(q, col, 0);
            inl.drop_kind(t.shared);
        }
        TradePick::Custom => {
            if let Some(at) = inl.promote.iter().position(|x| x.0 == t.shared.key) {
                // Back to what it had.
                let (_, _, before) = inl.promote.remove(at);
                set_int(q, col, before);
                if let Some(a) = inl.lists.iter_mut().find(|a| a.kind.key == t.own.key) {
                    a.edit = a.loaded.record.clone();
                }
                return;
            }
            // The shared list's rows (as edited) become its own.
            let Some(rows) = inl.get(t.shared).map(|a| a.rows().to_vec()) else { return };
            if let Some(a) = inl.lists.iter_mut().find(|a| a.kind.key == t.own.key) {
                *a.edit.rows_mut(t.own.table) = rows
                    .into_iter()
                    .map(|mut r| {
                        set_int(&mut r, t.own.id_column, entry as i64);
                        r
                    })
                    .collect();
            }
            set_int(q, col, 0);
            inl.drop_kind(t.shared);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Spell list and AI events.

const SPELLS_HELP: &str = "The spells it casts in combat, tried in this order about every 1.2 s: the first one ready is cast (creature_spells). Chance, target and timers per spell; times are seconds. Custom = its own list; Same as … = another creature's, shared (a change then asks whether it's for all of them or just this one).";

/// Fight's spell list: a box with Custom │ Same as …, a spell per row.
pub(crate) fn spell_list(ui: &mut egui::Ui, q: &mut Row, cv: &View, inl: &mut Inline) {
    let host = cv.host();
    let v = &host;
    let kind = &lists::SPELLS;
    let col = kind.column.unwrap_or_default();
    let current = int(q, col).max(0) as u32;
    want_empty(q, inl, kind, col);
    let Some(i) = inl.lists.iter().position(|a| a.kind.key == kind.key) else {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("Spell list: reading…").weak());
        });
        return;
    };
    if inl.lists[i].needs_choice(v.me()) {
        shared_prompt(ui, &mut inl.lists[i], v);
    }
    let mut pick = None;
    {
        let mut a = inl.lists.remove(i);
        let shared = a.shared(v.me()) && a.choice != Choice::Own;
        let others = users_text(&a.others(v.me())).0;
        let Attached { edit, loaded, .. } = &mut a;
        let header = |ui: &mut egui::Ui| {
            pick = header_for(ui, kind, current, shared, &others, false, v);
        };
        crate::list_spells::spells_box(
            ui,
            edit,
            loaded.id,
            &v.cat.spells,
            &loaded.scripts,
            v.name,
            "Spell list",
            SPELLS_HELP,
            header,
        );
        inl.lists.insert(i, a);
    }
    if let Some(p) = pick {
        apply(p, q, inl, kind, col);
    }
}

const AI_HELP: &str = "What it does when something happens (EventAI, creature_ai_events): each event, when its moment comes, runs up to three scripts (creature_ai_scripts, read only here). They only run while its AI (above) is EventAI. Always its own, kept under its entry; times are seconds.";

/// Behaviour's AI events (its own, by entry): shown with EventAI, or when it has events.
pub(crate) fn ai_events(ui: &mut egui::Ui, q: &mut Row, cv: &View, inl: &mut Inline) {
    let host = cv.host();
    let v = &host;
    let kind = &lists::AI_EVENTS;
    let event_ai = crate::record::text(q, "ai_name") == "EventAI";
    let Some(i) = inl.lists.iter().position(|a| a.kind.key == kind.key) else {
        if event_ai {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("AI events: reading…").weak());
            });
        }
        return;
    };
    let has = !inl.lists[i].rows().is_empty();
    if !event_ai && !has && !inl.lists[i].changed() {
        return;
    }
    let mut use_event_ai = false;
    {
        let mut a = inl.lists.remove(i);
        let Attached { edit, loaded, .. } = &mut a;
        if let Some(info) = &loaded.ai {
            let id = loaded.id;
            let header = |ui: &mut egui::Ui| {
                if has {
                    ui.label(egui::RichText::new(format!("#{id}")).monospace().weak())
                        .on_hover_text("Its own events, kept under its entry");
                    copy_icon(ui, (kind.key, id), id.to_string());
                }
                if !event_ai && has {
                    ui.colored_label(WARN, "they only run with EventAI");
                    if ui.small_button("Use EventAI").on_hover_text("Set its AI to EventAI").clicked() {
                        use_event_ai = true;
                    }
                }
            };
            crate::list_ai::events_box(
                ui,
                edit,
                id,
                info,
                &loaded.scripts,
                &v.cat.spells,
                v.name,
                "AI events",
                AI_HELP,
                header,
            );
        }
        inl.lists.insert(i, a);
    }
    if use_event_ai {
        crate::record::set_text(q, "ai_name", "EventAI");
    }
}

// ---------------------------------------------------------------------------------------------
// Gossip.

const GOSSIP_HELP: &str = "What it says when talked to (gossip_menu, gossip_menu_option): its greeting texts and the options under them. An option that opens another menu has ⏵: it steps into that menu here (⏴ Back returns). Custom = its own menu; Same as … = another one's, shared (a change then asks whether it's for all of them or just this one). A menu another menu opens may be shared too: its first change asks the same.";

/// Services' (a creature's) gossip: shown with the Gossip flag or a menu.
pub(crate) fn gossip(ui: &mut egui::Ui, q: &mut Row, cv: &View, inl: &mut Inline) {
    let show = int(q, "npc_flags") & 0x1 != 0 || int(q, "gossip_menu_id") != 0;
    let edited = inl.get(&lists::GOSSIP).is_some_and(|a| a.changed());
    if !show && !edited {
        return;
    }
    heading(ui, "Gossip", None);
    gossip_box(ui, q, &cv.host(), inl, "gossip_menu_id", true);
    end_section(ui);
}

/// The record's gossip menu (named by `col`), edited in place, and the menus its options open
/// as it steps into them ("Menu 1 › Menu 42", ⏴ Back). `show`: draw it even with none yet (an
/// empty one of its own to fill).
pub(crate) fn gossip_box(ui: &mut egui::Ui, q: &mut Row, v: &Host, inl: &mut Inline, col: &str, show: bool) {
    let kind = &lists::GOSSIP;
    let current = int(q, col).max(0) as u32;
    if show {
        want_empty(q, inl, kind, col);
    }
    let Some(i) = inl.lists.iter().position(|a| a.kind.key == kind.key) else {
        if show || current != 0 {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("Menu: reading…").weak());
            });
        }
        return;
    };
    let root = inl.lists[i].loaded.id;
    // The menus stepped into, each inside the one before (the first inside its own).
    let trail = inl.trail.clone();
    for (k, m) in trail.iter().enumerate() {
        let parent = if k == 0 { root } else { trail[k - 1] };
        inl.want_nested(kind, *m, (kind.key, parent));
    }
    if trail.is_empty() && inl.lists[i].needs_choice(v.me()) {
        shared_prompt(ui, &mut inl.lists[i], v);
    }
    let shown_nested = trail.last().and_then(|m| inl.nested_at(kind.key, *m));
    if let Some(j) = shown_nested {
        if inl.nested_needs_choice(&inl.nested[j]) {
            let can_own = !inl.reaches_others(inl.nested[j].parent);
            nested_prompt(ui, &mut inl.nested[j], can_own, v);
        }
    }
    let shared = inl.lists[i].shared(v.me()) && inl.lists[i].choice != Choice::Own;
    let others = users_text(&inl.lists[i].others(v.me())).0;
    let mut pick = None;
    let mut back = false;
    let mut open = None;
    let mut keep_sharing = false;
    let mut alloc = inl.alloc.unwrap_or_default();
    let mut locale = inl.locale;
    ui.add_space(6.0);
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Menu").strong());
                crate::help::mark(ui, GOSSIP_HELP);
                if trail.is_empty() {
                    pick = header_for(ui, kind, current, shared, &others, false, v);
                    return;
                }
                let crumbs: Vec<String> = std::iter::once(root).chain(trail.iter().copied()).map(|m| format!("Menu {m}")).collect();
                ui.label(egui::RichText::new(crumbs.join(" › ")).weak());
                if ui.small_button("⏴ Back").on_hover_text("Back to the menu before").clicked() {
                    back = true;
                }
                if let Some(m) = trail.last() {
                    copy_icon(ui, ("forge_gossip_menu", *m), m.to_string());
                }
                if let Some(j) = shown_nested {
                    let n = &inl.nested[j];
                    if n.a.choice == Choice::Own {
                        ui.label(egui::RichText::new(format!("a copy just for {} is made on Save", v.name)).weak());
                        if ui.small_button("Keep sharing").clicked() {
                            keep_sharing = true;
                        }
                    } else if !n.others().is_empty() {
                        let (short, hover) = users_text(&n.others());
                        let text = if n.a.changed() { format!("changes it for {short} too") } else { format!("also used by {short}") };
                        let color = if n.a.changed() { WARN } else { ui.visuals().weak_text_color() };
                        ui.colored_label(color, text).on_hover_text(hover);
                    }
                }
            });
            ui.separator();
            let draw = |ui: &mut egui::Ui, a: &mut Attached, alloc: &mut crate::list_gossip::Alloc, locale: &mut usize, open: &mut Option<u32>| {
                let empty = lists::owned_parts(a.kind).iter().all(|(t, _)| a.edit.rows(t).is_empty());
                let id = a.loaded.id;
                if empty {
                    ui.label(egui::RichText::new("Empty").weak());
                    if ui
                        .small_button("+ Add a greeting and a Goodbye")
                        .on_hover_text("\"Greetings, $N.\" and an option that closes the window")
                        .clicked()
                    {
                        crate::list_gossip::seed(&mut a.edit, id, alloc);
                    }
                    return;
                }
                if let Some(info) = &a.loaded.gossip {
                    crate::list_gossip::gossip(ui, &mut a.edit, id, info, alloc, locale, open);
                }
            };
            if trail.is_empty() {
                let mut a = inl.lists.remove(i);
                draw(ui, &mut a, &mut alloc, &mut locale, &mut open);
                inl.lists.insert(i, a);
            } else if let Some(j) = shown_nested {
                let mut n = inl.nested.remove(j);
                draw(ui, &mut n.a, &mut alloc, &mut locale, &mut open);
                inl.nested.insert(j, n);
            } else {
                ui.label(egui::RichText::new("Reading the menu…").weak());
            }
        });
    inl.alloc = Some(alloc);
    inl.locale = locale;
    if keep_sharing {
        if let Some(j) = shown_nested {
            let a = &mut inl.nested[j].a;
            a.choice = if a.changed() { Choice::All } else { Choice::Undecided };
        }
    }
    if back {
        inl.trail.pop();
    }
    if let Some(m) = open {
        let here = trail.last().copied().unwrap_or(root);
        if m != here && m != root && !trail.contains(&m) {
            inl.trail.push(m);
        }
    }
    if let Some(p) = pick {
        apply(p, q, inl, kind, col);
    }
}
