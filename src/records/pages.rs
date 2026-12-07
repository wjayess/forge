//! Readable text (`page_text`): the pages a letter, book or plaque shows when read, edited in
//! place in the item or gameobject that shows it (the page's `ui/src/lists/pages.tsx`).
//!
//! A text is a chain of pages: the record names the first (an item's `page_text`, a text
//! object's `data0`, a goober's `data7`) and each page names the next (`next_page`, 0 = the
//! last). Its translations are `locales_page_text`, a row per page. Several items and objects
//! can show one text: the first change to a text others use asks **Change it for all** /
//! **Just for Name** (a copy under new page ids, which the record then names).

use std::collections::{HashMap, HashSet};

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, read_rows, History, HistoryError, Item, Row};
use crate::records::gameobjects::{self, types::K};
use crate::records::record::{self, int, set_int, set_text, text, Record};
use crate::records::{sql, Users};

pub const PAGES: &str = "page_text";
pub const LOCALES: &str = "locales_page_text";
/// The other client languages a page can be in (`Text_loc1` … `Text_loc8`).
pub const LANGS: usize = 8;
/// More pages than this is a loop or broken data: reading stops there.
const MOST: usize = 100;

fn locale(n: usize) -> String {
    format!("Text_loc{}", n + 1)
}

/// One page, as the page edits it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    /// Its `page_text` entry (0: a new page).
    pub id: u32,
    pub text: String,
    /// Its words in each other language, `Text_loc1` first ("" = none).
    pub locales: Vec<String>,
}

/// A text as read: its pages in order, and their rows (both tables) as a record.
#[derive(Clone, Debug)]
pub struct Text {
    pub pages: Vec<Page>,
    pub record: Record,
    /// The record names a first page that isn't there.
    pub missing: bool,
}

/// The text starting at page `first` (0: none, with the tables' new-row templates).
pub fn read(conn: &mut Conn, world: &str, first: u32) -> Result<Text, HistoryError> {
    let mut record = Record::default();
    for t in [PAGES, LOCALES] {
        record.defaults.insert(t.to_string(), sql::default_row(conn, world, t)?);
    }
    let mut pages = Vec::new();
    let mut at = first;
    while at != 0 && pages.len() < MOST && !pages.iter().any(|p: &Page| p.id == at) {
        let Some(row) = one(conn, world, PAGES, at)? else { break };
        let loc = one(conn, world, LOCALES, at)?;
        pages.push(Page {
            id: at,
            text: text(&row, "text"),
            locales: (0..LANGS).map(|n| loc.as_ref().map(|r| text(r, &locale(n))).unwrap_or_default()).collect(),
        });
        at = int(&row, "next_page") as u32;
        record.rows_mut(PAGES).push(row);
        if let Some(loc) = loc {
            record.rows_mut(LOCALES).push(loc);
        }
    }
    Ok(Text { missing: first != 0 && pages.is_empty(), pages, record })
}

/// The row of `table` for page `id`.
fn one(conn: &mut Conn, world: &str, table: &str, id: u32) -> Result<Option<Row>, HistoryError> {
    Ok(read_rows(conn, &format!("SELECT * FROM {}.{} WHERE `entry` = ?", q(world), q(table)), vec![Value::from(id)])?.into_iter().next())
}

/// Every item and gameobject showing the text that starts at page `first`.
pub fn users(conn: &mut Conn, world: &str, first: u32) -> Result<Users, HistoryError> {
    let items: Vec<(u32, String)> =
        conn.exec(format!("SELECT DISTINCT `entry`, `name` FROM {}.`item_template` WHERE `page_text` = ? ORDER BY `entry`", q(world)), (first,))?;
    let mut out: Users = items.into_iter().map(|(e, n)| ("item", e, n)).collect();
    out.extend(gameobjects::naming(conn, world, K::Page, first)?.into_iter().map(|(e, n)| ("object", e, n)));
    Ok(out)
}

