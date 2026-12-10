//! The spell editor's back end for the page: a [`Kind`] (everything else about a web editor
//! is [`super::editor`]'s).
//!
//! The catalog is every spell `[id, name, rank]`; what an effect's numbers mean is the
//! page's (`ui/src/editors/spell/`). With a record come what names it (`users`, `[kind, id,
//! line]`), whether the client has the spell too (`in_client`) and the columns shown as the
//! server's corrections have them (`corrected`).

use serde_json::{json, Value};

use crate::db::{Db, Spell};
use crate::records::record::Record;
use crate::records::spells::{NewSpell, SpellRecord};

use super::editor::{Kind, Shared};

impl Kind for Spell {
    fn extra(loaded: &SpellRecord) -> Value {
        let users: Vec<Value> = loaded.users.iter().map(|by| json!([by.kind(), by.id(), by.text()])).collect();
        json!({ "users": users, "in_client": loaded.in_client, "corrected": loaded.corrected() })
    }

    fn catalog_json(db: &Db) -> Value {
        let spells: Vec<Value> = db.catalog::<Spell>().spells.iter().map(|s| json!([s.id, s.name, s.rank])).collect();
        json!({ "spells": spells })
    }

    fn to_save(_: &SpellRecord, _: &Record, _: &Value, _: &Shared) -> Result<(), String> {
        Ok(())
    }

    /// `name`, and `like`: the spell it starts as a copy of (0: none).
    fn to_new(args: &Value, _: Option<&SpellRecord>) -> Result<NewSpell, String> {
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err("it needs a name".into());
        }
        Ok(NewSpell { name, like: args["like"].as_u64().unwrap_or(0) as u32 })
    }
}
