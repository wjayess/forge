//! The faction editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s).
//!
//! The catalog is every faction `[id, name, parent, reputation slot, templates]`; with a record
//! come the rows the server uses (`row`, and per template `[id, row, creatures, objects]`) and
//! the reputation list's size.

use serde_json::{json, Value};

use crate::db::{Db, Faction};
use crate::records::factions::{FactionRecord, NewFaction, REPUTATION_SLOTS};
use crate::records::record::Record;

use super::editor::{Kind, Shared};

impl Kind for Faction {
    fn extra(rec: &FactionRecord) -> Value {
        json!({
            "row": rec.row,
            "templates": rec.templates.iter().map(|t| json!([t.id, t.row, t.creatures, t.objects])).collect::<Vec<_>>(),
            "slots": REPUTATION_SLOTS,
        })
    }

    fn catalog_json(db: &Db) -> Value {
        let all: Vec<Value> = db.catalog::<Faction>().iter().map(|f| json!([f.id, f.name, f.parent, f.reputation, f.templates])).collect();
        Value::Array(all)
    }

    fn to_save(_: &FactionRecord, _: &Record, _: &Value, _: &Shared) -> Result<(), String> {
        Ok(())
    }

    /// `name`, `parent`, `reputation` (a place in the reputation list) and `like` (a template
    /// whose reactions it copies, 0: none).
    fn to_new(args: &Value, _: Option<&FactionRecord>) -> Result<NewFaction, String> {
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err("it needs a name".into());
        }
        let n = |k: &str| args[k].as_u64().unwrap_or(0) as u32;
        Ok(NewFaction { name, parent: n("parent"), reputation: args["reputation"].as_bool().unwrap_or(false), like: n("like") })
    }
}
