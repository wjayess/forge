//! Broadcast texts as the inline text editor edits them, beside whatever shows them (a
//! script's Say step, a gossip greeting or option): each text's `broadcast_text` row and its
//! translations (`locales_broadcast_text`), how many places show it and who they are
//! ([`read`]), and the rows to change when the record showing them is saved ([`TextSave`]).

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use super::{LOCALES, OPTION_COLUMNS, SAY_COLUMNS, TABLE};
use crate::changes::history::{q, History, HistoryError, Item};
use crate::records::lists::{self, User as ListUser};
use crate::records::record::{self, Record};
use crate::records::scripts::{self, Key, User};

/// A text as read: its rows (both tables), how many places show it, and who they are.
pub struct TextRecord {
    pub id: u32,
    pub record: Record,
    pub uses: u32,
    pub users: Vec<User>,
}

/// A text's rows (empty when there is no such text), with both tables' defaults.
fn rows_of(conn: &mut Conn, world: &str, id: u32) -> Result<Record, HistoryError> {
    record::load(conn, world, &[(TABLE, "entry", Value::from(id)), (LOCALES, "entry", Value::from(id))])
}

/// Read each of `ids` that exists. An empty list still answers with the tables' defaults (a
/// new text's rows start from them): `defaults`.
pub fn read(conn: &mut Conn, world: &str, patch: u32, ids: &[u32]) -> Result<(Vec<TextRecord>, Record), HistoryError> {
    let uses = super::uses(conn, world, ids)?;
    let mut out = Vec::new();
    for &id in ids {
        let record = rows_of(conn, world, id)?;
        if record.rows(TABLE).is_empty() {
            continue;
        }
        let users = users(conn, world, patch, id)?;
        out.push(TextRecord { id, uses: uses.get(&id).copied().unwrap_or(0), users, record });
    }
    let defaults = rows_of(conn, world, 0)?;
    Ok((out, defaults))
}

/// Everything that shows text `id`: Say steps (each script once, opening the Scripts
/// editor), and the creatures and objects whose gossip greets with it or offers it as an
/// option (a menu nothing uses, or an npc_text no menu shows, is named plainly).
pub fn users(conn: &mut Conn, world: &str, patch: u32, id: u32) -> Result<Vec<User>, HistoryError> {
    let mut out = Vec::new();
    for t in scripts::present_tables(conn, world)? {
        let Some(table) = scripts::table(t) else { continue };
        let any = SAY_COLUMNS.iter().map(|c| format!("`{c}` = ?")).collect::<Vec<_>>().join(" OR ");
        let rows: Vec<(u32, Option<String>)> = conn.exec(
            format!("SELECT `id`, MIN(`comments`) FROM {}.{} WHERE `command` = 0 AND ({any}) GROUP BY `id` ORDER BY `id`", q(world), q(t)),
            vec![Value::from(id); SAY_COLUMNS.len()],
        )?;
        out.extend(rows.into_iter().map(|(sid, note)| {
            let note = note.filter(|n| !n.is_empty()).map(|n| format!(": {n}")).unwrap_or_default();
            User { kind: "script".into(), id: Key { table, id: sid }.pack(), text: format!("Says it: {} {sid}{note}", table.title) }
        }));
    }
    let slots = (0..8).map(|k| format!("`BroadcastTextID{k}` = ?")).collect::<Vec<_>>().join(" OR ");
    let greetings: Vec<u32> = conn.exec(format!("SELECT `ID` FROM {}.`npc_text` WHERE {slots} ORDER BY `ID`", q(world)), vec![Value::from(id); 8])?;
    for n in greetings {
        let menus: Vec<u32> =
            conn.exec(format!("SELECT DISTINCT `entry` FROM {}.`gossip_menu` WHERE `text_id` = ? ORDER BY `entry`", q(world)), (n,))?;
        if menus.is_empty() {
            out.push(plain(format!("npc_text {n} (no gossip menu shows it)")));
        }
        for m in menus {
            out.extend(menu_users(conn, world, patch, m, "Greets with it")?);
        }
    }
    let options: Vec<u32> = conn.exec(
        format!(
            "SELECT DISTINCT `menu_id` FROM {}.`gossip_menu_option` WHERE `{}` = ? OR `{}` = ? ORDER BY `menu_id`",
            q(world),
            OPTION_COLUMNS[0],
            OPTION_COLUMNS[1]
        ),
        (id, id),
    )?;
    for m in options {
        out.extend(menu_users(conn, world, patch, m, "Offers it as a gossip option")?);
    }
    Ok(out)
}

/// The creatures and objects showing gossip menu `menu`, each "<what>: <who>".
fn menu_users(conn: &mut Conn, world: &str, patch: u32, menu: u32, what: &str) -> Result<Vec<User>, HistoryError> {
    let who = lists::users(conn, world, patch, &lists::GOSSIP, menu)?;
    let mut out: Vec<User> = who
        .iter()
        .filter_map(|u| match u {
            ListUser::Creature(e, n) => Some(User { kind: "creature".into(), id: *e, text: format!("{what}: {n} ({e})") }),
            ListUser::Object(e, n) => Some(User { kind: "object".into(), id: *e, text: format!("{what}: {n} (object {e})") }),
            _ => None,
        })
        .collect();
    if out.is_empty() {
        out.push(plain(format!("{what}: gossip menu {menu}")));
    }
    Ok(out)
}

/// A user the page only names (nothing to open).
fn plain(text: String) -> User {
    User { kind: "note".into(), id: 0, text }
}

/// A text edited beside a record, saved in its change: its rows as read and as edited (none
/// before = a new text; none after = it goes, as nothing shows it any more).
pub struct TextSave {
    pub id: u32,
    pub before: Record,
    pub after: Record,
}

impl TextSave {
    /// The items that save it (both tables; every row must stay this text's).
    pub fn items(&self, h: &mut History, conn: &mut Conn) -> Result<Vec<Item>, HistoryError> {
        for t in [TABLE, LOCALES] {
            if self.after.rows(t).iter().any(|r| record::int(r, "entry") != self.id as i64) {
                return Err(HistoryError::Other(format!("a row of text {} names another text", self.id)));
            }
        }
        record::diff_record(h, conn, &self.before, &self.after)
    }
}
