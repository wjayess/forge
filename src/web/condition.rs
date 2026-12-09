//! The Conditions editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s).
//!
//! The catalog is every condition `[id, type, value1..4, flags]` (`rows`) with what each type
//! checks (`groups`, `types`, `options`: [`types::catalog_json`]), from which the page words
//! every condition. With a condition come who names it (`users`: `[kind, id, text]`).

use serde_json::{json, Value};

use crate::db::{Condition, Db};
use crate::records::conditions::{types, ConditionRecord, From, NewCondition, SaveHow};
use crate::records::record::Record;

use super::editor::{Kind, Shared};
use super::wire;

impl Kind for Condition {
    fn extra(rec: &ConditionRecord) -> Value {
        json!({ "users": rec.users.iter().map(|u| json!([u.kind, u.id, u.text])).collect::<Vec<_>>() })
    }

    fn catalog_json(db: &Db) -> Value {
        let mut all = types::catalog_json();
        all["rows"] = json!(*db.catalog::<Condition>());
        all
    }

    /// `how`: `{kind: "all"}`; `{kind: "just_for", table, row, column}` (the row it was opened
    /// from, which gets a copy); `{kind: "use", other, table, row, column}` (that row names
    /// `other` instead).
    fn to_save(_: &ConditionRecord, _: &Record, args: &Value, _: &Shared) -> Result<SaveHow, String> {
        let how = &args["how"];
        Ok(match how["kind"].as_str() {
            Some("all") | None => SaveHow::All,
            Some("just_for") => SaveHow::JustFor(from(how)?),
            Some("use") => SaveHow::Use(from(how)?, how["other"].as_u64().ok_or("no condition to use")? as u32),
            Some(other) => return Err(format!("no way to save called {other}")),
        })
    }

    /// `check`: type, value1..4, flags.
    fn to_new(args: &Value, _: Option<&ConditionRecord>) -> Result<NewCondition, String> {
        let got = args["check"].as_array().ok_or("no check to make")?;
        let mut check = [0i64; 6];
        for (k, v) in got.iter().take(6).enumerate() {
            check[k] = v.as_i64().ok_or("a value that isn't a whole number")?;
        }
        Ok(NewCondition { check })
    }
}

/// The row a condition was opened from, as the page sends it: `table`, `row`, `column`.
fn from(how: &Value) -> Result<From, String> {
    Ok(From {
        table: how["table"].as_str().ok_or("no row it was opened from")?.to_string(),
        row: wire::to_row(&how["row"])?,
        column: how["column"].as_str().ok_or("no column it was opened from")?.to_string(),
    })
}
