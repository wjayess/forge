//! Random suffixes for the suffix editor: "of the Owl", a name an item's own ends with and the
//! enchantments an item rolling it gets.
//!
//! A suffix is a row of the client's `ItemRandomProperties.dbc` (`dbc:ItemRandomProperties`),
//! which the server reads too: saved into forge's patch and the server's copy in one change.
//! Which suffixes an item can roll is the item's own list (`item_enchantment_template`, a
//! list kind: [`crate::records::lists::SUFFIXES`]), edited in the item editor; here it is only
//! read, to say which items roll a suffix and to take a deleted one out of the lists.

use bevy::prelude::*;
use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::folder::ChangesFolder;
use crate::changes::history::{q, read_rows, HistoryError, Item, Row};
use crate::client::catalog::Catalogs;
use crate::client::dbc_table::id_of;
use crate::client::schemas::ITEM_RANDOM_PROPERTIES;
use crate::client::tables::{self, Client};
use crate::records::delete::{self, DeletePlan};
use crate::records::items::delete::push_some;
use crate::records::lists::{self, User};
use crate::records::record::{int, set_int, set_text, text, Record};

/// The record's one part: the suffix's row of the client's table.
pub const SUFFIXES: &str = "dbc:ItemRandomProperties";
/// The enchantments of a suffix the server applies (`Enchantment1` … `Enchantment3`). The
/// client's table has room for five; no row of Blizzard's uses the last two.
pub const ENCHANTS: usize = 3;
/// Every enchantment column of the table.
const STORED: usize = 5;
/// At most this many of the items rolling a suffix are sent to its editor.
const USERS_SHOWN: usize = 100;

fn other(e: impl std::fmt::Display) -> HistoryError {
    HistoryError::Other(e.to_string())
}

/// A suffix's enchantments, in order.
pub fn enchants(row: &Row) -> Vec<u32> {
    (1..=STORED).map(|k| int(row, &format!("Enchantment{k}")) as u32).filter(|&id| id != 0).collect()
}

/// Take an enchantment out of a suffix's row: the later ones move up.
pub fn drop_enchant(row: &mut Row, enchant: u32) {
    let kept: Vec<u32> = enchants(row).into_iter().filter(|&id| id != enchant).collect();
    for k in 1..=STORED {
        set_int(row, &format!("Enchantment{k}"), kept.get(k - 1).copied().unwrap_or(0) as i64);
    }
}

/// One suffix in the editor's list.
#[derive(Clone, Debug)]
pub struct SuffixSummary {
    pub id: u32,
    pub name: String,
}

/// Every suffix, by id.
#[derive(Default)]
pub struct SuffixCatalog {
    pub suffixes: Vec<SuffixSummary>,
}

/// A suffix as read: its row, and the items whose list rolls it.
#[derive(Clone, Debug)]
pub struct SuffixRecord {
    pub id: u32,
    pub record: Record,
    /// The first [`USERS_SHOWN`] of them, by name.
    pub users: Vec<User>,
    /// How many there are.
    pub users_total: usize,
    /// One of them, for the editor to show the suffix on: its name and quality.
    pub sample: Option<(String, u32)>,
}

/// Every suffix, by id.
pub fn list(client: &Client) -> Result<Vec<SuffixSummary>, HistoryError> {
    let table = client.read(&ITEM_RANDOM_PROPERTIES).map_err(other)?;
    Ok(table.rows.iter().map(|row| SuffixSummary { id: id_of(row), name: text(row, "Name0") }).collect())
}

/// One suffix.
pub fn load(conn: &mut Conn, world: &str, patch: u32, client: &Client, id: u32) -> Result<SuffixRecord, HistoryError> {
    let table = client.read(&ITEM_RANDOM_PROPERTIES).map_err(other)?;
    let row = table.find(id).cloned().ok_or_else(|| other(format!("there is no random suffix {id}")))?;
    let mut record = Record::default();
    tables::describe(&mut record, SUFFIXES, &table);
    record.rows_mut(SUFFIXES).push(row);
    let mut users: Vec<User> = Rolls::read(conn, world, patch, id)?.lists.into_iter().flat_map(|list| list.users).collect();
    users.sort_by_key(|user| user.text());
    users.dedup();
    let users_total = users.len();
    users.truncate(USERS_SHOWN);
    let sample = match users.first() {
        Some(User::Item(entry, name)) => Some((name.clone(), quality(conn, world, patch, *entry)?)),
        _ => None,
    };
    Ok(SuffixRecord { id, record, users, users_total, sample })
}

