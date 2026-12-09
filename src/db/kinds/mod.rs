//! The kinds of record the editors edit, one file each: a type with `impl RecordKind`
//! ([`super::kind`] says what that asks for, and does everything the kinds share).
//!
//! A new kind: its file here, and a line in [`all`].

use super::*;

mod condition;
mod creature;
mod display;
mod faction;
mod gameobject;
mod item;
mod quest;
mod script;
mod text;

pub use condition::Condition;
pub use creature::{Creature, CreatureSave};
pub use display::{Display, NewDisplay};
pub use faction::Faction;
pub use gameobject::GameObject;
pub use item::Item;
pub use quest::{Quest, QuestSave};
pub use script::{NewScript, Script};
pub use text::Text;

/// A place for every kind's answers.
pub(super) fn all() -> Records {
    Records::default().with::<Quest>().with::<Creature>().with::<GameObject>().with::<Item>().with::<Display>().with::<Faction>().with::<Script>().with::<Text>().with::<Condition>()
}

/// What a gameobject's or an item's save carries besides its rows: what its editor edits in
/// place, saved in the same change.
pub struct Attachments {
    /// Its lists (loot, contents, a disenchant table).
    pub lists: Vec<crate::records::lists::AttachedSave>,
    /// Its lock (`Lock.dbc`).
    pub lock: Option<crate::records::locks::LockSave>,
    /// Its readable text (`page_text`).
    pub pages: Option<crate::records::pages::PagesSave>,
    /// Scripts edited beside it (an object's event scripts, its gossip's).
    pub scripts: Vec<crate::records::scripts::ScriptSave>,
}

impl Attachments {
    /// The lock's, the text's and the scripts' rows for the change, and the record with their ids in its
    /// columns (a new lock or text, or a copy just for it).
    fn own_items(&self, s: &mut Session, after: &Record) -> Result<(Record, Vec<crate::changes::history::Item>), HistoryError> {
        let mut after = after.clone();
        let mut items = Vec::new();
        if let Some(lock) = &self.lock {
            items.extend(crate::records::locks::save_items(&s.folder.client(), lock, &mut after)?.1);
        }
        if let Some(pages) = &self.pages {
            items.extend(crate::records::pages::save_items(&mut s.history, &mut s.conn, &s.world, pages, &mut after)?);
        }
        items.extend(crate::records::scripts::saves_items(&mut s.history, &mut s.conn, &self.scripts)?);
        Ok((after, items))
    }
}
