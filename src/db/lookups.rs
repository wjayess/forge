//! What the editors look up beside their records: the lists a record names (loot, vendor
//! items, gossip…), the names forge gives shared lists, who uses a lock, readable texts,
//! scripts, where items drop, Blizzard's usual loot chances.

use super::*;

impl Session {
    /// A list an editor shows in place (its kind's key and id; 0 = an empty one to fill).
    pub(super) fn load_attached(&mut self, key: &'static str, id: u32) {
        let Some(kind) = crate::records::lists::kind(key) else { return };
        let list = crate::records::lists::load(&mut self.conn, &self.world, self.patch, kind, id).map(Box::new).map_err(|e| e.to_string());
        self.send(DbEvent::Attached(key, id, list));
    }

    /// Every list of a kind, for a list box's Shared… menu.
    pub(super) fn list_index(&mut self, key: &'static str) {
        let Some(kind) = crate::records::lists::kind(key) else { return };
        match crate::records::lists::index(&mut self.conn, &self.world, self.patch, kind) {
            Ok(lists) => self.send(DbEvent::ListIndex(key, Arc::new(lists))),
            Err(e) => self.notice(format!("Reading the {}s: {e}", kind.title.to_lowercase())),
        }
    }

    /// The names forge gives shared lists (they are in the changes folder), to the app.
    pub(super) fn send_list_names(&mut self) {
        match crate::records::lists::list_names(&self.folder.root) {
            Ok(names) => self.send(DbEvent::ListNames(Arc::new(names))),
            Err(e) => self.notice(format!("Reading the list names: {e}")),
        }
    }

    /// Name a shared list (empty: no name); the names are sent again.
    pub(super) fn set_list_name(&mut self, key: &'static str, id: u32, name: &str) {
        if let Err(e) = crate::records::lists::set_list_name(&self.folder.root, key, id, name) {
            self.notice(format!("Naming list {id}: {e}"));
        }
        self.send_list_names();
    }

    /// `Lock.dbc` as the game has it, to the app (the lock boxes and lock names).
    pub(super) fn send_lock_table(&mut self) {
        match crate::records::locks::table(&self.folder.client()) {
            Ok(table) => self.send(DbEvent::LockTable(Arc::new(table))),
            Err(e) => bevy::log::warn!("forge: reading Lock.dbc: {e:#}"),
        }
    }

    /// Who uses this lock (items and gameobjects), for the lock box.
    pub(super) fn lock_users(&mut self, id: u32) {
        match crate::records::locks::users(&mut self.conn, &self.world, id) {
            Ok(users) => self.send(DbEvent::LockUsers(id, users)),
            Err(e) => self.notice(format!("Who uses lock {id}: {e}")),
        }
    }

    /// The readable text starting at page `first`, and who shows it (the page's pages box).
    pub fn text(&mut self, first: u32) -> Result<(crate::records::pages::Text, crate::records::Users), HistoryError> {
        let text = crate::records::pages::read(&mut self.conn, &self.world, first)?;
        let users = if first == 0 { Vec::new() } else { crate::records::pages::users(&mut self.conn, &self.world, first)? };
        Ok((text, users))
    }

    /// Every readable text, for the pages box's "Shared…".
    pub fn texts(&mut self) -> Result<Vec<(u32, String, usize)>, HistoryError> {
        crate::records::pages::index(&mut self.conn, &self.world)
    }

    /// Every game event and area trigger with its name, and every random suffix list with its
    /// suffixes, for the id boxes naming them.
    pub fn world_names(&mut self) -> Result<serde_json::Value, HistoryError> {
        use crate::records::names;
        let pairs = |all: Vec<(u32, String)>| all.into_iter().map(|(id, n)| serde_json::json!([id, n])).collect::<Vec<_>>();
        Ok(serde_json::json!({
            "events": pairs(names::game_events(&mut self.conn, &self.world)?),
            "triggers": pairs(names::area_triggers(&mut self.conn, &self.world)?),
            "suffixes": names::suffix_lists(&mut self.conn, &self.world)?,
        }))
    }

    /// What a creature's stats are worked out from: each class's base at each level, and
    /// Blizzard's usual multipliers.
    pub fn creature_stats(&mut self) -> Result<serde_json::Value, HistoryError> {
        crate::records::creatures::stats::data(&mut self.conn, &self.world)
    }

    /// Every broadcast text, for the inline text editor's picker.
    pub fn broadcast_texts(&mut self) -> Result<Vec<crate::records::broadcast::TextSummary>, HistoryError> {
        crate::records::broadcast::index(&mut self.conn, &self.world)
    }

    /// Texts `ids` for the inline text editor (each that exists, how many places show it and
    /// who), the tables' defaults for a new one, and the id a new one would get.
    pub fn broadcast_read(&mut self, ids: &[u32]) -> Result<(Vec<crate::records::broadcast::text::TextRecord>, Record, u32), HistoryError> {
        let (texts, defaults) = crate::records::broadcast::text::read(&mut self.conn, &self.world, self.patch, ids)?;
        Ok((texts, defaults, crate::records::broadcast::next_id(&mut self.conn, &self.world)?))
    }

    /// A script, to edit beside whatever runs it (id 0 or one with no steps: an empty one).
    pub fn script(&mut self, key: crate::records::scripts::Key) -> Result<crate::records::scripts::ScriptRecord, HistoryError> {
        crate::records::scripts::load(&mut self.conn, &self.world, key)
    }

    /// An id for a new script of `table`: `prefer` when free, never one of `taken`.
    pub fn script_id(&mut self, table: &'static crate::records::scripts::ScriptTable, prefer: u32, taken: &[u32]) -> Result<u32, HistoryError> {
        crate::records::scripts::free_id(&mut self.conn, &self.world, table, prefer, taken)
    }

    /// Every script of `table`, for a script box's "Shared…".
    pub fn scripts_of(&mut self, table: &'static crate::records::scripts::ScriptTable) -> Result<Vec<crate::records::scripts::Summary>, HistoryError> {
        crate::records::scripts::index(&mut self.conn, &self.world, table)
    }

    /// Where these items drop, for the New quest wizard.
    pub(super) fn item_drops(&mut self, items: &[u32]) {
        let drops = crate::records::quests::drops(&mut self.conn, &self.world, items).unwrap_or_default();
        self.send(DbEvent::ItemDrops(drops));
    }

    /// Blizzard's usual loot chances (the loot boxes' Suggest).
    pub(super) fn loot_stats(&mut self) {
        match crate::records::lists::loot_suggest::read(&mut self.conn, &self.world, self.patch) {
            Ok(stats) => self.send(DbEvent::LootStats(Arc::new(stats))),
            Err(e) => self.notice(format!("Reading the usual loot chances: {e}")),
        }
    }
}
