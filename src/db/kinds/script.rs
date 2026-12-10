//! Scripts, as the worker handles them for the Scripts editor ([`crate::records::scripts`] has
//! their rows). A script's id here is its [`Key`] packed into one number (table and id), so
//! every table's scripts share one list.

use super::*;
use crate::records::scripts::{self, Key, ScriptRecord, ScriptSave, ScriptsSave, Summary};

pub struct Script;

/// What the ✚ New script wizard asks for: a generic script's first step and its note.
pub struct NewScript {
    pub command: u32,
    pub comment: String,
}

fn key(id: u32) -> Result<Key, HistoryError> {
    Key::unpack(id).ok_or_else(|| HistoryError::Other(format!("no script {id}")))
}

impl RecordKind for Script {
    const NAME: &'static str = "script";
    const PLURAL: &'static str = "scripts";
    type Loaded = ScriptRecord;
    type Catalog = Vec<Summary>;
    /// The texts its Say steps show (and any script it starts), edited in place.
    type Save = ScriptsSave;
    type New = NewScript;

    fn id(loaded: &ScriptRecord) -> u32 {
        loaded.key.pack()
    }

    fn record(loaded: &ScriptRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<Vec<Summary>, HistoryError> {
        scripts::catalog(&mut s.conn, &s.world)
    }

    fn load(s: &mut Session, id: u32) -> Result<ScriptRecord, HistoryError> {
        s.script(key(id)?)
    }

    fn save(s: &mut Session, before: &ScriptRecord, after: &Record, with: &ScriptsSave, label: &str) -> Result<Saved, HistoryError> {
        let save = ScriptSave { table: before.key.table, id: before.key.id, before: before.record.clone(), after: after.clone() };
        let mut items = scripts::save_items(&mut s.history, &mut s.conn, &save)?;
        // Its own steps are the record's: one carried beside it as well would be written twice.
        let mine = |x: &&ScriptSave| x.table.table == before.key.table.table && x.id == before.key.id;
        for x in with.scripts.iter().filter(|x| !mine(x)) {
            items.extend(scripts::save_items(&mut s.history, &mut s.conn, x)?);
        }
        for t in &with.texts {
            items.extend(t.items(&mut s.history, &mut s.conn)?);
        }
        Ok(Saved { rows: s.record_save::<Self>(label, &items)?, id: before.key.pack() })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &ScriptsSave, label: &str) {
        s.changed(saved.message(label));
    }

    /// The next generic script's own id (the only kind the wizard makes; shown, not packed).
    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        let t = scripts::table("generic_scripts").expect("listed");
        scripts::free_id(&mut s.conn, &s.world, t, 0, &[])
    }

    fn add(s: &mut Session, new: &mut NewScript) -> Result<Added, HistoryError> {
        let (id, items) = scripts::new_generic(&mut s.conn, &s.world, &mut s.history, new.command, new.comment.trim())?;
        let label = format!("Add generic script {id}");
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Added { id: Key { table: scripts::table("generic_scripts").expect("listed"), id }.pack(), label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewScript) {
        s.changed(format!("{}.", added.label));
    }

    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        scripts::plan_delete(&mut s.conn, &s.world, key(id)?)
    }

    fn delete(s: &mut Session, id: u32, _fix: bool) -> Result<Deleted, HistoryError> {
        let k = key(id)?;
        let plan = scripts::plan_delete(&mut s.conn, &s.world, k)?;
        if let Some(b) = plan.blockers.first() {
            return Err(HistoryError::Other(b.clone()));
        }
        let items = scripts::delete_items(&mut s.history, &mut s.conn, &s.world, k)?;
        let label = format!("Delete {} {}", k.table.title.to_lowercase(), k.id);
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Deleted { label, kept: Vec::new(), spawns: Vec::new(), quests: false })
    }

    fn after_delete(s: &mut Session, _: u32, deleted: &Deleted) {
        s.changed(format!("{}.", deleted.label));
    }
}
