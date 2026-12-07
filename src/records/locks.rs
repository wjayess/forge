//! Locks (`Lock.dbc`) for the page's lock box (`ui/src/lists/lock.tsx`, under a gameobject's or
//! an item's lock field): what opens each lock, who uses one, and saving one. One way to open it
//! per row, at most 8: a key item, or a lock type (Lockpicking, Herbalism, Mining, Open…) at a
//! skill value.
//!
//! Locks are a client table both sides read (VMaNGOS from its `dbc` folder): a save is a row of
//! `dbc:Lock` in the same change as the object or item, and forge writes `Lock.dbc` into its
//! patch and the server's copy ([`crate::client::tables::Client::write`]). Many objects and items share a lock: the first
//! change to one others use asks **Change it for all** / **Just for Name** (a new lock id,
//! which the record then names). With no lock, **✚ New lock** makes one on Save.

use std::collections::HashMap;

use mysql::prelude::Queryable;
use mysql::Conn;

use crate::client::catalog::{Catalogs, LockCase};
use crate::client::dbc_table::{id_of, DbcTable};
use crate::client::schemas::LOCK;
use crate::client::tables::{self, Client};
use crate::changes::history::{q, HistoryError, Item, Row};
use crate::records::record::{int, set_int, Record};
use crate::records::Users;

/// Ways to open one lock.
pub const CASES: usize = 8;
/// A way's `Type`: a key item.
const KEY: i64 = 1;
/// A way's `Type`: a lock type (`LockType.dbc`) at a skill value.
const SKILL: i64 = 2;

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

fn col(what: &str, k: usize) -> String {
    format!("{what}{k}")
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

/// The lock names follow the game's table ([`crate::db::DbEvent::LockTable`]): what opens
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

/// `Lock.dbc` as the game has it now (forge's patch included).
pub fn table(client: &Client) -> anyhow::Result<DbcTable> {
    client.read(&LOCK)
}

/// The history items for a lock save; a new lock's id is written into `after` (the record
/// being saved). Returns the items and the lock's id.
pub fn save_items(client: &Client, save: &LockSave, after: &mut Record) -> Result<(u32, Vec<Item>), HistoryError> {
    let other = |e: anyhow::Error| HistoryError::Other(format!("{e:#}"));
    let t = table(client).map_err(other)?;
    let mut row = save.row.clone();
    if save.copy {
        let id = t.next_id();
        set_int(&mut row, "ID", i64::from(id));
        let r = after
            .rows_mut(save.table)
            .get_mut(save.at)
            .ok_or_else(|| HistoryError::Other("the record's row is gone".into()))?;
        set_int(r, &save.column, i64::from(id));
    }
    let items = tables::put_items(&LOCK, &t, std::slice::from_ref(&row));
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
    let gos = crate::records::gameobjects::naming(conn, world, crate::records::gameobjects::types::K::Lock, lock)?;
    out.extend(gos.into_iter().map(|(e, n)| ("object", e, n)));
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

    /// A key way names its item; a lock type way its type and skill; empty ways are skipped.
    #[test]
    fn a_lock_lists_its_ways() {
        let mut row = lock(&[(KEY, 5, 0), (SKILL, 1, 25)]);
        set_int(&mut row, "ID", 7);
        let t = DbcTable { columns: Vec::new(), rows: vec![row], strings: Vec::new() };
        let ways = &cases(&t)[&7];
        assert!(matches!(ways[..], [LockCase::Item(5), LockCase::Skill(1, 25)]), "{ways:?}");
    }

    /// The client's Lock.dbc reads with the schema (`FORGE_TEST_DATA`).
    #[test]
    fn the_real_lock_table_reads() {
        let Some(mut chain) = crate::client::dbc::tests::chain() else { return };
        let t = tables::read(&mut chain, &LOCK).unwrap();
        assert_eq!(t.to_bytes(), chain.read_file(&LOCK.archive_path()).unwrap());
        assert!(cases(&t).values().any(|w| w.iter().any(|c| matches!(c, LockCase::Skill(_, s) if *s > 0))));
    }
}
