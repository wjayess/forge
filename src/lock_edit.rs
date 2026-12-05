//! The lock box: a lock (`Lock.dbc`) edited in place under a lock field, in the gameobject
//! editor (a chest's, a door's…) and the item editor (a lockbox's). One way to open it per row,
//! at most 8: a key item, or a lock type (Lockpicking, Herbalism, Mining, Open…) at a skill
//! value.
//!
//! Locks are a client table both sides read (VMaNGOS from its `dbc` folder), so a save writes
//! `Lock.dbc` into forge's patch and the server's copy ([`crate::display_dbc::file_items`]), in
//! the same history entry as the object or item. Many objects and items share a lock: the first
//! change to one others use asks **Change it for all** / **Just for <Name>** (a new lock id,
//! which the record then names). With no lock, **✚ New lock** makes one on Save.

use std::collections::HashMap;

use bevy_egui::egui;
use mysql::prelude::Queryable;
use mysql::Conn;

use crate::catalog::{Catalogs, LockCase, Lookup};
use crate::dbc_table::{id_of, DbcTable};
use crate::display_dbc::{self, LOCK};
use crate::history::{q, History, HistoryError, Item, Row};
use crate::record::{int, set_int, Record};
use crate::sandbox::SandboxSetup;

/// Ways to open one lock.
pub const CASES: usize = 8;
/// A way's `Type`: a key item.
const KEY: i64 = 1;
/// A way's `Type`: a lock type (`LockType.dbc`) at a skill value.
const SKILL: i64 = 2;

/// Who uses a lock: (what, entry, name), e.g. ("object", 2843, "Battered Chest").
pub type Users = Vec<(&'static str, u32, String)>;

/// A lock as an editor holds it.
#[derive(Default)]
pub struct LockEdit {
    /// The lock read (0 = none).
    id: u32,
    /// ✚ New lock was clicked: `edit` is a lock that doesn't exist yet.
    new: bool,
    loaded: Option<Row>,
    edit: Option<Row>,
    /// [`crate::db::Db::lock_gen`] when read: a changed table is read again (no edits).
    gen: u64,
    /// Others use it and it changed: `Some(true)` = a new lock just for this record,
    /// `Some(false)` = change it for all.
    pub choice: Option<bool>,
    /// Who uses it (this record included), once read.
    users: Option<Users>,
    /// The lock id names no row of the table.
    missing: bool,
}

/// What a save carries for the worker.
#[derive(Clone, Debug)]
pub struct LockSave {
    /// The lock's row as edited (its id is the old lock's, or 0 for a new one).
    pub row: Row,
    /// It gets a new id (a new lock, or a copy just for this record): `table`'s row `at`
    /// then names it in `column`.
    pub copy: bool,
    pub table: &'static str,
    pub at: usize,
    pub column: String,
}

impl LockEdit {
    /// Read again next frame (a record loaded or reverted).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn dirty(&self) -> bool {
        self.new || self.edit != self.loaded
    }

    fn others(&self, owner: (&str, u32)) -> usize {
        self.users
            .as_ref()
            .map_or(0, |u| u.iter().filter(|(k, e, _)| (*k, *e) != owner).count())
    }

    fn shared_changed(&self, owner: (&str, u32)) -> bool {
        !self.new && self.edit != self.loaded && self.others(owner) > 0
    }

    /// Why it can't be saved yet.
    pub fn blocker(&self, owner: (&str, u32)) -> Option<String> {
        if !self.dirty() {
            return None;
        }
        let row = self.edit.as_ref()?;
        let used = used(row);
        if used.is_empty() {
            return Some("Its lock needs a way to open it".into());
        }
        if used.iter().any(|&k| int(row, &col("Type", k)) == KEY && int(row, &col("Index", k)) == 0) {
            return Some("Pick the lock's key item".into());
        }
        if self.shared_changed(owner) && self.choice.is_none() {
            return Some("Pick whether the lock changes for everything using it".into());
        }
        None
    }

    /// The save, when there's one: `table`'s row `at` names the lock in `column`.
    pub fn save(&self, table: &'static str, at: usize, column: &str) -> Option<LockSave> {
        if !self.dirty() {
            return None;
        }
        Some(LockSave {
            row: self.edit.clone()?,
            copy: self.new || self.choice == Some(true),
            table,
            at,
            column: column.to_string(),
        })
    }

    /// Before drawing: follow the record's lock id, read its row from the table, ask who uses
    /// it.
    pub fn prepare(&mut self, db: &mut crate::db::Db, id: u32) {
        if !(self.new && id == 0) && (self.id != id || self.new || (!self.dirty() && self.gen != db.lock_gen)) {
            self.id = id;
            self.new = false;
            self.choice = None;
            self.gen = db.lock_gen;
            self.loaded = None;
            self.missing = false;
            if id != 0 {
                match &db.lock_table {
                    Some(t) => {
                        self.loaded = t.find(id).cloned();
                        self.missing = self.loaded.is_none();
                    }
                    // Not read yet: read when it comes.
                    None => self.gen = u64::MAX,
                }
            }
            self.edit = self.loaded.clone();
        }
        self.users = if self.id != 0 { db.lock_users(self.id) } else { None };
    }
}

