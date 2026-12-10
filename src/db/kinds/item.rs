//! Items, as the worker handles them ([`crate::records::items`] has their rows).

use super::*;
use crate::records::item_sets;
use crate::records::items::{self, ItemRecord, ItemSummary, NewItem, TEMPLATE};
use crate::records::record::int;

pub struct Item;

/// Every item, and the icons their looks have.
#[derive(Default)]
pub struct ItemCatalog {
    pub items: Vec<ItemSummary>,
    /// `item_display_info`: display id → icon name. forge never changes it, so it is read
    /// once a connection.
    pub icons: Arc<Vec<(u32, String)>>,
}

impl RecordKind for Item {
    const NAME: &'static str = "item";
    const PLURAL: &'static str = "items";
    type Loaded = ItemRecord;
    type Catalog = ItemCatalog;
    type Save = Attachments;
    type New = NewItem;

    fn id(loaded: &ItemRecord) -> u32 {
        loaded.entry
    }

    fn record(loaded: &ItemRecord) -> &Record {
        &loaded.record
    }

    fn catalog(s: &mut Session) -> Result<ItemCatalog, HistoryError> {
        let icons = match &s.item_icons {
            Some(icons) => icons.clone(),
            None => match items::display_icons(&mut s.conn, &s.world) {
                Ok(icons) => s.item_icons.insert(Arc::new(icons)).clone(),
                // Without them the list still shows; they are tried again next time.
                Err(_) => Arc::default(),
            },
        };
        Ok(ItemCatalog { items: items::list(&mut s.conn, &s.world, s.patch)?, icons })
    }

    fn load(s: &mut Session, id: u32) -> Result<ItemRecord, HistoryError> {
        items::load(&mut s.conn, &s.world, s.patch, id)
    }

    fn save(s: &mut Session, before: &ItemRecord, after: &Record, with: &Attachments, label: &str) -> Result<Saved, HistoryError> {
        let (after, mut changed) = with.own_items(s, after)?;
        changed.extend(items::save_all(&mut s.history, &mut s.conn, &s.world, s.patch, before, &after, &with.lists)?);
        // Its Set changed (on the row the server uses): the sets' piece lists follow.
        let set = |rec: &Record| before.effective().and_then(|at| rec.rows(TEMPLATE).get(at)).map_or(0, |row| int(row, "set_id") as u32);
        let sets = item_sets::item_moved(&s.folder.client(), before.entry, set(&before.record), set(&after))?;
        let moved = !sets.is_empty();
        changed.extend(sets);
        let rows = s.record_save::<Self>(label, &changed)?;
        if with.lock.is_some() {
            s.send_lock_table();
        }
        if moved {
            s.item_sets_changed();
        }
        Ok(Saved { rows, id: before.entry })
    }

    fn after_save(s: &mut Session, saved: &Saved, _: &Attachments, label: &str) {
        s.item_changed(saved.id, saved.message(label));
    }

    fn next_id(s: &mut Session) -> Result<u32, HistoryError> {
        items::next_entry(&mut s.conn, &s.world)
    }

    fn add(s: &mut Session, new: &mut NewItem) -> Result<Added, HistoryError> {
        new.entry = Self::next_id(s)?;
        let label = format!("Add item {} ({})", new.name.trim(), new.entry);
        let rows = items::new_item(&mut s.conn, &s.world, new)?;
        s.history.record(&mut s.conn, &label, &rows)?;
        Ok(Added { id: new.entry, label })
    }

    fn after_add(s: &mut Session, added: &Added, _: &NewItem) {
        s.notice(format!("{}.", added.label));
    }

    /// With its place among its set's pieces, which the client's table holds.
    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        let mut plan = items::delete::plan(&mut s.conn, &s.world, &s.folder.root, Some(&s.folder.characters_db), s.patch, id)?;
        item_sets::leave_on_delete(&s.folder.client(), id, &mut plan)?;
        Ok(plan)
    }

    /// Lock keys are the editor's check (`Lock.dbc`, which only forge's client side reads).
    fn delete(s: &mut Session, id: u32, fix: bool) -> Result<Deleted, HistoryError> {
        let mut plan = items::delete::plan(&mut s.conn, &s.world, &s.folder.root, None, s.patch, id)?;
        item_sets::leave_on_delete(&s.folder.client(), id, &mut plan)?;
        let rows = items::delete::items(&mut s.conn, &s.world, &plan, fix)?;
        let label = format!("Delete item {} ({id})", plan.name.trim());
        s.history.record(&mut s.conn, &label, &rows)?;
        if rows.iter().any(|row| row.table == item_sets::SETS) {
            s.item_sets_changed();
        }
        // An item has no spawns: nothing leaves the view.
        Ok(Deleted { spawns: Vec::new(), ..Deleted::by(&plan, label) })
    }

    fn after_delete(s: &mut Session, _: u32, deleted: &Deleted) {
        s.notice(format!("{}.", deleted.label));
    }
}
