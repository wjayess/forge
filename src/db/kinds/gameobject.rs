//! Gameobjects, as the worker handles them ([`crate::records::gameobjects`] has their rows).

use super::*;
use crate::records::gameobjects::{self, GoRecord, GoSummary, NewGo};

pub struct GameObject;

impl RecordKind for GameObject {
    const NAME: &'static str = "gameobject";
    const PLURAL: &'static str = "gameobjects";
    type Loaded = GoRecord;
    type Catalog = Vec<GoSummary>;
    type Save = Attachments;
    type New = NewGo;

    fn id(loaded: &GoRecord) -> u32 {
        loaded.entry
    }

    fn record(loaded: &GoRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<Vec<GoSummary>, HistoryError> {
        gameobjects::list(&mut s.conn, &s.world, s.patch)
    }

    fn load(s: &mut Session, id: u32) -> Result<GoRecord, HistoryError> {
        gameobjects::load(&mut s.conn, &s.world, s.patch, id)
    }

    fn save(s: &mut Session, before: &GoRecord, after: &Record, with: &Attachments, label: &str) -> Result<Saved, HistoryError> {
        let (after, mut items) = with.own_items(s, after)?;
        items.extend(gameobjects::save_all(&mut s.history, &mut s.conn, &s.world, s.patch, before, &after, &with.lists)?);
        let rows = s.record_save::<Self>(label, &items)?;
        if with.lock.is_some() {
            s.send_lock_table();
        }
        Ok(Saved { rows, id: before.entry })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &Attachments, label: &str) {
        s.template_changed(SpawnKind::GameObject, saved.id, saved.message(label));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        gameobjects::next_entry(&mut s.conn, &s.world)
    }

    fn add(s: &mut Session, new: &mut NewGo) -> Result<Added, HistoryError> {
        new.entry = Self::next_id(s)?;
        let label = format!("Add gameobject {} ({})", new.name.trim(), new.entry);
        let items = gameobjects::new_gameobject(&mut s.conn, &s.world, new)?;
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Added { id: new.entry, label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewGo) {
        s.template_changed(SpawnKind::GameObject, added.id, format!("{}.", added.label));
    }

    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        crate::records::gameobjects::delete::plan(&mut s.conn, &s.world, &s.folder.root, s.patch, id)
    }

    fn delete(s: &mut Session, id: u32, fix: bool) -> Result<Deleted, HistoryError> {
        let plan = Self::plan_delete(s, id)?;
        let items = crate::records::gameobjects::delete::items(&mut s.conn, &s.world, &plan, fix)?;
        let label = format!("Delete gameobject {} ({id})", plan.name.trim());
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Deleted::by(&plan, label))
    }

    fn after_delete(s: &mut Session, id: u32, deleted: &Deleted) {
        s.template_deleted(SpawnKind::GameObject, id, deleted);
    }
}
