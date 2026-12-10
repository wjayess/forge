//! Random suffixes, as the worker handles them ([`crate::records::suffixes`] has their rows:
//! the client's table, and the items' lists that roll each).

use super::*;
use crate::records::suffixes::{self, NewSuffix, SuffixCatalog, SuffixRecord};

pub struct Suffix;

impl RecordKind for Suffix {
    const NAME: &'static str = "suffix";
    const PLURAL: &'static str = "random suffixes";
    const NOUN: &'static str = "random suffix";
    type Loaded = SuffixRecord;
    type Catalog = SuffixCatalog;
    type Save = ();
    type New = NewSuffix;

    fn id(loaded: &SuffixRecord) -> u32 {
        loaded.id
    }

    fn record(loaded: &SuffixRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<SuffixCatalog, HistoryError> {
        Ok(SuffixCatalog { suffixes: suffixes::list(&s.folder.client())? })
    }

    fn load(s: &mut Session, id: u32) -> Result<SuffixRecord, HistoryError> {
        suffixes::load(&mut s.conn, &s.world, s.patch, &s.folder.client(), id)
    }

    fn save(s: &mut Session, before: &SuffixRecord, after: &Record, _: &(), label: &str) -> Result<Saved, HistoryError> {
        let items = suffixes::save_items(&s.folder.client(), after)?;
        let rows = s.record_save::<Self>(label, &items)?;
        Ok(Saved { rows, id: before.id })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &(), label: &str) {
        // (The suffix list itself is sent again after every save, add and delete.)
        if saved.rows > 0 {
            s.send(DbEvent::SuffixesChanged);
        }
        s.notice(saved.message(label));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        suffixes::next_id(&s.folder.client())
    }

    fn add(s: &mut Session, new: &mut NewSuffix) -> Result<Added, HistoryError> {
        let (id, items) = suffixes::new_suffix(&s.folder.client(), new)?;
        let label = format!("Add random suffix {} ({id})", new.name.trim());
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Added { id, label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewSuffix) {
        s.send(DbEvent::SuffixesChanged);
        s.notice(format!("{}.", added.label));
    }

    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        suffixes::plan_delete(&mut s.conn, &s.world, s.patch, &s.folder.client(), id)
    }

    fn delete(s: &mut Session, id: u32, fix: bool) -> Result<Deleted, HistoryError> {
        let plan = Self::plan_delete(s, id)?;
        let rows = suffixes::delete_items(&mut s.conn, &s.world, &plan, fix)?;
        let label = format!("Delete random suffix {} ({id})", plan.name.trim());
        s.history.record(&mut s.conn, &label, &rows)?;
        Ok(Deleted::by(&plan, label))
    }

    fn after_delete(s: &mut Session, _: u32, deleted: &Deleted) {
        s.send(DbEvent::SuffixesChanged);
        s.notice(format!("{}.", deleted.label));
    }
}
