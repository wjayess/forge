//! Creatures, as the worker handles them ([`crate::records::creatures`] has their rows).

use super::*;
use crate::records::creatures::{self, CreatureRecord, CreatureSummary, NewCreature};

pub struct Creature;

/// What a creature's save carries besides its rows.
pub struct CreatureSave {
    /// The lists edited with it (drops, weapons, gossip…), saved in the same change.
    pub lists: Vec<crate::records::lists::AttachedSave>,
    /// Other creatures' own vendor or trainer rows made shared lists in the same change.
    pub promotes: Vec<crate::records::lists::Promote>,
    /// Scripts edited with it (its AI events', its gossip's, its spell list's).
    pub scripts: Vec<crate::records::scripts::ScriptSave>,
}

impl RecordKind for Creature {
    const NAME: &'static str = "creature";
    const PLURAL: &'static str = "creatures";
    type Loaded = CreatureRecord;
    type Catalog = Vec<CreatureSummary>;
    type Save = CreatureSave;
    type New = NewCreature;

    fn id(loaded: &CreatureRecord) -> u32 {
        loaded.entry
    }

    fn record(loaded: &CreatureRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<Vec<CreatureSummary>, HistoryError> {
        creatures::list(&mut s.conn, &s.world, s.patch)
    }

    fn load(s: &mut Session, id: u32) -> Result<CreatureRecord, HistoryError> {
        creatures::load(&mut s.conn, &s.world, s.patch, id)
    }

    fn save(s: &mut Session, before: &CreatureRecord, after: &Record, with: &CreatureSave, label: &str) -> Result<Saved, HistoryError> {
        let mut items = creatures::save_all(&mut s.history, &mut s.conn, &s.world, s.patch, before, after, &with.lists, &with.promotes)?;
        items.extend(crate::records::scripts::saves_items(&mut s.history, &mut s.conn, &with.scripts)?);
        Ok(Saved { rows: s.record_save::<Self>(label, &items)?, id: before.entry })
    }

    fn after_save(s: &mut Session, saved: &Saved, with: &CreatureSave, label: &str) {
        let message = saved.message(label);
        let weapons = with.lists.iter().any(|a| a.before.kind.key == crate::records::lists::EQUIPMENT.key);
        if weapons {
            // What creatures hold: the templates and every spawn's look (a shared set dresses
            // others too).
            s.reload_templates();
            s.send_templates();
            s.send(DbEvent::Changed { removed: Vec::new(), updated: Vec::new(), reload: true, message });
        } else {
            s.template_changed(SpawnKind::Creature, saved.id, message);
        }
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        creatures::next_creature_entry(&mut s.conn, &s.world)
    }

    fn add(s: &mut Session, new: &mut NewCreature) -> Result<Added, HistoryError> {
        new.entry = Self::next_id(s)?;
        let label = format!("Add creature {} ({})", new.name.trim(), new.entry);
        let items = creatures::new_creature(&mut s.conn, &s.world, new)?;
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Added { id: new.entry, label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewCreature) {
        s.template_changed(SpawnKind::Creature, added.id, format!("{}.", added.label));
    }

    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        crate::records::creatures::delete::plan(&mut s.conn, &s.world, &s.folder.root, s.patch, id)
    }

    fn delete(s: &mut Session, id: u32, fix: bool) -> Result<Deleted, HistoryError> {
        let plan = Self::plan_delete(s, id)?;
        let items = crate::records::creatures::delete::items(&mut s.conn, &s.world, &plan, fix)?;
        let label = format!("Delete creature {} ({id})", plan.name.trim());
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Deleted::by(&plan, label))
    }

    fn after_delete(s: &mut Session, id: u32, deleted: &Deleted) {
        s.template_deleted(SpawnKind::Creature, id, deleted);
    }
}
