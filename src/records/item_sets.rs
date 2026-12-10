//! Item sets for the item set editor: a name, its pieces, and the bonuses wearing several of
//! them gives.
//!
//! A set's pieces are kept twice, and forge saves both in one change:
//! - the client's table, which the server reads too: `ItemSet.dbc` (a row of `dbc:ItemSet`)
//!   holds the name, up to 17 pieces, up to 8 bonuses (a spell, on while that many pieces are
//!   worn) and the skill a wearer needs. The game lists the pieces in an item's tooltip from it.
//! - each piece's own `item_template.set_id`, which is what the server counts when a piece is
//!   put on (`Player::AddItemsSetItem`).
//!
//! The editor edits the set's row; [`save_items`] makes the items follow it: a piece added
//! names the set on the row the server uses (and leaves the set it was in), a piece taken out
//! names none. The item editor changes an item's own Set ([`item_moved`]) and deleting an item
//! takes it out of its set ([`leave_on_delete`]): both change the set's row to match.

use bevy::prelude::*;
use mysql::{Conn, Value};

use crate::changes::folder::ChangesFolder;
use crate::changes::history::{q, read_rows, History, HistoryError, Item, Row};
use crate::client::catalog::Catalogs;
use crate::client::dbc_table::{id_of, DbcTable};
use crate::client::schemas::ITEM_SET;
use crate::client::tables::{self, Client};
use crate::records::delete::{self, DeletePlan};
use crate::records::items::{ItemSummary, TEMPLATE as ITEMS};
use crate::records::record::{self, int, set_int, set_text, text, Record};

/// The record's one part: the set's row of the client's table.
pub const SETS: &str = "dbc:ItemSet";
/// A set's pieces (`Item1` … `Item17`) and bonuses (`Spell1` … `Spell8`, each with a
/// `Threshold`).
pub const PIECES: usize = 17;
pub const BONUSES: usize = 8;
/// The item's column naming its set.
const SET: &str = "set_id";

fn other(e: impl std::fmt::Display) -> HistoryError {
    HistoryError::Other(e.to_string())
}

/// A set's pieces, in the tooltip's order.
pub fn pieces(row: &Row) -> Vec<u32> {
    (1..=PIECES).map(|k| int(row, &format!("Item{k}")) as u32).filter(|&entry| entry != 0).collect()
}

/// Write a set's pieces: `entries` in order from the first slot, the rest emptied.
fn put_pieces(row: &mut Row, entries: &[u32]) {
    for k in 1..=PIECES {
        set_int(row, &format!("Item{k}"), entries.get(k - 1).copied().map_or(0, i64::from));
    }
}

/// One set in the editor's list.
#[derive(Clone, Debug)]
pub struct SetSummary {
    pub id: u32,
    pub name: String,
    pub pieces: Vec<u32>,
}

/// Every set, and every item: the editor names a set's pieces from the items, and says which
/// set an item is in already.
#[derive(Default)]
pub struct SetCatalog {
    pub sets: Vec<SetSummary>,
    /// By entry, in order.
    pub items: Vec<ItemSummary>,
}

impl SetCatalog {
    pub fn item(&self, entry: u32) -> Option<&ItemSummary> {
        self.items.binary_search_by_key(&entry, |i| i.entry).ok().map(|at| &self.items[at])
    }
}

/// A set as read: its row.
#[derive(Clone, Debug)]
pub struct SetRecord {
    pub id: u32,
    pub record: Record,
}

/// Every set, by id.
pub fn list(client: &Client) -> Result<Vec<SetSummary>, HistoryError> {
    let table = client.read(&ITEM_SET).map_err(other)?;
    Ok(table.rows.iter().map(|row| SetSummary { id: id_of(row), name: text(row, "Name0"), pieces: pieces(row) }).collect())
}

/// One set.
pub fn load(client: &Client, id: u32) -> Result<SetRecord, HistoryError> {
    let table = client.read(&ITEM_SET).map_err(other)?;
    let row = table.find(id).cloned().ok_or_else(|| other(format!("there is no item set {id}")))?;
    let mut record = Record::default();
    tables::describe(&mut record, SETS, &table);
    record.rows_mut(SETS).push(row);
    Ok(SetRecord { id, record })
}