fn col(what: &str, k: usize) -> String {
    format!("{what}{k}")
}

/// The ways in use, in order.
fn used(row: &Row) -> Vec<usize> {
    (0..CASES).filter(|&k| int(row, &col("Type", k)) != 0).collect()
}

/// The lock box under a lock field. `owner` = (what, entry) of the record, `name` its name;
/// returns a key item to open in the item editor.
pub fn lock_box(
    ui: &mut egui::Ui,
    ed: &mut LockEdit,
    owner: (&'static str, u32),
    name: &str,
    cat: &Catalogs,
    items: &Lookup,
) -> Option<u32> {
    let mut open = None;
    if ed.id == 0 && !ed.new {
        if ui
            .button("✚ New lock")
            .on_hover_text("Make a lock for it (Lockpicking to start with); it's added on Save")
            .clicked()
        {
            let mut row: Row = LOCK
                .fields
                .iter()
                .map(|(n, _)| (n.to_string(), mysql::Value::UInt(0)))
                .collect();
            set_int(&mut row, "Type0", SKILL);
            set_int(&mut row, "Index0", first_type(cat));
            ed.new = true;
            ed.edit = Some(row);
        }
        return None;
    }
    if ed.missing {
        ui.colored_label(WARN, "not in Lock.dbc");
        return None;
    }
    let others = ed.others(owner);
    let shared_changed = ed.shared_changed(owner);
    let users = ed.users.clone();
    let (lock_id, new) = (ed.id, ed.new);
    let Some(row) = ed.edit.as_mut() else {
        ui.label(egui::RichText::new("Reading the locks…").weak());
        return None;
    };
    let rows = used(row);
    let free = (0..CASES).find(|&k| int(row, &col("Type", k)) == 0);
    let mut types: Vec<(i64, String)> = vec![(-1, "Key item".to_string())];
    types.extend(
        cat.lock_types
            .all()
            .iter()
            .map(|(id, n)| (i64::from(*id), n.trim_end_matches(" (DND)").to_string())),
    );
    // The Way dropdown fits its longest name, so it never wraps.
    let way_w = types
        .iter()
        .map(|(_, n)| {
            egui::WidgetText::from(n.as_str())
                .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button)
                .size()
                .x
        })
        .fold(0.0, f32::max)
        + ui.spacing().icon_width
        + ui.spacing().button_padding.x * 2.0
        + 8.0;
    let out = crate::listbox::list_box(
        ui,
        ("forge_lock", lock_id, new),
        "Opened by",
        "The ways to open this lock: any one of them opens it. A key item: carrying it. A lock type (Lockpicking, Herbalism, Mining, Open…): the player's skill for it must be at least the value (0 = anyone with the skill). At most 8 ways. + adds one; - removes the picked one.",
        |ui| {
            if new {
                ui.label(egui::RichText::new("a new lock").weak());
            } else {
                ui.label(egui::RichText::new(format!("#{lock_id}")).weak());
                crate::copy::copy_icon(ui, ("lock", lock_id), lock_id.to_string());
                if others > 0 {
                    let list = users.as_ref().map_or(String::new(), |u| {
                        let mut names: Vec<String> = u
                            .iter()
                            .filter(|(k, e, _)| (*k, *e) != owner)
                            .take(12)
                            .map(|(k, e, n)| format!("{n} ({k} {e})"))
                            .collect();
                        if others > 12 {
                            names.push(format!("and {} more", others - 12));
                        }
                        names.join("\n")
                    });
                    ui.label(egui::RichText::new(format!("also locks {others} other{}", if others == 1 { "" } else { "s" })).weak())
                        .on_hover_text(list);
                }
            }
        },
        &[
            ("Way", "A key item, or a lock type (the skill that opens it)."),
            ("Needs", "The key item, or the skill value the lock type needs (0 = anyone with the skill)."),
        ],
        1,
        rows.len(),
        |c, i| {
            let k = rows[i];
            let (t, x) = (col("Type", k), col("Index", k));
            let now = if int(row, &t) == KEY { -1 } else { int(row, &x) };
            c.cell(|ui| {
                let label = types
                    .iter()
                    .find(|(v, _)| *v == now)
                    .map_or_else(|| format!("Lock type {now}"), |(_, n)| n.clone());
                egui::ComboBox::from_id_salt(("forge_lock_way", lock_id, k))
                    .selected_text(label)
                    .width(way_w)
                    .truncate()
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        for (v, n) in &types {
                            if ui.selectable_label(*v == now, n).clicked() && *v != now {
                                if *v == -1 {
                                    set_int(row, &t, KEY);
                                    set_int(row, &x, 0);
                                } else {
                                    set_int(row, &t, SKILL);
                                    set_int(row, &x, *v);
                                }
                                set_int(row, &col("Skill", k), 0);
                            }
                        }
                    });
            });
            c.cell(|ui| {
                if int(row, &t) == KEY {
                    ui.horizontal(|ui| {
                        crate::fields::id(ui, &format!("lock_key_{lock_id}_{k}"), row, &x, items, 1);
                        let item = int(row, &x);
                        if item > 0 && crate::fields::edit_button(ui, "Open the key in the item editor") {
                            open = Some(item as u32);
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.label("skill");
                        crate::fields::number(ui, row, &col("Skill", k), (0, 450));
                    });
                }
            });
        },
        match free {
            Some(_) => crate::listbox::Plus::Button,
            None => crate::listbox::Plus::Off("A lock has at most 8 ways to open it"),
        },
    );
    if let (true, Some(k)) = (out.add, free) {
        set_int(row, &col("Type", k), SKILL);
        set_int(row, &col("Index", k), first_type(cat));
        set_int(row, &col("Skill", k), 0);
    }
    if let Some(i) = out.remove {
        remove(row, rows[i]);
    }
    // A lock others use: whose lock changes.
    if shared_changed {
        let all = others + 1;
        match ed.choice {
            None => {
                egui::Frame::group(ui.style()).stroke(egui::Stroke::new(1.0_f32, WARN)).show(ui, |ui| {
                    ui.colored_label(WARN, format!("This lock also locks {others} other thing{}.", if others == 1 { "" } else { "s" }));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(format!("Change it for all {all}")).clicked() {
                            ed.choice = Some(false);
                        }
                        if ui
                            .button(format!("Just for {name}"))
                            .on_hover_text("A new lock with these ways to open it, for this one alone; the others keep theirs")
                            .clicked()
                        {
                            ed.choice = Some(true);
                        }
                    });
                });
            }
            Some(true) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(format!("A new lock just for {name}, made on Save")).weak());
                    if ui.small_button("Change it for all instead").clicked() {
                        ed.choice = Some(false);
                    }
                });
            }
            Some(false) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(format!("Changes it for all {all}")).weak());
                    if ui.small_button(format!("Just for {name} instead")).clicked() {
                        ed.choice = Some(true);
                    }
                });
            }
        }
    }
    open
}

