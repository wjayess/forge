//! Item sets, as the worker handles them ([`crate::records::item_sets`] has their rows: the
//! client's table, and the items naming each set).

use super::*;
use crate::records::item_sets::{self, NewSet, SetCatalog, SetRecord};

pub struct ItemSet;

impl RecordKind for ItemSet {
    const NAME: &'static str = "itemset";
    const PLURAL: &'static str = "item sets";
    const NOUN: &'static str = "item set";
    type Loaded = SetRecord;
    type Catalog = SetCatalog;
    type Save = ();
    type New = NewSet;

    fn id(loaded: &SetRecord) -> u32 {
        loaded.id
    }

    fn record(loaded: &SetRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<SetCatalog, HistoryError> {
        Ok(SetCatalog { sets: item_sets::list(&s.folder.client())?, items: crate::records::items::list(&mut s.conn, &s.world, s.patch)? })
    }

    fn load(s: &mut Session, id: u32) -> Result<SetRecord, HistoryError> {
        item_sets::load(&s.folder.client(), id)
    }

    fn save(s: &mut Session, before: &SetRecord, after: &Record, _: &(), label: &str) -> Result<Saved, HistoryError> {
        let items = item_sets::save_items(&mut s.conn, &mut s.history, &s.folder.client(), s.patch, after)?;
        let rows = s.record_save::<Self>(label, &items)?;
        Ok(Saved { rows, id: before.id })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &(), label: &str) {
        // (The set list itself is sent again after every save, add and delete.)
        if saved.rows > 0 {
            s.send(DbEvent::ItemSetsChanged);
        }
        s.notice(saved.message(label));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        item_sets::next_id(&s.folder.client())
    }

    fn add(s: &mut Session, new: &mut NewSet) -> Result<Added, HistoryError> {
        let (id, items) = item_sets::new_set(&mut s.conn, &mut s.history, &s.folder.client(), s.patch, new)?;
        let label = format!("Add item set {} ({id})", new.name.trim());
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Added { id, label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewSet) {
        s.send(DbEvent::ItemSetsChanged);
        s.notice(format!("{}.", added.label));
    }

    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        item_sets::plan_delete(&mut s.conn, &s.world, &s.folder.client(), id)
    }

    fn delete(s: &mut Session, id: u32, fix: bool) -> Result<Deleted, HistoryError> {
        let plan = Self::plan_delete(s, id)?;
        let rows = item_sets::delete_items(&mut s.conn, &s.world, &plan, fix)?;
        let label = format!("Delete item set {} ({id})", plan.name.trim());
        s.history.record(&mut s.conn, &label, &rows)?;
        Ok(Deleted::by(&plan, label))
    }

    fn after_delete(s: &mut Session, _: u32, deleted: &Deleted) {
        s.send(DbEvent::ItemSetsChanged);
        s.notice(format!("{}.", deleted.label));
    }
}
