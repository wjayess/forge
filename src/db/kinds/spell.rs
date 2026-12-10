//! Spells, as the worker handles them ([`crate::records::spells`] has their rows: the
//! server's table, the client's, and the server's corrections).

use super::*;
use crate::records::spells::{self, NewSpell, SpellCatalog, SpellRecord};

pub struct Spell;

impl RecordKind for Spell {
    const NAME: &'static str = "spell";
    const PLURAL: &'static str = "spells";
    type Loaded = SpellRecord;
    type Catalog = SpellCatalog;
    type Save = ();
    type New = NewSpell;

    fn id(loaded: &SpellRecord) -> u32 {
        loaded.id
    }

    fn record(loaded: &SpellRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<SpellCatalog, HistoryError> {
        Ok(SpellCatalog { spells: spells::list(&mut s.conn, &s.world)? })
    }

    fn load(s: &mut Session, id: u32) -> Result<SpellRecord, HistoryError> {
        spells::load(&mut s.conn, &s.world, &s.folder.client(), id)
    }

    fn save(s: &mut Session, before: &SpellRecord, after: &Record, _: &(), label: &str) -> Result<Saved, HistoryError> {
        let items = spells::save_items(&mut s.conn, &mut s.history, &s.folder.client(), before, after)?;
        let rows = s.record_save::<Self>(label, &items)?;
        Ok(Saved { rows, id: before.id })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &(), label: &str) {
        // (The spell list itself is sent again after every save and add.)
        if saved.rows > 0 {
            s.send(DbEvent::SpellsChanged);
        }
        s.notice(saved.message(label));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        spells::next_id(&mut s.conn, &s.world, &s.folder.client())
    }

    fn add(s: &mut Session, new: &mut NewSpell) -> Result<Added, HistoryError> {
        let (id, items) = spells::new_spell(&mut s.conn, &s.world, &s.folder.client(), new)?;
        let label = format!("Add spell {} ({id})", new.name.trim());
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Added { id, label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewSpell) {
        s.send(DbEvent::SpellsChanged);
        s.notice(format!("{}.", added.label));
    }
}
