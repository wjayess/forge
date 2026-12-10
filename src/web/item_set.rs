//! The item set editor's back end for the page: a [`Kind`] (everything else about a web
//! editor is [`super::editor`]'s).
//!
//! The catalog is every set `[id, name, pieces]` and every item `[entry, name, quality, worn
//! in, its set]` (a piece is named, coloured and placed from it, and an item in another set
//! says so), with what an item's quality and "worn in" numbers mean, which of them show on a
//! body, and how many pieces and bonuses a set holds.
//!
//! Its preview is a player race's body wearing every piece
//! ([`crate::world::models::dressed`]).

use serde_json::{json, Value};

use crate::db::{Db, ItemSet};
use crate::records::item_sets::{self, NewSet, SetRecord, BONUSES, PIECES, SETS};
use crate::records::record::Record;
use crate::world::models::dressed::{self, Wearer, WornItem};
use crate::world::models::PreviewModel;

use super::editor::{Kind, Shared};
use super::item::{qualities, slots};

impl Kind for ItemSet {
    fn catalog_json(db: &Db) -> Value {
        let catalog = db.catalog::<ItemSet>();
        let sets: Vec<Value> = catalog.sets.iter().map(|s| json!([s.id, s.name, s.pieces.len()])).collect();
        let items: Vec<Value> = catalog.items.iter().map(|i| json!([i.entry, i.name, i.quality, i.slot, i.set])).collect();
        json!({
            "sets": sets,
            "items": items,
            "qualities": qualities(),
            "slots": slots(),
            "shown_worn": dressed::shown_types().collect::<Vec<_>>(),
            "pieces": PIECES,
            "bonuses": BONUSES,
        })
    }

    fn to_save(_: &SetRecord, _: &Record, _: &Value, _: &Shared) -> Result<(), String> {
        Ok(())
    }

    /// `name`, and `piece`: its first piece (0: none yet).
    fn to_new(args: &Value, _: Option<&SetRecord>) -> Result<NewSet, String> {
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            return Err("it needs a name".into());
        }
        Ok(NewSet { name, piece: args["piece"].as_u64().unwrap_or(0) as u32 })
    }

    /// The set as edited, every piece worn by the race and sex the page picked (`look`:
    /// `{race, sex}`); nothing to show while none of its pieces shows on a body. Each piece
    /// looks as its item is saved (the catalog's), with every weapon in hand.
    fn preview(db: &Db, rec: &Record, look: &Value, sh: &Shared) -> Option<Option<PreviewModel>> {
        let tables = sh.tables?;
        let catalog = db.catalog::<ItemSet>();
        let row = rec.rows(SETS).first()?;
        let worn: Vec<WornItem> = item_sets::pieces(row)
            .into_iter()
            .filter_map(|entry| catalog.item(entry))
            .map(|item| WornItem { display: item.display, inv_type: item.slot as u8, sheath: 0 })
            .collect();
        let n = |k: &str| look[k].as_u64().unwrap_or(0);
        let id = crate::client::dbc_table::id_of(row);
        Some(Wearer { race: n("race") as u8, sex: n("sex") as u8 }.wearing(&worn, tables, u64::from(id)))
    }
}
