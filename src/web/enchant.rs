//! The enchantment editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s).
//!
//! The catalog is every enchantment `[id, tooltip line]` and how many effects one holds; what
//! an effect's numbers mean is the page's (`ui/src/editors/enchant/shared.tsx`). With a
//! record comes what gives it (`users`, `[kind, id, line]`: the random suffixes, then the
//! spells).

use serde_json::{json, Value};

use crate::db::{Db, Enchant};
use crate::records::enchants::{EnchantRecord, NewEnchant, EFFECTS};
use crate::records::record::Record;

use super::editor::{Kind, Shared};

impl Kind for Enchant {
    fn extra(loaded: &EnchantRecord) -> Value {
        let users: Vec<Value> = loaded.given_by.iter().map(|by| json!([by.kind(), by.id(), by.text()])).collect();
        json!({ "users": users })
    }

    fn catalog_json(db: &Db) -> Value {
        let enchants: Vec<Value> = db.catalog::<Enchant>().enchants.iter().map(|e| json!([e.id, e.name])).collect();
        json!({ "enchants": enchants, "effects": EFFECTS })
    }

    fn to_save(_: &EnchantRecord, _: &Record, _: &Value, _: &Shared) -> Result<(), String> {
        Ok(())
    }

    /// `name` (its tooltip line), and `like`: the enchantment it starts as a copy of (0: none).
    fn to_new(args: &Value, _: Option<&EnchantRecord>) -> Result<NewEnchant, String> {
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err("it needs a tooltip line".into());
        }
        Ok(NewEnchant { name, like: args["like"].as_u64().unwrap_or(0) as u32 })
    }
}
