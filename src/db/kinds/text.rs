//! Broadcast texts, as the worker handles them for the Texts editor
//! ([`crate::records::broadcast::text`] has their rows).

use super::*;
use crate::records::broadcast::{self, text::{self, NewText, TextRecord}, TextSummary};

pub struct Text;

impl RecordKind for Text {
    const NAME: &'static str = "text";
    const PLURAL: &'static str = "texts";
    type Loaded = TextRecord;
    type Catalog = Vec<TextSummary>;
    type Save = ();
    type New = NewText;

    fn id(loaded: &TextRecord) -> u32 {
        loaded.id
    }

    fn record(loaded: &TextRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<Vec<TextSummary>, HistoryError> {
        broadcast::index(&mut s.conn, &s.world)
    }

    fn load(s: &mut Session, id: u32) -> Result<TextRecord, HistoryError> {
        text::load(&mut s.conn, &s.world, s.patch, id)
    }

    fn save(s: &mut Session, before: &TextRecord, after: &Record, _: &(), label: &str) -> Result<Saved, HistoryError> {
        let items = text::save_items(&mut s.history, &mut s.conn, before.id, &before.record, after)?;
        Ok(Saved { rows: s.record_save::<Self>(label, &items)?, id: before.id })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &(), label: &str) {
        s.changed(saved.message(label));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        broadcast::next_id(&mut s.conn, &s.world)
    }

    fn add(s: &mut Session, new: &mut NewText) -> Result<Added, HistoryError> {
        let (id, items) = text::new_text(&mut s.conn, &s.world, &mut s.history, new)?;
        let label = format!("Add text {id}");
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Added { id, label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewText) {
        s.changed(format!("{}.", added.label));
    }

    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        text::plan_delete(&mut s.conn, &s.world, s.patch, id)
    }

    fn delete(s: &mut Session, id: u32, _fix: bool) -> Result<Deleted, HistoryError> {
        let plan = text::plan_delete(&mut s.conn, &s.world, s.patch, id)?;
        if let Some(b) = plan.blockers.first() {
            return Err(HistoryError::Other(b.clone()));
        }
        let items = text::delete_items(&mut s.history, &mut s.conn, &s.world, s.patch, id)?;
        let label = format!("Delete text {id}");
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Deleted { label, kept: Vec::new(), spawns: Vec::new(), quests: false })
    }

    fn after_delete(s: &mut Session, _: u32, deleted: &Deleted) {
        s.changed(format!("{}.", deleted.label));
    }
}
