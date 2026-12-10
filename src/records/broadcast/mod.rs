//! Broadcast texts (`broadcast_text`, translations in `locales_broadcast_text`): the words
//! creatures say and show. One text can be shown from many places: an npc_text greeting, a
//! gossip option, a script's Say step. Here: how many places show a text ([`uses`],
//! [`elsewhere`]: a gossip greeting's words changed in place offer a copy of its own), every
//! text's words for picking one ([`index`]: the inline text editor's picker) and the next free
//! id. [`text`] is texts as the inline text editor reads and saves them beside a record.

pub mod text;

use std::collections::HashMap;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, HistoryError};
use crate::records::record::{self, Record};

pub const TABLE: &str = "broadcast_text";
pub const LOCALES: &str = "locales_broadcast_text";

/// How a text is said (`chat_type`; a Say step's "how" overrides it unless 0).
pub const CHAT_TYPES: &[(u32, &str)] =
    &[(0, "Say"), (1, "Yell"), (2, "Emote"), (3, "Boss emote"), (4, "Whisper"), (5, "Boss whisper"), (6, "Zone yell"), (7, "Zone emote")];

/// The columns of an npc_text row that name broadcast texts.
fn npc_text_slots() -> impl Iterator<Item = String> {
    (0..8).map(|k| format!("BroadcastTextID{k}"))
}
/// A gossip option's broadcast texts.
const OPTION_COLUMNS: [&str; 2] = ["option_broadcast_text", "box_broadcast_text"];
/// A script's Say step (command 0) names up to four texts.
pub const SAY_COLUMNS: [&str; 4] = ["dataint", "dataint2", "dataint3", "dataint4"];

/// How many places in the world database show each of `ids`.
pub fn uses(conn: &mut Conn, world: &str, ids: &[u32]) -> Result<HashMap<u32, u32>, HistoryError> {
    let mut out: HashMap<u32, u32> = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let list = vec!["?"; ids.len()].join(", ");
    let params = |times: usize| -> Vec<Value> { (0..times).flat_map(|_| ids.iter().map(|i| Value::from(*i))).collect() };
    let mut count = |found: Vec<i64>| {
        for x in found {
            if x > 0 && ids.contains(&(x as u32)) {
                *out.entry(x as u32).or_default() += 1;
            }
        }
    };
    let slots: Vec<String> = npc_text_slots().map(|c| q(&c)).collect();
    let any = slots.iter().map(|c| format!("{c} IN ({list})")).collect::<Vec<_>>().join(" OR ");
    let rows: Vec<mysql::Row> = conn.exec(format!("SELECT {} FROM {}.`npc_text` WHERE {any}", slots.join(", "), q(world)), params(slots.len()))?;
    for r in rows {
        count((0..slots.len()).filter_map(|k| r.get::<i64, _>(k)).collect());
    }
    let rows: Vec<(i64, i64)> = conn.exec(
        format!(
            "SELECT `{0}`, `{1}` FROM {2}.`gossip_menu_option` WHERE `{0}` IN ({list}) OR `{1}` IN ({list})",
            OPTION_COLUMNS[0],
            OPTION_COLUMNS[1],
            q(world)
        ),
        params(2),
    )?;
    for (o, b) in rows {
        count(vec![o, b]);
    }
    for t in crate::records::scripts::present_tables(conn, world)? {
        let any = SAY_COLUMNS.iter().map(|c| format!("`{c}` IN ({list})")).collect::<Vec<_>>().join(" OR ");
        let rows: Vec<(i64, i64, i64, i64)> = conn.exec(
            format!("SELECT `dataint`, `dataint2`, `dataint3`, `dataint4` FROM {}.{} WHERE `command` = 0 AND ({any})", q(world), q(t)),
            params(SAY_COLUMNS.len()),
        )?;
        for (a, b, c, d) in rows {
            count(vec![a, b, c, d]);
        }
    }
    Ok(out)
}

/// How many places in `rec`'s own rows show each broadcast text (its npc_text rows, gossip
/// options and Say steps).
pub fn uses_in(rec: &Record) -> HashMap<u32, u32> {
    let mut out: HashMap<u32, u32> = HashMap::new();
    let mut add = |x: i64| {
        if x > 0 {
            *out.entry(x as u32).or_default() += 1;
        }
    };
    for p in &rec.parts {
        for r in &p.rows {
            if p.table == "npc_text" {
                npc_text_slots().for_each(|c| add(record::int(r, &c)));
            } else if p.table == "gossip_menu_option" {
                OPTION_COLUMNS.iter().for_each(|c| add(record::int(r, c)));
            } else if crate::records::scripts::table(&p.table).is_some() && record::int(r, "command") == 0 {
                SAY_COLUMNS.iter().for_each(|c| add(record::int(r, c)));
            }
        }
    }
    out
}

/// How many places outside `rec`'s own rows show each of `ids`.
pub fn elsewhere(conn: &mut Conn, world: &str, rec: &Record, ids: &[u32]) -> Result<HashMap<u32, u32>, HistoryError> {
    let mine = uses_in(rec);
    let mut all = uses(conn, world, ids)?;
    for (id, n) in all.iter_mut() {
        *n = n.saturating_sub(mine.get(id).copied().unwrap_or(0));
    }
    all.retain(|_, n| *n > 0);
    Ok(all)
}

/// A text in a list: its id, its words (the male ones, else the female; on one line) and how
/// it is said (`chat_type`).
#[derive(Clone, Debug)]
pub struct TextSummary {
    pub id: u32,
    pub words: String,
    pub chat_type: u8,
}

/// Every text, for picking one (the inline text editor's picker).
pub fn index(conn: &mut Conn, world: &str) -> Result<Vec<TextSummary>, HistoryError> {
    let all: Vec<(u32, Option<String>, Option<String>, u8)> =
        conn.query(format!("SELECT `entry`, `male_text`, `female_text`, `chat_type` FROM {}.{} ORDER BY `entry`", q(world), q(TABLE)))?;
    Ok(all
        .into_iter()
        .map(|(id, male, female, chat_type)| {
            let words = male.filter(|m| !m.is_empty()).or(female).unwrap_or_default();
            TextSummary { id, words: words.replace(['\r', '\n'], " "), chat_type }
        })
        .collect())
}

/// The id a new broadcast text gets.
pub fn next_id(conn: &mut Conn, world: &str) -> Result<u32, HistoryError> {
    crate::records::sql::next_id(conn, world, TABLE, "entry")
}
