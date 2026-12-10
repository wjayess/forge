//! Enchantments, as the worker handles them ([`crate::records::enchants`] has their rows: the
//! client's table, and the suffixes and spells that give each).

use super::*;
use crate::records::enchants::{self, EnchantCatalog, EnchantRecord, NewEnchant};

pub struct Enchant;

impl RecordKind for Enchant {
    const NAME: &'static str = "enchant";
    const PLURAL: &'static str = "enchantments";
    const NOUN: &'static str = "enchantment";
    type Loaded = EnchantRecord;
    type Catalog = EnchantCatalog;
    type Save = ();
    type New = NewEnchant;

    fn id(loaded: &EnchantRecord) -> u32 {
        loaded.id
    }

    fn record(loaded: &EnchantRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<EnchantCatalog, HistoryError> {
        Ok(EnchantCatalog { enchants: enchants::list(&s.folder.client())? })
    }

    fn load(s: &mut Session, id: u32) -> Result<EnchantRecord, HistoryError> {
        enchants::load(&mut s.conn, &s.world, &s.folder.client(), id)
    }

    fn save(s: &mut Session, before: &EnchantRecord, after: &Record, _: &(), label: &str) -> Result<Saved, HistoryError> {
        let items = enchants::save_items(&s.folder.client(), after)?;
        let rows = s.record_save::<Self>(label, &items)?;
        Ok(Saved { rows, id: before.id })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &(), label: &str) {
        // (The enchantment list itself is sent again after every save, add and delete.)
        if saved.rows > 0 {
            s.send(DbEvent::EnchantsChanged);
        }
        s.notice(saved.message(label));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        enchants::next_id(&s.folder.client())
    }

    fn add(s: &mut Session, new: &mut NewEnchant) -> Result<Added, HistoryError> {
        let (id, items) = enchants::new_enchant(&s.folder.client(), new)?;
        let label = format!("Add enchantment {} ({id})", new.name.trim());
        s.history.record(&mut s.conn, &label, &items)?;
        Ok(Added { id, label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewEnchant) {
        s.send(DbEvent::EnchantsChanged);
        s.notice(format!("{}.", added.label));
    }

    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        enchants::plan_delete(&mut s.conn, &s.world, &s.folder.client(), id)
    }

    fn delete(s: &mut Session, id: u32, fix: bool) -> Result<Deleted, HistoryError> {
        let plan = Self::plan_delete(s, id)?;
        let rows = enchants::delete_items(&mut s.conn, &s.world, &plan, fix)?;
        let label = format!("Delete enchantment {} ({id})", plan.name.trim());
        s.history.record(&mut s.conn, &label, &rows)?;
        Ok(Deleted::by(&plan, label))
    }

    fn after_delete(s: &mut Session, _: u32, deleted: &Deleted) {
        // It may have left suffixes: their names are read again with the enchantments'.
        s.send(DbEvent::EnchantsChanged);
        s.notice(format!("{}.", deleted.label));
    }
}
