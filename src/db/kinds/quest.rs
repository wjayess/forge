//! Quests, as the worker handles them ([`crate::records::quests`] has their rows).

use super::*;
use crate::records::quests::{self, NewQuest, QuestRecord, QuestSummary};

pub struct Quest;

/// What a quest's save carries besides its rows.
pub struct QuestSave {
    /// The items that start it, as edited.
    pub starters: Vec<u32>,
    /// Its start and end scripts, edited with it.
    pub scripts: Vec<crate::records::scripts::ScriptSave>,
}

impl RecordKind for Quest {
    const NAME: &'static str = "quest";
    const PLURAL: &'static str = "quests";
    type Loaded = QuestRecord;
    type Catalog = Vec<QuestSummary>;
    type Save = QuestSave;
    type New = NewQuest;

    fn id(loaded: &QuestRecord) -> u32 {
        loaded.entry
    }

    fn record(loaded: &QuestRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<Vec<QuestSummary>, HistoryError> {
        quests::list(&mut s.conn, &s.world, s.patch)
    }

    fn load(s: &mut Session, id: u32) -> Result<QuestRecord, HistoryError> {
        quests::load(&mut s.conn, &s.world, s.patch, id)
    }

    fn save(s: &mut Session, before: &QuestRecord, after: &Record, with: &QuestSave, label: &str) -> Result<Saved, HistoryError> {
        let mut items = quests::save_items(&mut s.history, &mut s.conn, before, after, &with.starters)?;
        items.extend(crate::records::scripts::saves_items(&mut s.history, &mut s.conn, &with.scripts)?);
        Ok(Saved { rows: s.record_save::<Self>(label, &items)?, id: before.entry })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &QuestSave, label: &str) {
        s.changed(saved.message(label));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        quests::next_quest_entry(&mut s.conn, &s.world)
    }

    fn add(s: &mut Session, new: &mut NewQuest) -> Result<Added, HistoryError> {
        new.entry = Self::next_id(s)?;
        let label = format!("Add quest {} ({})", new.title.trim(), new.entry);
        let items = quests::new_quest(&mut s.conn, &s.world, s.patch, new)?;
        s.history.record(&mut s.conn, &label, &items)?;
        // The templates in memory follow the flag it may have set.
        if new.make_giver {
            for (object, id) in [new.giver, new.ender] {
                if let (false, Some(t)) = (object, s.creatures.get_mut(&id)) {
                    t.npc_flags |= quests::QUESTGIVER_FLAG as u32;
                }
            }
        }
        Ok(Added { id: new.entry, label })
    }

    fn after_add(s: &mut Session, added: &Added, new: &NewQuest) {
        if new.make_giver {
            s.send_templates();
        }
        s.changed(format!("{}.", added.label));
    }

    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        crate::records::quests::delete::plan(&mut s.conn, &s.world, Some(&s.folder.characters_db), s.patch, id)
    }

    // A quest has no lists and no spawns: nothing is kept, nothing leaves the view.
    fn delete(s: &mut Session, id: u32, fix: bool) -> Result<Deleted, HistoryError> {
        let plan = crate::records::quests::delete::plan(&mut s.conn, &s.world, None, s.patch, id)?;
        let items = crate::records::quests::delete::items(&mut s.conn, &s.world, &plan, fix)?;
        let label = format!("Delete quest {} ({id})", plan.name.trim());
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Deleted { label, kept: Vec::new(), spawns: Vec::new(), quests: false })
    }

    fn after_delete(s: &mut Session, _: u32, deleted: &Deleted) {
        s.notice(format!("{}.", deleted.label));
    }
}
