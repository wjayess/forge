//! Creature displays, as the worker handles them ([`crate::records::displays`] has their rows, most
//! of them in the client's tables).

use super::*;
use crate::records::displays::{self, DisplayCatalog, DisplayRecord, SaveAs};

pub struct Display;

/// What the ✚ New display wizard asks for.
pub struct NewDisplay {
    /// The display to copy (0: a plain one).
    pub base: u32,
    /// The model it shows (0: the base's).
    pub model: u32,
    /// What the change calls the model: "Add display 12 (Gnoll)".
    pub model_label: String,
}

impl RecordKind for Display {
    const NAME: &'static str = "display";
    const PLURAL: &'static str = "creature displays";
    type Loaded = DisplayRecord;
    type Catalog = DisplayCatalog;
    /// How a display several creatures wear is saved.
    type Save = SaveAs;
    type New = NewDisplay;

    fn id(loaded: &DisplayRecord) -> u32 {
        loaded.id
    }

    fn record(loaded: &DisplayRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<DisplayCatalog, HistoryError> {
        displays::catalog(&mut s.conn, &s.world, s.patch, &s.folder.client())
    }

    fn load(s: &mut Session, id: u32) -> Result<DisplayRecord, HistoryError> {
        displays::load(&mut s.conn, &s.world, s.patch, &s.folder.client(), id)
    }

    fn save(s: &mut Session, before: &DisplayRecord, after: &Record, how: &SaveAs, label: &str) -> Result<Saved, HistoryError> {
        let (rows, id) = displays::save_as(&mut s.conn, &mut s.history, &s.folder.client(), before, after, how, label)?;
        Ok(Saved { rows, id })
    }

    fn after_save(s: &mut Session, saved: &Saved, how: &SaveAs, label: &str) {
        if saved.rows == 0 {
            return s.notice(format!("{label}: nothing changed."));
        }
        if matches!(how, SaveAs::JustFor { .. }) {
            // The creature wears the copy now: its template and spawns change too.
            s.reload_templates();
            s.send_templates();
        }
        s.displays_changed(format!("{label}."));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        displays::next_id(&s.folder.client())
    }

    fn add(s: &mut Session, new: &mut NewDisplay) -> Result<Added, HistoryError> {
        let id = displays::new_display(&mut s.conn, &mut s.history, &s.folder.client(), new.base, new.model, s.patch, &new.model_label)?;
        Ok(Added { id, label: format!("Add display {id} ({})", new.model_label) })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewDisplay) {
        s.displays_changed(format!("{}.", added.label));
    }
}
