//! Scripts for the page ([`crate::records::scripts`]): the Scripts editor's [`Kind`], and the
//! calls a script box beside any record uses (the page's `lists/scripts/`):
//!
//! - `script.read {table, id}` → a script as [`script_json`] (id 0 or one with no steps: an
//!   empty one to fill);
//! - `script.free {table, prefer, avoid}` → an id for a new script (`prefer` when free, never
//!   one of `avoid`: ids already handed out for this save);
//! - `script.index {table}` → `[[id, steps, note, users, first user]]`, for "Shared…";
//! - `script.commands` → what each step can do ([`commands::catalog_json`]) and the tables.
//!
//! A record's save carries the scripts edited beside it as `scripts: [{table, id, before,
//! after}]`, and the texts edited in place (a Say step's lines, its gossip's words) as
//! `texts: [{id, before, after}]` ([`scripts_save`]; the texts' calls: [`super::text`]).

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::db::{Db, NewScript, Script};
use crate::records::record::Record;
use crate::records::broadcast::text::TextSave;
use crate::records::scripts::{self, commands, Key, ScriptRecord, ScriptSave, ScriptTable, ScriptsSave, User};

use super::editor::{Kind, Shared};
use super::{wire, WebMsgs, WebOut};

fn user_json(u: &User) -> Value {
    json!([u.kind, u.id, u.text])
}

/// A script as the page reads it: its table, id, rows and who runs it.
pub fn script_json(s: &ScriptRecord) -> Value {
    json!({
        "table": s.key.table.table,
        "id": s.key.id,
        "record": wire::record(&s.record),
        "users": s.users.iter().map(user_json).collect::<Vec<_>>(),
    })
}

fn table_of(args: &Value) -> Result<&'static ScriptTable, String> {
    let name = args["table"].as_str().unwrap_or("");
    scripts::table(name).ok_or_else(|| format!("no script table {name}"))
}

/// Every script table, as `[table, title, help, delays]`.
fn tables_json() -> Value {
    Value::Array(scripts::TABLES.iter().map(|t| json!([t.table, t.title, t.help, t.delays])).collect())
}

/// Answers the script boxes' calls (reads on the worker: [`Db::answer`]).
pub fn drive(mut db: ResMut<Db>, msgs: Res<WebMsgs>, mut out: ResMut<WebOut>) {
    for c in msgs.calls("script.read") {
        let id = c.args["id"].as_u64().unwrap_or(0) as u32;
        match table_of(c.args) {
            Ok(table) => db.answer(c.id, move |s| {
                let read = s.script(Key { table, id }).map_err(|e| format!("Reading {} {id}: {e}", table.title))?;
                Ok(script_json(&read))
            }),
            Err(e) => out.reply(c.id, Err(e)),
        }
    }
    for c in msgs.calls("script.free") {
        let prefer = c.args["prefer"].as_u64().unwrap_or(0) as u32;
        let avoid: Vec<u32> = c.args["avoid"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|v| v as u32).collect();
        match table_of(c.args) {
            Ok(table) => db.answer(c.id, move |s| {
                s.script_id(table, prefer, &avoid).map(Value::from).map_err(|e| format!("A new {} id: {e}", table.title.to_lowercase()))
            }),
            Err(e) => out.reply(c.id, Err(e)),
        }
    }
    for c in msgs.calls("script.index") {
        match table_of(c.args) {
            Ok(table) => db.answer(c.id, move |s| {
                let all = s.scripts_of(table).map_err(|e| format!("Reading the {}s: {e}", table.title.to_lowercase()))?;
                Ok(Value::Array(
                    all.iter()
                        .map(|x| json!([x.id, x.steps, x.comment, x.users.len(), x.users.first().map(|u| u.text.as_str()).unwrap_or("")]))
                        .collect(),
                ))
            }),
            Err(e) => out.reply(c.id, Err(e)),
        }
    }
    for c in msgs.calls("script.commands") {
        let mut all = commands::catalog_json();
        all["tables"] = tables_json();
        out.reply(c.id, Ok(all));
    }
}

/// The scripts and texts a record's save carries (`args.scripts`, `args.texts`), each as read
/// and as edited.
pub fn scripts_save(args: &Value) -> Result<ScriptsSave, String> {
    let mut texts = Vec::new();
    for t in args["texts"].as_array().into_iter().flatten() {
        let id = t["id"].as_u64().filter(|&v| v > 0).ok_or("a text without its id")? as u32;
        let before = wire::to_record(&t["before"], &Record::default())?;
        let after = wire::to_record(&t["after"], &Record::default())?;
        texts.push(TextSave { id, before, after });
    }
    let mut out = Vec::new();
    for s in args["scripts"].as_array().into_iter().flatten() {
        let table = table_of(s)?;
        let id = s["id"].as_u64().ok_or("a script without its id")? as u32;
        if id == 0 {
            return Err(format!("a {} without an id", table.title.to_lowercase()));
        }
        let before = wire::to_record(&s["before"], &Record::default())?;
        let after = wire::to_record(&s["after"], &Record::default())?;
        out.push(ScriptSave { table, id, before, after });
    }
    Ok(ScriptsSave { scripts: out, texts })
}

impl Kind for Script {
    const ALSO: &'static [&'static str] = &["read", "free", "index", "commands"];

    fn extra(s: &ScriptRecord) -> Value {
        script_json(s)
    }

    /// `{tables, scripts: [[key, table, id, steps, note, users, first user]]}`.
    fn catalog_json(db: &Db) -> Value {
        let all: Vec<Value> = db
            .catalog::<Script>()
            .iter()
            .map(|x| {
                let key = Key { table: x.table, id: x.id }.pack();
                json!([key, x.table.table, x.id, x.steps, x.comment, x.users.len(), x.users.first().map(|u| u.text.as_str()).unwrap_or("")])
            })
            .collect();
        json!({ "tables": tables_json(), "scripts": all })
    }

    /// The texts its Say steps show, edited in place (and any script it starts).
    fn to_save(_: &ScriptRecord, _: &Record, args: &Value, _: &Shared) -> Result<ScriptsSave, String> {
        scripts_save(args)
    }

    /// `command`: the first step's; `comment`: its note.
    fn to_new(args: &Value, _: Option<&ScriptRecord>) -> Result<NewScript, String> {
        Ok(NewScript {
            command: args["command"].as_u64().unwrap_or(0) as u32,
            comment: args["comment"].as_str().unwrap_or("").to_string(),
        })
    }
}