/// Every text (a page no other page goes on to), for "Shared…": (first page, its first words,
/// how many pages).
pub fn index(conn: &mut Conn, world: &str) -> Result<Vec<(u32, String, usize)>, HistoryError> {
    let all: Vec<(u32, u32, String)> = conn.query(format!("SELECT `entry`, `next_page`, LEFT(`text`, 80) FROM {}.{} ORDER BY `entry`", q(world), q(PAGES)))?;
    let next: HashMap<u32, u32> = all.iter().map(|(e, n, _)| (*e, *n)).collect();
    let followed: HashSet<u32> = all.iter().map(|(_, n, _)| *n).collect();
    let count = |mut at: u32| {
        let mut seen = HashSet::new();
        while at != 0 && seen.insert(at) && seen.len() < MOST {
            at = next.get(&at).copied().unwrap_or(0);
        }
        seen.len()
    };
    Ok(all.into_iter().filter(|(e, _, _)| !followed.contains(e)).map(|(e, _, t)| (e, t.replace('\n', " "), count(e))).collect())
}

/// Whether something besides the text `chain` is part of points at page `id`: an item, an
/// object, or another text's page going on to it.
fn used_elsewhere(conn: &mut Conn, world: &str, id: u32, chain: &[u32]) -> Result<bool, HistoryError> {
    let from: Vec<u32> = conn.exec(format!("SELECT `entry` FROM {}.{} WHERE `next_page` = ?", q(world), q(PAGES)), (id,))?;
    Ok(from.iter().any(|e| !chain.contains(e)) || !users(conn, world, id)?.is_empty())
}

/// What a save carries for the worker: the text as edited, and where the record names it.
#[derive(Clone, Debug)]
pub struct PagesSave {
    /// The first page of the text as read (0: the record had none).
    pub first: u32,
    pub pages: Vec<Page>,
    /// A new text, or a copy just for this record: every page gets a new id and `table`'s row
    /// `at` names the first in `column`. Else the text is changed in place, for all its users.
    pub copy: bool,
    pub table: &'static str,
    pub at: usize,
    pub column: String,
}

/// The history items for a pages save. In place, the pages keep their ids in order (so the
/// first stays the one everyone names), new ones take the next free ids, and a page taken out
/// goes unless something else points at it. The record (`after`) names the first page of a
/// new text or a copy, and 0 when no page is left.
pub fn save_items(h: &mut History, conn: &mut Conn, world: &str, save: &PagesSave, after: &mut Record) -> Result<Vec<Item>, HistoryError> {
    let before = read(conn, world, if save.copy { 0 } else { save.first })?;
    let old: Vec<u32> = before.pages.iter().map(|p| p.id).collect();
    let mut next = sql::next_id(conn, world, PAGES, "entry")?;
    let ids: Vec<u32> = (0..save.pages.len())
        .map(|i| {
            old.get(i).copied().unwrap_or_else(|| {
                next += 1;
                next - 1
            })
        })
        .collect();

    let mut out = Record { defaults: before.record.defaults.clone(), ..Default::default() };
    let was = |table: &str, id: u32| before.record.rows(table).iter().find(|r| int(r, "entry") == i64::from(id)).cloned();
    for (i, (page, &id)) in save.pages.iter().zip(&ids).enumerate() {
        let mut row = was(PAGES, id).or_else(|| before.record.defaults.get(PAGES).cloned()).unwrap_or_default();
        set_int(&mut row, "entry", i64::from(id));
        set_text(&mut row, "text", &page.text);
        set_int(&mut row, "next_page", ids.get(i + 1).map_or(0, |&n| i64::from(n)));
        out.rows_mut(PAGES).push(row);
        // A translation row only while it has words.
        let old_loc = was(LOCALES, id);
        if page.locales.iter().any(|t| !t.is_empty()) {
            let mut row = old_loc.or_else(|| before.record.defaults.get(LOCALES).cloned()).unwrap_or_default();
            set_int(&mut row, "entry", i64::from(id));
            for (n, t) in page.locales.iter().enumerate().take(LANGS) {
                record::set_text(&mut row, &locale(n), t);
            }
            out.rows_mut(LOCALES).push(row);
        }
    }
    // Pages taken out that something else still shows stay as they are.
    for &id in &old[ids.len().min(old.len())..] {
        if used_elsewhere(conn, world, id, &old)? {
            for t in [PAGES, LOCALES] {
                if let Some(r) = was(t, id) {
                    out.rows_mut(t).push(r);
                }
            }
        }
    }
    if save.copy || save.first == 0 || ids.is_empty() {
        let r = after.rows_mut(save.table).get_mut(save.at).ok_or_else(|| HistoryError::Other("the record's row is gone".into()))?;
        set_int(r, &save.column, ids.first().map_or(0, |&id| i64::from(id)));
    }
    record::diff_record(h, conn, &before.record, &out)
}
