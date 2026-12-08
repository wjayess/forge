//! One broadcast text as the Texts editor edits it: its `broadcast_text` row and its
//! translations (`locales_broadcast_text`), who shows it ([`users`]), a new one
//! ([`new_text`]) and deleting one nothing shows ([`plan_delete`]).

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use super::{LOCALES, OPTION_COLUMNS, SAY_COLUMNS, TABLE};
use crate::changes::history::{q, History, HistoryError, Item};
use crate::records::delete::DeletePlan;
use crate::records::lists::{self, User as ListUser};
use crate::records::record::{self, Record};
use crate::records::scripts::{self, Key, User};

/// A text as read: its rows (both tables) and everything that shows it.
pub struct TextRecord {
    pub id: u32,
    pub record: Record,
    pub users: Vec<User>,
}

/// What the ✚ New text wizard asks for.
pub struct NewText {
    pub words: String,
    /// How it is said (`chat_type`: say, yell, emote…).
    pub chat_type: u32,
}

/// Read text `id`.
pub fn load(conn: &mut Conn, world: &str, patch: u32, id: u32) -> Result<TextRecord, HistoryError> {
    let record = record::load(conn, world, &[(TABLE, "entry", Value::from(id)), (LOCALES, "entry", Value::from(id))])?;
    if record.rows(TABLE).is_empty() {
        return Err(HistoryError::Other(format!("there is no text {id}")));
    }
    Ok(TextRecord { id, users: users(conn, world, patch, id)?, record })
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

/// The items that save `after` over `before` (both tables; every row must stay text `id`'s).
pub fn save_items(h: &mut History, conn: &mut Conn, id: u32, before: &Record, after: &Record) -> Result<Vec<Item>, HistoryError> {
    for t in [TABLE, LOCALES] {
        if after.rows(t).iter().any(|r| record::int(r, "entry") != id as i64) {
            return Err(HistoryError::Other(format!("a row of text {id} names another text")));
        }
    }
    record::diff_record(h, conn, before, after)
}

/// A new text: the next free id, its words (said by anyone) and how it is said.
pub fn new_text(conn: &mut Conn, world: &str, h: &mut History, new: &NewText) -> Result<(u32, Vec<Item>), HistoryError> {
    let id = super::next_id(conn, world)?;
    let mut row = crate::records::sql::default_row(conn, world, TABLE)?;
    record::set_int(&mut row, "entry", id as i64);
    record::set_text(&mut row, "male_text", new.words.trim());
    record::set_int(&mut row, "chat_type", new.chat_type as i64);
    let mut after = Record::default();
    after.rows_mut(TABLE).push(row);
    Ok((id, record::diff_record(h, conn, &Record::default(), &after)?))
}

/// What deleting text `id` would do: its row and translations go; while anything shows it,
/// it can't.
pub fn plan_delete(conn: &mut Conn, world: &str, patch: u32, id: u32) -> Result<DeletePlan, HistoryError> {
    let read = load(conn, world, patch, id)?;
    let mut always = vec!["its words (1 row)".to_string()];
    if !read.record.rows(LOCALES).is_empty() {
        always.push("its translations (1 row)".to_string());
    }
    Ok(DeletePlan {
        entry: id,
        name: format!("text \"{}\"", short_words(&read.record)),
        blockers: read.users.iter().map(|u| format!("{}.", u.text)).collect(),
        always,
        ..Default::default()
    })
}

/// A text's words on one line, cut past 40 letters (the delete question names it so).
fn short_words(rec: &Record) -> String {
    let row = rec.rows(TABLE).first();
    let words = row.map(|r| record::text(r, "male_text")).filter(|w| !w.trim().is_empty()).or_else(|| row.map(|r| record::text(r, "female_text"))).unwrap_or_default();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() > 40 {
        format!("{}…", words.chars().take(40).collect::<String>())
    } else {
        words
    }
}

/// The items that delete text `id` (its row and translations).
pub fn delete_items(h: &mut History, conn: &mut Conn, world: &str, patch: u32, id: u32) -> Result<Vec<Item>, HistoryError> {
    let read = load(conn, world, patch, id)?;
    let mut gone = read.record.clone();
    gone.rows_mut(TABLE).clear();
    gone.rows_mut(LOCALES).clear();
    record::diff_record(h, conn, &read.record, &gone)
}