/// The next free set id.
pub fn next_id(client: &Client) -> Result<u32, HistoryError> {
    Ok(client.read(&ITEM_SET).map_err(other)?.next_id())
}

/// The sets' rows as a change leaves them: the table's own, with the ones changed so far on
/// top. A change may touch several sets (a piece moving from one to another).
struct Rows<'a> {
    table: &'a DbcTable,
    changed: Vec<Row>,
}

impl<'a> Rows<'a> {
    fn of(table: &'a DbcTable) -> Self {
        Rows { table, changed: Vec::new() }
    }

    /// A set's row as it stands now.
    fn get(&self, set: u32) -> Option<&Row> {
        self.changed.iter().find(|r| id_of(r) == set).or_else(|| self.table.find(set))
    }

    fn put(&mut self, row: Row) {
        let id = id_of(&row);
        match self.changed.iter_mut().find(|r| id_of(r) == id) {
            Some(old) => *old = row,
            None => self.changed.push(row),
        }
    }

    /// `entry` is no piece of `set` any more: the later pieces move up. Nothing when the set
    /// is gone or never listed it.
    fn drop_piece(&mut self, set: u32, entry: u32) {
        let Some(mut row) = self.get(set).cloned() else { return };
        let kept: Vec<u32> = pieces(&row).into_iter().filter(|&e| e != entry).collect();
        put_pieces(&mut row, &kept);
        self.put(row);
    }

    /// `entry` becomes the last piece of `set`.
    fn add_piece(&mut self, set: u32, entry: u32) -> Result<(), HistoryError> {
        let mut row = self.get(set).cloned().ok_or_else(|| other(format!("there is no item set {set}")))?;
        let mut all = pieces(&row);
        if all.contains(&entry) {
            return Ok(());
        }
        if all.len() >= PIECES {
            return Err(other(format!("item set {} ({set}) already has {PIECES} pieces", text(&row, "Name0"))));
        }
        all.push(entry);
        put_pieces(&mut row, &all);
        self.put(row);
        Ok(())
    }

    /// The change's items for the client's table.
    fn items(&self) -> Vec<Item> {
        tables::put_items(&ITEM_SET, self.table, &self.changed)
    }
}

/// The items that save a set as edited (`after`: its row): the client's row, and each item
/// whose Set must follow it. A piece that was in another set leaves that one.
pub fn save_items(conn: &mut Conn, h: &mut History, client: &Client, patch: u32, after: &Record) -> Result<Vec<Item>, HistoryError> {
    let Some(row) = after.rows(SETS).first() else { return Ok(Vec::new()) };
    let table = client.read(&ITEM_SET).map_err(other)?;
    set_items(conn, h, patch, &table, row)
}

fn set_items(conn: &mut Conn, h: &mut History, patch: u32, table: &DbcTable, row: &Row) -> Result<Vec<Item>, HistoryError> {
    let id = id_of(row);
    let wanted = pieces(row);
    if let Some(twice) = wanted.iter().enumerate().find(|(k, e)| wanted[..*k].contains(e)).map(|(_, e)| *e) {
        return Err(other(format!("item {twice} is a piece of it twice")));
    }
    let world = h.world().to_string();
    let key = h.key_columns(conn, ITEMS)?;
    let mut rows = Rows::of(table);
    rows.put(row.clone());
    let mut items = Vec::new();
    // Each piece names the set, on the row the server uses.
    for &entry in &wanted {
        let served = served_item(conn, &world, patch, entry)?.ok_or_else(|| other(format!("there is no item {entry}")))?;
        let was = int(&served, SET) as u32;
        if was == id {
            continue;
        }
        let mut now = served.clone();
        set_int(&mut now, SET, i64::from(id));
        items.extend(record::diff(ITEMS, &key, &[served], &[now]));
        if was != 0 {
            rows.drop_piece(was, entry);
        }
    }
    // An item naming the set (on the row the server uses) that is no piece of it (any more)
    // names none. Its older rows are left as they are: the server doesn't read them.
    let mut others: Vec<u32> = naming(conn, &world, id)?.iter().map(|r| int(r, "entry") as u32).filter(|entry| !wanted.contains(entry)).collect();
    others.dedup();
    for entry in others {
        let Some(served) = served_item(conn, &world, patch, entry)?.filter(|row| int(row, SET) as u32 == id) else { continue };
        let mut now = served.clone();
        set_int(&mut now, SET, 0);
        items.extend(record::diff(ITEMS, &key, &[served], &[now]));
    }
    items.extend(rows.items());
    Ok(items)
}