/// An item's quality, on the row the server uses.
fn quality(conn: &mut Conn, world: &str, patch: u32, entry: u32) -> Result<u32, HistoryError> {
    let found: Option<u32> = conn.exec_first(
        format!("SELECT `quality` FROM {}.`item_template` WHERE `entry` = ? AND `patch` <= ? ORDER BY `patch` DESC LIMIT 1", q(world)),
        (entry, patch),
    )?;
    Ok(found.unwrap_or(0))
}

/// The next free suffix id.
pub fn next_id(client: &Client) -> Result<u32, HistoryError> {
    Ok(client.read(&ITEM_RANDOM_PROPERTIES).map_err(other)?.next_id())
}

/// The items that save a suffix as edited (`after`: its row).
pub fn save_items(client: &Client, after: &Record) -> Result<Vec<Item>, HistoryError> {
    let Some(row) = after.rows(SUFFIXES).first() else { return Ok(Vec::new()) };
    let given = enchants(row);
    if let Some(twice) = given.iter().enumerate().find(|(k, e)| given[..*k].contains(e)).map(|(_, e)| *e) {
        return Err(other(format!("it gives enchantment {twice} twice")));
    }
    let table = client.read(&ITEM_RANDOM_PROPERTIES).map_err(other)?;
    Ok(tables::put_items(&ITEM_RANDOM_PROPERTIES, &table, std::slice::from_ref(row)))
}

/// What the ✚ New random suffix wizard asks for.
#[derive(Clone, Debug)]
pub struct NewSuffix {
    pub name: String,
    /// The suffix whose enchantments it starts with (0: none).
    pub like: u32,
}

/// A new suffix as one change's items. Returns its id.
pub fn new_suffix(client: &Client, new: &NewSuffix) -> Result<(u32, Vec<Item>), HistoryError> {
    let table = client.read(&ITEM_RANDOM_PROPERTIES).map_err(other)?;
    let id = table.next_id();
    let mut row = table.blank(id);
    let like = table.find(new.like);
    // What says which languages the name has: the copied suffix's, else the first one's.
    if let Some(model) = like.or(table.rows.first()) {
        set_int(&mut row, "NameFlags", int(model, "NameFlags"));
    }
    for k in 1..=STORED {
        let column = format!("Enchantment{k}");
        set_int(&mut row, &column, like.map_or(0, |l| int(l, &column)));
    }
    set_text(&mut row, "Name0", new.name.trim());
    set_text(&mut row, "InternalName", new.name.trim());
    Ok((id, tables::put_items(&ITEM_RANDOM_PROPERTIES, &table, &[row])))
}

/// One item's suffix list that rolls a suffix: its rows naming the suffix, whether it has any
/// other, and the items using it.
struct RolledBy {
    list: u32,
    rows: Vec<Row>,
    only: bool,
    users: Vec<User>,
}

impl RolledBy {
    /// "Bandit Cinch (item 9775) and 2 more", or "random suffix list 454" when nothing uses it.
    fn whose(&self) -> String {
        match self.users.as_slice() {
            [] => format!("random suffix list {}", self.list),
            [one] => one.text(),
            [first, rest @ ..] => format!("{} and {} more", first.text(), rest.len()),
        }
    }
}

/// Every suffix list that rolls one suffix.
struct Rolls {
    lists: Vec<RolledBy>,
}

impl Rolls {
    fn read(conn: &mut Conn, world: &str, patch: u32, suffix: u32) -> Result<Self, HistoryError> {
        let kind = &lists::SUFFIXES;
        if !crate::records::sql::has_column(conn, world, kind.table, "ench")? {
            return Ok(Rolls { lists: Vec::new() });
        }
        let table = format!("{}.{}", q(world), q(kind.table));
        let rows = read_rows(
            conn,
            &format!(
                "SELECT * FROM {table} WHERE `entry` IN (SELECT `entry` FROM {table} WHERE `ench` = ?) \
                 ORDER BY `entry`, `ench`, `patch_min`"
            ),
            vec![Value::from(suffix)],
        )?;
        let mut users = lists::users_by_list(conn, world, patch, kind)?;
        let mut out: Vec<RolledBy> = Vec::new();
        for row in rows {
            let list = int(&row, "entry") as u32;
            if out.last().is_none_or(|last| last.list != list) {
                out.push(RolledBy { list, rows: Vec::new(), only: true, users: users.remove(&list).unwrap_or_default() });
            }
            let last = out.last_mut().expect("pushed above");
            if int(&row, "ench") as u32 == suffix {
                last.rows.push(row);
            } else {
                last.only = false;
            }
        }
        Ok(Rolls { lists: out })
    }
}

