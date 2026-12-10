//! The random suffix editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s).
//!
//! The catalog is every suffix `[id, name]` and how many enchantments one holds; the page
//! names a suffix by what it gives, and an enchantment, from `names.dbc`. With a record come
//! the items whose list rolls it (`users`, `[kind, id, line]`, the first of `users_total`) and
//! one of them to show the suffix on (`sample`: `[name, its quality's colour]`).

use serde_json::{json, Value};

use crate::db::{Db, Suffix};
use crate::records::record::Record;
use crate::records::suffixes::{NewSuffix, SuffixRecord, ENCHANTS};

use super::editor::{Kind, Shared};
use super::item::quality_colour;

impl Kind for Suffix {
    fn extra(loaded: &SuffixRecord) -> Value {
        let users: Vec<Value> = loaded.users.iter().map(|user| json!(["item", user.id(), user.text()])).collect();
        let sample = loaded.sample.as_ref().map(|(name, quality)| json!([name, quality_colour(*quality)]));
        json!({ "users": users, "users_total": loaded.users_total, "sample": sample })
    }

    fn catalog_json(db: &Db) -> Value {
        let suffixes: Vec<Value> = db.catalog::<Suffix>().suffixes.iter().map(|s| json!([s.id, s.name])).collect();
        json!({ "suffixes": suffixes, "enchants": ENCHANTS })
    }

    fn to_save(_: &SuffixRecord, _: &Record, _: &Value, _: &Shared) -> Result<(), String> {
        Ok(())
    }

    /// `name`, and `like`: the suffix whose enchantments it starts with (0: none).
    fn to_new(args: &Value, _: Option<&SuffixRecord>) -> Result<NewSuffix, String> {
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err("it needs a name".into());
        }
        Ok(NewSuffix { name, like: args["like"].as_u64().unwrap_or(0) as u32 })
    }
}
