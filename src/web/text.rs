//! Broadcast texts for the page's inline text editor (`ui/src/lists/text/`), which edits a
//! text in place wherever something shows it (a script's Say step, a gossip greeting or
//! option); the texts are saved in that record's change ([`super::script::scripts_save`]).
//!
//! - `text.read {ids}` → `{texts: [{id, record, uses, users}], defaults, next}`: each text
//!   that exists (its rows, how many places in the database show it, who: `[kind, id,
//!   text]`), the tables' defaults for a new text, and the id the next new one gets;
//! - `text.index` → `[[id, words, chat type]]`: every text, for the editor's picker.

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::Db;

use super::{wire, WebMsgs};

/// Answers the inline text editor's calls (reads on the worker: [`Db::answer`]).
pub fn drive(mut db: ResMut<Db>, msgs: Res<WebMsgs>) {
    for c in msgs.calls("text.read") {
        let ids: Vec<u32> = c.args["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|v| v as u32).filter(|&v| v > 0).collect();
        db.answer(c.id, move |s| {
            let (texts, defaults, next) = s.broadcast_read(&ids).map_err(|e| format!("Reading the texts: {e}"))?;
            let texts: Vec<Value> = texts
                .iter()
                .map(|t| {
                    json!({
                        "id": t.id,
                        "record": wire::record(&t.record),
                        "uses": t.uses,
                        "users": t.users.iter().map(|u| json!([u.kind, u.id, u.text])).collect::<Vec<_>>(),
                    })
                })
                .collect();
            Ok(json!({ "texts": texts, "defaults": wire::record(&defaults), "next": next }))
        });
    }
    for c in msgs.calls("text.index") {
        db.answer(c.id, |s| {
            let all = s.broadcast_texts().map_err(|e| format!("Reading the texts: {e}"))?;
            Ok(Value::Array(all.into_iter().map(|t| json!([t.id, t.words, t.chat_type])).collect()))
        });
    }
}
