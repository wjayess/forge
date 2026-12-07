//! Factions, as the worker handles them ([`crate::records::factions`] has their rows, on the
//! server and in the client's tables).

use super::*;
use crate::records::factions::{self, FactionRecord, FactionSummary, NewFaction};

pub struct Faction;

impl RecordKind for Faction {
    const NAME: &'static str = "faction";
    const PLURAL: &'static str = "factions";
    type Loaded = FactionRecord;
    type Catalog = Vec<FactionSummary>;
    type Save = ();
    type New = NewFaction;

    fn id(loaded: &FactionRecord) -> u32 {
        loaded.id
    }

    fn record(loaded: &FactionRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<Vec<FactionSummary>, HistoryError> {
        factions::list(&mut s.conn, &s.world)
    }

    fn load(s: &mut Session, id: u32) -> Result<FactionRecord, HistoryError> {
        factions::load(&mut s.conn, &s.world, id)
    }

    fn save(s: &mut Session, before: &FactionRecord, after: &Record, _: &(), label: &str) -> Result<Saved, HistoryError> {
        let items = factions::save_items(&mut s.conn, &mut s.history, &s.folder.client(), &before.record, after)?;
        let rows = s.record_save::<Self>(label, &items)?;
        Ok(Saved { rows, id: before.id })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &(), label: &str) {
        // (The faction list itself is sent again after every save and add.)
        if saved.rows > 0 {
            s.send(DbEvent::FactionsChanged);
        }
        s.notice(saved.message(label));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        factions::next_id(&mut s.conn, &s.world, &s.folder.client())
    }

    fn add(s: &mut Session, new: &mut NewFaction) -> Result<Added, HistoryError> {
        let (id, items) = factions::new_faction(&mut s.conn, &mut s.history, &s.folder.client(), new)?;
        let label = format!("Add faction {} ({id})", new.name.trim());
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Added { id, label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewFaction) {
        s.send(DbEvent::FactionsChanged);
        s.notice(format!("{}.", added.label));
    }
}