/// The row of an item the server uses (the newest at or below `patch`).
fn served_item(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<Option<Row>, HistoryError> {
    let rows = read_rows(
        conn,
        &format!("SELECT * FROM {}.{} WHERE `entry` = ? AND `patch` <= ? ORDER BY `patch` DESC LIMIT 1", q(world), q(ITEMS)),
        vec![Value::from(entry), Value::from(patch)],
    )?;
    Ok(rows.into_iter().next())
}

/// Every item row (of any patch) naming a set, an item's rows together.
fn naming(conn: &mut Conn, world: &str, set: u32) -> Result<Vec<Row>, HistoryError> {
    read_rows(conn, &format!("SELECT * FROM {}.{} WHERE {} = ? ORDER BY `entry`, `patch`", q(world), q(ITEMS), q(SET)), vec![Value::from(set)])
}

/// What the ✚ New item set wizard asks for.
#[derive(Clone, Debug)]
pub struct NewSet {
    pub name: String,
    /// Its first piece (0: none yet).
    pub piece: u32,
}

/// A new set as one change's items. Returns its id.
pub fn new_set(conn: &mut Conn, h: &mut History, client: &Client, patch: u32, new: &NewSet) -> Result<(u32, Vec<Item>), HistoryError> {
    let table = client.read(&ITEM_SET).map_err(other)?;
    let id = table.next_id();
    let mut row = table.blank(id);
    // What says which languages the name has is the same for every set: the first one's.
    if let Some(first) = table.rows.first() {
        set_int(&mut row, "NameFlags", int(first, "NameFlags"));
    }
    set_text(&mut row, "Name0", new.name.trim());
    put_pieces(&mut row, &[new.piece].into_iter().filter(|&p| p != 0).collect::<Vec<_>>());
    Ok((id, set_items(conn, h, patch, &table, &row)?))
}

/// What deleting a set would do: its row goes, and under the red Confirm every item naming it
/// names none.
pub fn plan_delete(conn: &mut Conn, world: &str, client: &Client, id: u32) -> Result<DeletePlan, HistoryError> {
    let table = client.read(&ITEM_SET).map_err(other)?;
    let row = table.find(id).ok_or_else(|| other(format!("there is no item set {id}")))?;
    let mut plan = DeletePlan { entry: id, name: text(row, "Name0"), ..Default::default() };
    plan.also.push(Item { table: SETS.to_string(), before: Some(row.clone()), after: None });
    plan.always.push("its row of the client's set table, which the server reads too (1 row)".to_string());
    let named = naming(conn, world, id)?;
    for (k, item) in named.iter().enumerate() {
        plan.fixes.change(ITEMS, item, |r| set_int(r, SET, 0));
        // One line an item: its rows come together, the newest last.
        if named.get(k + 1).is_none_or(|next| int(next, "entry") != int(item, "entry")) {
            plan.fixable.push(format!("Item {} ({}), Set: this link will be cleared.", text(item, "name"), int(item, "entry")));
        }
    }
    Ok(plan)
}

/// The items that delete a set by its plan (with `fix`, its pieces' links cleared).
pub fn delete_items(conn: &mut Conn, world: &str, plan: &DeletePlan, fix: bool) -> Result<Vec<Item>, HistoryError> {
    delete::delete_items(conn, world, plan, &[], fix)
}

/// The item editor changed an item's Set (on the row the server uses) from `from` to `to`:
/// the sets' rows that follow, as items for the same change.
pub fn item_moved(client: &Client, entry: u32, from: u32, to: u32) -> Result<Vec<Item>, HistoryError> {
    if from == to {
        return Ok(Vec::new());
    }
    let table = client.read(&ITEM_SET).map_err(other)?;
    let mut rows = Rows::of(&table);
    if from != 0 {
        rows.drop_piece(from, entry);
    }
    if to != 0 {
        rows.add_piece(to, entry)?;
    }
    Ok(rows.items())
}

/// An item about to be deleted is a piece of sets: under the red Confirm it leaves each.
pub fn leave_on_delete(client: &Client, entry: u32, plan: &mut DeletePlan) -> Result<(), HistoryError> {
    let table = client.read(&ITEM_SET).map_err(other)?;
    for row in table.rows.iter().filter(|row| pieces(row).contains(&entry)) {
        plan.fixes.change(SETS, row, |r| {
            let kept: Vec<u32> = pieces(r).into_iter().filter(|&e| e != entry).collect();
            put_pieces(r, &kept);
        });
        plan.fixable.push(format!("Piece of item set {} ({}): this piece will be removed.", text(row, "Name0"), id_of(row)));
    }
    Ok(())
}

/// The set names follow the game's table: when it changes (an item set editor save, an item
/// changing sets, an undo, the changes folder read again), they are read again from the
/// client, forge's patch included.
pub fn follow_table(db: Res<crate::db::Db>, folder: Option<Res<ChangesFolder>>, mut catalogs: ResMut<Catalogs>, mut seen: Local<u64>) {
    let Some(folder) = folder else { return };
    if *seen == db.item_sets_gen {
        return;
    }
    *seen = db.item_sets_gen;
    match folder.client().chain() {
        Ok(mut chain) => catalogs.read_item_sets(&mut chain),
        Err(e) => warn!("forge: reading the item set table: {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(sets: &[(u32, &[u32])]) -> DbcTable {
        let mut t = DbcTable { columns: ITEM_SET.fields.iter().map(|(n, k)| (n.to_string(), *k)).collect(), rows: Vec::new(), strings: Vec::new() };
        for (id, entries) in sets {
            let mut row = t.blank(*id);
            put_pieces(&mut row, entries);
            t.rows.push(row);
        }
        t
    }

    #[test]
    fn pieces_keep_their_order_and_fill_from_the_first_slot() {
        let t = table(&[(1, &[30, 10, 20])]);
        let row = t.find(1).unwrap();
        assert_eq!(pieces(row), [30, 10, 20]);
        assert_eq!((int(row, "Item1"), int(row, "Item3"), int(row, "Item4")), (30, 20, 0));
    }

    /// A piece taken out: the later ones move up. One added: it goes last.
    #[test]
    fn a_piece_moves_from_one_set_to_another() {
        let t = table(&[(1, &[10, 20, 30]), (2, &[40])]);
        let mut rows = Rows::of(&t);
        rows.drop_piece(1, 20);
        rows.add_piece(2, 20).unwrap();
        assert_eq!(pieces(rows.get(1).unwrap()), [10, 30]);
        assert_eq!(pieces(rows.get(2).unwrap()), [40, 20]);
        // Both rows are in the change; a set untouched isn't.
        assert_eq!(rows.items().len(), 2);
        rows.add_piece(2, 20).unwrap();
        assert_eq!(pieces(rows.get(2).unwrap()), [40, 20], "a piece is listed once");
    }

    #[test]
    fn a_full_set_takes_no_more() {
        let full: Vec<u32> = (1..=PIECES as u32).collect();
        let t = table(&[(1, &full)]);
        let mut rows = Rows::of(&t);
        assert!(rows.add_piece(1, 99).is_err());
        assert!(rows.add_piece(7, 99).is_err(), "nor does a set that isn't there");
    }
}