/// What deleting a suffix would do: its row goes, and under the red Confirm it leaves every
/// item's suffix list. A list with no other suffix blocks it: the item would name an empty
/// list, which the server reports at startup.
pub fn plan_delete(conn: &mut Conn, world: &str, patch: u32, client: &Client, id: u32) -> Result<DeletePlan, HistoryError> {
    let table = client.read(&ITEM_RANDOM_PROPERTIES).map_err(other)?;
    let row = table.find(id).ok_or_else(|| other(format!("there is no random suffix {id}")))?;
    let mut plan = DeletePlan { entry: id, name: text(row, "Name0"), ..Default::default() };
    plan.also.push(Item { table: SUFFIXES.to_string(), before: Some(row.clone()), after: None });
    plan.always.push("its row of the client's suffix table, which the server reads too (1 row)".to_string());
    let (mut blocked, mut leaves) = (Vec::new(), Vec::new());
    for list in Rolls::read(conn, world, patch, id)?.lists {
        if list.only {
            blocked.push(format!("It's the only random suffix of {}: give that list another suffix first.", list.whose()));
            continue;
        }
        for row in &list.rows {
            plan.fixes.delete(lists::SUFFIXES.table, row);
        }
        leaves.push(format!("Random suffixes of {}: this suffix will be removed.", list.whose()));
    }
    push_some(&mut plan.blockers, blocked, "lists it's the only suffix of");
    push_some(&mut plan.fixable, leaves, "lists");
    Ok(plan)
}

/// The items that delete a suffix by its plan (with `fix`, out of the items' lists).
pub fn delete_items(conn: &mut Conn, world: &str, plan: &DeletePlan, fix: bool) -> Result<Vec<Item>, HistoryError> {
    delete::delete_items(conn, world, plan, &[], fix)
}

/// The suffixes' names follow the game's table: when it changes (a suffix editor save, an
/// undo, the changes folder read again), they are read again from the client, forge's patch
/// included.
pub fn follow_table(db: Res<crate::db::Db>, folder: Option<Res<ChangesFolder>>, mut catalogs: ResMut<Catalogs>, mut seen: Local<u64>) {
    let Some(folder) = folder else { return };
    if *seen == db.suffixes_gen {
        return;
    }
    *seen = db.suffixes_gen;
    match folder.client().chain() {
        Ok(mut chain) => catalogs.read_suffixes(&mut chain),
        Err(e) => warn!("forge: reading the random suffix table: {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::dbc_table::DbcTable;

    fn table() -> DbcTable {
        DbcTable { columns: ITEM_RANDOM_PROPERTIES.fields.iter().map(|(n, k)| (n.to_string(), *k)).collect(), rows: Vec::new(), strings: Vec::new() }
    }

    #[test]
    fn enchantments_are_read_in_order_without_the_empty_slots() {
        let mut row = table().blank(7);
        set_int(&mut row, "Enchantment1", 68);
        set_int(&mut row, "Enchantment3", 67);
        assert_eq!(enchants(&row), vec![68, 67]);
    }

    #[test]
    fn a_dropped_enchantment_lets_the_later_ones_move_up() {
        let mut row = table().blank(7);
        for (k, id) in [68, 95, 96].into_iter().enumerate() {
            set_int(&mut row, &format!("Enchantment{}", k + 1), id);
        }
        drop_enchant(&mut row, 95);
        assert_eq!(enchants(&row), vec![68, 96]);
        assert_eq!(int(&row, "Enchantment3"), 0);
    }

    #[test]
    fn a_list_is_named_by_the_items_using_it() {
        let item = |entry: u32, name: &str| User::Item(entry, name.to_string());
        let list = |users: Vec<User>| RolledBy { list: 454, rows: Vec::new(), only: false, users };
        assert_eq!(list(vec![]).whose(), "random suffix list 454");
        assert_eq!(list(vec![item(9775, "Bandit Cinch")]).whose(), "Bandit Cinch (item 9775)");
        assert_eq!(list(vec![item(9775, "Bandit Cinch"), item(9776, "Bandit Jerkin"), item(9777, "Bandit Bracers")]).whose(), "Bandit Cinch (item 9775) and 2 more");
    }
}