const WARN: egui::Color32 = egui::Color32::from_rgb(240, 200, 90);

/// The first lock type (the + and ✚ New lock start with it).
fn first_type(cat: &Catalogs) -> i64 {
    cat.lock_types.all().first().map_or(1, |(id, _)| i64::from(*id))
}

/// Remove way `k`: the later ones move up, the last is cleared.
fn remove(row: &mut Row, k: usize) {
    for j in k..CASES {
        for what in ["Type", "Index", "Skill", "Action"] {
            let next = if j + 1 < CASES { int(row, &col(what, j + 1)) } else { 0 };
            set_int(row, &col(what, j), next);
        }
    }
}

/// The ways to open each lock of a table (for [`Catalogs::locks`]).
pub fn cases(t: &DbcTable) -> HashMap<u32, Vec<LockCase>> {
    t.rows
        .iter()
        .map(|r| {
            let ways = (0..CASES)
                .filter_map(|k| {
                    let (ty, ix, sk) = (int(r, &col("Type", k)), int(r, &col("Index", k)), int(r, &col("Skill", k)));
                    match ty {
                        KEY if ix != 0 => Some(LockCase::Item(ix as u32)),
                        SKILL => Some(LockCase::Skill(ix as u32, sk as u32)),
                        _ => None,
                    }
                })
                .collect();
            (id_of(r), ways)
        })
        .collect()
}

