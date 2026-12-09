//! Conditions, as the worker handles them for the Conditions editor
//! ([`crate::records::conditions`] has their rows).

use super::*;
use crate::records::conditions::{self, ConditionRecord, NamedBy, NewCondition, SaveHow, Summary};

pub struct Condition;

impl Session {
    /// Run `f` with what names every condition (read again when the database was written
    /// since it was read).
    fn with_named<T>(&mut self, f: impl FnOnce(&mut Conn, &str, &mut History, &NamedBy) -> Result<T, HistoryError>) -> Result<T, HistoryError> {
        let now = self.history.stamp();
        if self.named_conditions.as_ref().is_none_or(|(at, _)| *at != now) {
            let named = NamedBy::read(&mut self.conn, &self.world, self.patch)?;
            self.named_conditions = Some((now, named));
        }
        let Some((_, named)) = &self.named_conditions else { unreachable!("read above") };
        f(&mut self.conn, &self.world, &mut self.history, named)
    }
}

impl RecordKind for Condition {
    const NAME: &'static str = "condition";
    const PLURAL: &'static str = "conditions";
    type Loaded = ConditionRecord;
    type Catalog = Vec<Summary>;
    type Save = SaveHow;
    type New = NewCondition;

    fn id(loaded: &ConditionRecord) -> u32 {
        loaded.id
    }

    fn record(loaded: &ConditionRecord) -> &Record {
        &loaded.record
    }

    /// The list (asked when the editor opens and after each change): what names each
    /// condition is read again with it, so changes made outside forge show too.
    fn catalog(s: &mut Session) -> Result<Vec<Summary>, HistoryError> {
        s.named_conditions = None;
        conditions::index(&mut s.conn, &s.world)
    }

    fn load(s: &mut Session, id: u32) -> Result<ConditionRecord, HistoryError> {
        s.with_named(|conn, world, _, named| conditions::load(conn, world, named, id))
    }

    /// For all, or a copy just for the row it was opened from (then the copy opens).
    fn save(s: &mut Session, before: &ConditionRecord, after: &Record, how: &SaveHow, label: &str) -> Result<Saved, HistoryError> {
        let (items, id) = conditions::save_items(&mut s.history, &mut s.conn, before.id, &before.record, after, how)?;
        Ok(Saved { rows: s.record_save::<Self>(label, &items)?, id })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &SaveHow, label: &str) {
        s.changed(saved.message(label));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        conditions::next_id(&mut s.conn, &s.world)
    }

    fn add(s: &mut Session, new: &mut NewCondition) -> Result<Added, HistoryError> {
        let (id, items) = conditions::new_condition(&mut s.conn, &s.world, &mut s.history, new)?;
        let label = format!("Add condition {id}");
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Added { id, label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewCondition) {
        s.changed(format!("{}.", added.label));
    }

    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        s.with_named(|conn, world, _, named| conditions::plan_delete(conn, world, named, id))
    }

    fn delete(s: &mut Session, id: u32, _fix: bool) -> Result<Deleted, HistoryError> {
        let plan = Self::plan_delete(s, id)?;
        if let Some(b) = plan.blockers.first() {
            return Err(HistoryError::Other(b.clone()));
        }
        let items = s.with_named(|conn, world, h, named| conditions::delete_items(h, conn, world, named, id))?;
        let label = format!("Delete condition {id}");
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Deleted { label, kept: Vec::new(), spawns: Vec::new(), quests: false })
    }

    fn after_delete(s: &mut Session, _: u32, deleted: &Deleted) {
        s.changed(format!("{}.", deleted.label));
    }
}
