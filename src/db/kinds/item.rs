//! Items, as the worker handles them ([`crate::records::items`] has their rows).

use super::*;
use crate::records::items::{self, ItemRecord, ItemSummary, NewItem};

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
        let rows = s.record_save::<Self>(label, &changed)?;
        if with.lock.is_some() {
            s.send_lock_table();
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

    fn plan_delete(s: &mut Session, id: u32) -> Result<DeletePlan, HistoryError> {
        crate::records::items::delete::plan(&mut s.conn, &s.world, &s.folder.root, Some(&s.folder.characters_db), s.patch, id)
    }

    /// Lock keys are the editor's check (`Lock.dbc`, which only forge's client side reads).
    fn delete(s: &mut Session, id: u32, fix: bool) -> Result<Deleted, HistoryError> {
        let plan = crate::records::items::delete::plan(&mut s.conn, &s.world, &s.folder.root, None, s.patch, id)?;
        let rows = crate::records::items::delete::items(&mut s.conn, &s.world, &plan, fix)?;
        let label = format!("Delete item {} ({id})", plan.name.trim());
        s.history.record(&mut s.conn, &label, &rows)?;
        // An item has no spawns: nothing leaves the view.
        Ok(Deleted { spawns: Vec::new(), ..Deleted::by(&plan, label) })
    }

    fn after_delete(s: &mut Session, _: u32, deleted: &Deleted) {
        s.notice(format!("{}.", deleted.label));
    }
}