/// The lock names follow the sandbox's table ([`crate::db::DbEvent::LockTable`]): what opens
/// each lock, everywhere forge shows one.
pub fn follow_table(
    db: bevy::prelude::Res<crate::db::Db>,
    mut cat: bevy::prelude::ResMut<Catalogs>,
    mut seen: bevy::prelude::Local<u64>,
) {
    if *seen == db.lock_gen {
        return;
    }
    *seen = db.lock_gen;
    if let Some(t) = &db.lock_table {
        cat.locks = cases(t);
    }
}

/// The sandbox's `Lock.dbc` (its client chain, forge's patch included).
pub fn table(setup: &SandboxSetup) -> anyhow::Result<DbcTable> {
    let mut chain = display_dbc::chain(setup)?;
    display_dbc::read(&mut chain, &LOCK)
}

/// One past the highest lock id in the sandbox's and the real client's tables.
fn next_id(setup: &SandboxSetup) -> anyhow::Result<u32> {
    let sandbox = table(setup)?.next_id();
    let real = benilla_formats::Chain::open(&setup.client_data)
        .ok()
        .and_then(|mut c| display_dbc::read(&mut c, &LOCK).ok())
        .map_or(0, |t| t.next_id());
    Ok(sandbox.max(real))
}

/// The history items for a lock save; a new lock's id is written into `after` (the record
/// being saved). Returns the items and the lock's id.
pub fn save_items(
    h: &History,
    setup: &SandboxSetup,
    save: &LockSave,
    after: &mut Record,
) -> Result<(u32, Vec<Item>), HistoryError> {
    let other = |e: anyhow::Error| HistoryError::Other(format!("{e:#}"));
    let mut row = save.row.clone();
    if save.copy {
        let id = next_id(setup).map_err(other)?;
        set_int(&mut row, "ID", i64::from(id));
        let r = after
            .rows_mut(save.table)
            .get_mut(save.at)
            .ok_or_else(|| HistoryError::Other("the record's row is gone".into()))?;
        set_int(r, &save.column, i64::from(id));
    }
    let mut t = table(setup).map_err(other)?;
    t.put(row.clone());
    let items = display_dbc::file_items(setup, h.store(), &[(&LOCK, &t)]).map_err(other)?;
    Ok((id_of(&row), items))
}

