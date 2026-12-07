//! Readable text edited beside an item or gameobject (the page's `lists/pages.tsx`;
//! [`crate::records::pages`]):
//!
//! - `pages.load {id}` → `{missing, pages: [{id, text, locales}], users}`: the text starting at
//!   page `id` (0: none) and who shows it (`[[what, entry, name]]`);
//! - `pages.index` → `[[first page, first words, pages]]`: every text, for "Shared…";
//! - [`pages_save`]: the save's `pages` argument, for the record's save.

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::Db;
use crate::records::pages::{Page, PagesSave, LANGS};

use super::WebMsgs;

/// Answers the pages box's calls (on the worker: [`Db::answer`]).
pub fn drive(mut db: ResMut<Db>, msgs: Res<WebMsgs>) {
    for c in msgs.calls("pages.load") {
        let first = c.args["id"].as_u64().unwrap_or(0) as u32;
        db.answer(c.id, move |s| {
            let (text, users) = s.text(first).map_err(|e| format!("Reading text {first}: {e}"))?;
            Ok(json!({
                "missing": text.missing,
                "pages": text.pages.iter().map(|p| json!({ "id": p.id, "text": p.text, "locales": p.locales })).collect::<Vec<_>>(),
                "users": users.iter().map(|(k, e, n)| json!([k, e, n])).collect::<Vec<_>>(),
            }))
        });
    }
    for c in msgs.calls("pages.index") {
        db.answer(c.id, |s| {
            let texts = s.texts().map_err(|e| format!("Reading the texts: {e}"))?;
            Ok(Value::Array(texts.into_iter().map(|(id, words, n)| json!([id, words, n])).collect()))
        });
    }
}

/// The page's pages save (`args.pages`: `{first, pages, copy, column}`) for the record's
/// `table` row `at`; none when the text wasn't changed.
pub fn pages_save(args: &Value, table: &'static str, at: usize) -> Result<Option<PagesSave>, String> {
    let p = &args["pages"];
    if p.is_null() {
        return Ok(None);
    }
    let words = |v: &Value| v.as_str().unwrap_or("").to_string();
    let pages = p["pages"]
        .as_array()
        .ok_or("a pages save without its pages")?
        .iter()
        .map(|g| Page {
            id: g["id"].as_u64().unwrap_or(0) as u32,
            text: words(&g["text"]),
            locales: (0..LANGS).map(|n| words(&g["locales"][n])).collect(),
        })
        .collect();
    Ok(Some(PagesSave {
        first: p["first"].as_u64().unwrap_or(0) as u32,
        pages,
        copy: p["copy"].as_bool().unwrap_or(false),
        table,
        at,
        column: p["column"].as_str().ok_or("a pages save without its column")?.to_string(),
    }))
}
