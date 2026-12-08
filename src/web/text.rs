//! The Texts editor's back end for the page: a [`Kind`] (everything else about a web editor
//! is [`super::editor`]'s).
//!
//! The catalog is every text `[id, words, chat type]`; with a text come who shows it (`users`: `[kind,
//! id, text]`, kind "script" (a packed script key), "creature", "object" or "note").

use serde_json::{json, Value};

use crate::db::{Db, Text};
use crate::records::broadcast::text::{NewText, TextRecord};
use crate::records::record::Record;

use super::editor::{Kind, Shared};

impl Kind for Text {
    fn extra(rec: &TextRecord) -> Value {
        json!({ "users": rec.users.iter().map(|u| json!([u.kind, u.id, u.text])).collect::<Vec<_>>() })
    }

    fn catalog_json(db: &Db) -> Value {
        Value::Array(db.catalog::<Text>().iter().map(|t| json!([t.id, t.words, t.chat_type])).collect())
    }

    fn to_save(_: &TextRecord, _: &Record, _: &Value, _: &Shared) -> Result<(), String> {
        Ok(())
    }

    /// `words` and `chat_type` (how it is said).
    fn to_new(args: &Value, _: Option<&TextRecord>) -> Result<NewText, String> {
        let words = args["words"].as_str().unwrap_or("").trim().to_string();
        if words.is_empty() {
            return Err("it needs its words".into());
        }
        Ok(NewText { words, chat_type: args["chat_type"].as_u64().unwrap_or(0) as u32 })
    }
}