/// Everything using a lock: items (`lock_id`) and gameobjects (their type's lock field).
pub fn users(conn: &mut Conn, world: &str, lock: u32) -> Result<Users, HistoryError> {
    let mut out: Users = Vec::new();
    let items: Vec<(u32, String)> = conn
        .exec(
            format!("SELECT DISTINCT `entry`, `name` FROM {}.`item_template` WHERE `lock_id` = ? ORDER BY `entry`", q(world)),
            (lock,),
        )
        .map_err(|e| HistoryError::Other(e.to_string()))?;
    out.extend(items.into_iter().map(|(e, n)| ("item", e, n)));
    let mut wheres = Vec::new();
    for t in 0..=40i64 {
        for f in crate::go_types::fields(t) {
            if f.kind == crate::go_types::K::Lock {
                wheres.push(format!("(`type` = {t} AND `data{}` = {lock})", f.data));
            }
        }
    }
    if !wheres.is_empty() {
        let gos: Vec<(u32, String)> = conn
            .query(format!(
                "SELECT DISTINCT `entry`, `name` FROM {}.`gameobject_template` WHERE {} ORDER BY `entry`",
                q(world),
                wheres.join(" OR ")
            ))
            .map_err(|e| HistoryError::Other(e.to_string()))?;
        out.extend(gos.into_iter().map(|(e, n)| ("object", e, n)));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(ways: &[(i64, i64, i64)]) -> Row {
        let mut row: Row = LOCK.fields.iter().map(|(n, _)| (n.to_string(), mysql::Value::UInt(0))).collect();
        for (k, (t, i, s)) in ways.iter().enumerate() {
            set_int(&mut row, &col("Type", k), *t);
            set_int(&mut row, &col("Index", k), *i);
            set_int(&mut row, &col("Skill", k), *s);
        }
        row
    }

    /// Removing a way moves the later ones up.
    #[test]
    fn removing_a_way_moves_the_rest_up() {
        let mut row = lock(&[(KEY, 5, 0), (SKILL, 1, 25), (SKILL, 2, 50)]);
        remove(&mut row, 0);
        assert_eq!(used(&row), vec![0, 1]);
        assert_eq!((int(&row, "Type0"), int(&row, "Index0"), int(&row, "Skill0")), (SKILL, 1, 25));
        assert_eq!(int(&row, "Index1"), 2);
        assert_eq!(int(&row, "Type2"), 0);
    }

    /// A shared lock that changed needs a choice; a key without an item blocks.
    #[test]
    fn a_changed_shared_lock_asks() {
        let mut ed = LockEdit {
            id: 7,
            loaded: Some(lock(&[(SKILL, 1, 25)])),
            edit: Some(lock(&[(SKILL, 1, 50)])),
            users: Some(vec![("object", 1, "A".into()), ("object", 2, "B".into())]),
            ..Default::default()
        };
        assert!(ed.blocker(("object", 1)).is_some());
        ed.choice = Some(true);
        assert!(ed.blocker(("object", 1)).is_none());
        let s = ed.save("gameobject_template", 0, "data0").unwrap();
        assert!(s.copy);
        ed.edit = Some(lock(&[(KEY, 0, 0)]));
        assert_eq!(ed.blocker(("object", 1)).as_deref(), Some("Pick the lock's key item"));
    }

    /// The client's Lock.dbc reads with the schema (`FORGE_TEST_DATA`).
    #[test]
    fn the_real_lock_table_reads() {
        let Some(mut chain) = crate::dbc::tests::chain() else { return };
        let t = display_dbc::read(&mut chain, &LOCK).unwrap();
        assert_eq!(t.to_bytes(), chain.read_file(&LOCK.archive_path()).unwrap());
        assert!(cases(&t).values().any(|w| w.iter().any(|c| matches!(c, LockCase::Skill(_, s) if *s > 0))));
    }
}
