//! Changes made anywhere but an editor's Save (undo, redo, the changes folder read again, a
//! change restored, a clash settled), and what in memory must follow any change: which
//! templates, names and spawns the changed rows touch, so the world and the page show them.

use super::*;

/// What a sync did, as a sentence.
pub(super) fn synced_text(done: &crate::changes::history::Synced) -> String {
    let rows = |n: usize| if n == 1 { "1 row".to_string() } else { format!("{n} rows") };
    let mut said = match done.written {
        0 => "The game matches the changes folder.".to_string(),
        n => format!("{} written to match the changes folder.", rows(n)),
    };
    if done.clashes > 0 {
        said.push_str(&format!(
            " {} changed outside forge: Changes shows {} to decide.",
            rows(done.clashes),
            if done.clashes == 1 { "it" } else { "them" }
        ));
    }
    said
}

/// Whether creatures hold this item (`creature_equip_template`): a change re-dresses them.
fn item_dresses(conn: &mut mysql::Conn, world: &str, entry: u32) -> bool {
    conn.exec_first::<u64, _, _>(
        format!("SELECT COUNT(*) FROM {}.`creature_equip_template` WHERE ? IN (`item1`, `item2`, `item3`)", q(world)),
        (entry,),
    )
    .ok()
    .flatten()
    .is_some_and(|n| n > 0)
}

/// Past this many spawns, a change reads the whole map again instead of each spawn.
const IN_PLACE_LIMIT: usize = 3000;

/// The history list's length.
const HISTORY_LIST: usize = 300;

/// Undo, redo and the changes folder.
impl Session {
    /// Undo (or redo) `ids` in order, stopping at the first that can't be.
    pub(super) fn turn(&mut self, ids: &[u64], redo: bool) {
        let mut done = Vec::new();
        let mut turned = Vec::new();
        for &id in ids {
            let h = &mut self.history;
            let result = if redo { h.redo(&mut self.conn, id) } else { h.undo(&mut self.conn, id) };
            match result {
                Ok(label) => {
                    done.push(label);
                    turned.push(id);
                }
                Err(HistoryError::Conflict { blockers, items }) => {
                    let label = h.list(usize::MAX).into_iter().find(|e| e.id == id).map_or_else(|| format!("#{id}"), |e| e.label);
                    let message = HistoryError::Conflict { blockers: blockers.clone(), items }.to_string();
                    self.send(DbEvent::Conflict(Conflict { redo, id, label, message, blockers }));
                    break;
                }
                Err(e) => {
                    self.notice(format!("{}: {e}", if redo { "Redo" } else { "Undo" }));
                    break;
                }
            }
        }
        if !done.is_empty() {
            let verb = if redo { "Redid" } else { "Undid" };
            let message = if done.len() == 1 { format!("{verb}: {}", done[0]) } else { format!("{verb} {} changes", done.len()) };
            self.after_change(&turned, message);
        }
        // A Keep or Discard undone lists its row again; redone, takes it off.
        let (relisted, unlisted) = self.history.take_answered();
        if !relisted.is_empty() || !unlisted.is_empty() {
            for o in unlisted {
                let token = History::key_hash(&crate::changes::content::Id::of(&o.table, &o.key), &o.key);
                if let Some(at) = self.watch.rows.iter().position(|(t, _)| *t == token) {
                    self.outside_done(at);
                }
            }
            for (o, update) in relisted {
                let token = History::key_hash(&crate::changes::content::Id::of(&o.table, &o.key), &o.key);
                if self.watch.rows.iter().any(|(t, _)| *t == token) {
                    continue;
                }
                if update {
                    self.watch.updated.insert(token.clone());
                }
                self.watch.rows.insert(0, (token, o));
                self.watch.total += 1;
            }
            self.send_outside();
        }
        self.send_history();
    }

    /// Undo the last change made (or redo the last one undone).
    pub(super) fn turn_latest(&mut self, redo: bool) {
        let latest = if redo { self.history.latest_redoable() } else { self.history.latest_applied() };
        match latest {
            Some(id) => self.turn(&[id], redo),
            None => self.notice(if redo { "Nothing to redo." } else { "Nothing to undo." }),
        }
    }

    /// Read the changes folder again and make the game match it.
    pub(super) fn sync(&mut self) {
        let said = match self.resync() {
            Ok(said) => said,
            Err(e) => format!("The changes folder wasn't read: {e}"),
        };
        self.notice(said);
        self.send(DbEvent::FolderDone);
    }

    fn resync(&mut self) -> Result<String, String> {
        let done = self.history.sync(&mut self.conn).map_err(|e| e.to_string())?;
        // The names of shared lists are in the folder too.
        self.send_list_names();
        let said = synced_text(&done);
        if done.written > 0 {
            let displays = done.tables.iter().any(|t| crate::client::schemas::schema_of(t).is_some());
            if done.tables.iter().any(|t| crate::client::schemas::is_faction_table(t)) {
                self.factions_changed();
            }
            if done.tables.iter().any(|t| crate::client::schemas::is_item_set_table(t)) {
                self.item_sets_changed();
            }
            if done.tables.iter().any(|t| crate::client::schemas::is_suffix_table(t)) {
                self.suffixes_changed();
            }
            if done.tables.iter().any(|t| crate::client::schemas::is_spell_table(t)) {
                self.spells_changed();
            }
            if done.tables.iter().any(|t| crate::client::schemas::is_enchant_table(t)) {
                self.enchants_changed();
            }
            self.everything_changed(displays, String::new());
        }
        self.send_history();
        Ok(said)
    }

    /// Take back these changes of the changes folder, as one change called `label`.
    pub(super) fn restore(&mut self, ids: Vec<String>, label: &str) {
        let ids: std::collections::BTreeSet<String> = ids.into_iter().collect();
        match self.history.restore(&mut self.conn, &ids, label) {
            Ok(0) => self.notice(format!("{label}: it was as before already, so it left the list.")),
            Ok(_) => self.after_latest(format!("Restored: {label}. Ctrl+Z undoes it.")),
            Err(e) => self.notice(format!("Not restored. {e}")),
        }
        self.send_history();
        self.send(DbEvent::FolderDone);
    }

    /// Settle a row forge changed that was changed outside forge too: `mine` writes the
    /// folder's change over it, else it stays as it is.
    pub(super) fn settle(&mut self, token: &str, mine: bool) {
        match self.history.settle(&mut self.conn, token, mine) {
            Ok(what) if mine => self.everything_changed(true, format!("{what}: the folder's change was made.")),
            Ok(what) => self.notice(format!("{what}: kept as it is.")),
            Err(e) => self.notice(e.to_string()),
        }
        self.send_history();
        self.send(DbEvent::FolderDone);
    }

    /// This session's changes and the changes folder's files, to the app.
    pub(super) fn send_history(&mut self) {
        self.send(DbEvent::History(self.history.list(HISTORY_LIST)));
        match self.history.records(&mut self.conn) {
            Ok(files) => self.send(DbEvent::Changes { files, clashes: self.history.clashes().to_vec() }),
            Err(e) => self.notice(format!("Reading the changes folder: {e}")),
        }
    }
}

/// What must follow a change.
impl Session {
    /// After the change just made outside an editor (the newest in the history).
    pub(super) fn after_latest(&mut self, message: String) {
        let ids: Vec<u64> = self.history.latest_applied().into_iter().collect();
        self.after_change(&ids, message);
    }

    /// What follows changes forge didn't make through an editor (an undo, a redo, a change
    /// restored): the view and the names catch up with the rows they wrote.
    pub(super) fn after_change(&mut self, ids: &[u64], message: String) {
        // The creature display tables: the world reads them again (and the map, below).
        let displays = self.touches_displays(ids);
        if displays {
            self.send(DbEvent::DisplaysChanged);
            self.send_catalog::<Display>();
        }
        if displays || self.touches_locks(ids) {
            self.send_lock_table();
        }
        if self.touches(ids, crate::client::schemas::is_faction_table) {
            self.factions_changed();
        }
        if self.touches(ids, crate::client::schemas::is_item_set_table) {
            self.item_sets_changed();
        }
        if self.touches(ids, crate::client::schemas::is_suffix_table) {
            self.suffixes_changed();
        }
        if self.touches(ids, crate::client::schemas::is_spell_table) {
            self.spells_changed();
        }
        if self.touches(ids, crate::client::schemas::is_enchant_table) {
            self.enchants_changed();
        }
        // A template among them: the templates in memory follow, before the spawns are read.
        if self.touches_templates(ids) {
            self.reload_templates();
            self.send_templates();
        }
        // The spawns the changes touched, read again; too many (or new displays), and the map
        // is read whole.
        let touched = if displays { None } else { self.touched_spawns(ids) };
        let read = touched.and_then(|(c, g)| self.load_spawns_by_guid(&c, &g).ok().map(|updated| (c, g, updated)));
        match read {
            Some((c, g, updated)) => {
                let found: HashSet<(SpawnKind, u32)> = updated.iter().map(|sp| (sp.kind, sp.guid)).collect();
                let removed = c
                    .iter()
                    .map(|&g| (SpawnKind::Creature, g))
                    .chain(g.iter().map(|&g| (SpawnKind::GameObject, g)))
                    .filter(|k| !found.contains(k))
                    .collect();
                self.send(DbEvent::Changed { removed, updated, reload: false, message });
            }
            None => self.reload_map(message),
        }
    }

    /// After rows forge can't follow one by one changed (the changes folder read again, a row
    /// settled, a VMaNGOS update): the templates in memory, the client tables' names and the
    /// map's spawns are read again. (An empty message says nothing: the caller does.)
    pub(super) fn everything_changed(&mut self, displays: bool, message: String) {
        self.reload_templates();
        self.send_templates();
        if displays {
            self.send(DbEvent::DisplaysChanged);
            self.send_lock_table();
            self.send_catalog::<Display>();
        }
        self.reload_map(message);
    }

    /// After the display tables changed: the world reads its displays again, and the whole
    /// map re-places.
    pub(super) fn displays_changed(&mut self, message: String) {
        self.send(DbEvent::DisplaysChanged);
        self.send_lock_table();
        self.reload_map(message);
    }

    /// After the faction tables changed: the world's reactions and the faction names are read
    /// again, and the editors' faction list follows.
    pub(super) fn factions_changed(&mut self) {
        self.send(DbEvent::FactionsChanged);
        self.send_catalog::<Faction>();
    }

    /// After the item set table changed: the set names and the item tooltip's sets are read
    /// again, and the editors' set list follows.
    pub(super) fn item_sets_changed(&mut self) {
        self.send(DbEvent::ItemSetsChanged);
        self.send_catalog::<ItemSet>();
    }

    /// After the random suffix table changed: the suffixes' names are read again, and the
    /// editors' suffix list follows.
    fn suffixes_changed(&mut self) {
        self.send(DbEvent::SuffixesChanged);
        self.send_catalog::<Suffix>();
    }

    /// After the spell table changed: the spells' names are read again, and the editors'
    /// spell list follows.
    fn spells_changed(&mut self) {
        self.send(DbEvent::SpellsChanged);
        self.send_catalog::<Spell>();
    }

    /// After the enchantment table changed: the enchantments' names (and the suffixes' made
    /// of them) are read again, and the editors' enchantment list follows.
    fn enchants_changed(&mut self) {
        self.send(DbEvent::EnchantsChanged);
        self.send_catalog::<Enchant>();
    }

    /// After an item's rows changed: the NPC weapons in memory follow, and the map is read
    /// again when creatures hold it; else just the message.
    pub(super) fn item_changed(&mut self, entry: u32, message: String) {
        if item_dresses(&mut self.conn, &self.world, entry) {
            self.reload_templates();
            self.send_templates();
            self.reload_map(message);
        } else {
            self.changed(message);
        }
    }

    /// A creature or gameobject template changed: the templates are read again (the app gets
    /// the list), and its spawns are read again, so they show the new look and name.
    pub(super) fn template_changed(&mut self, kind: SpawnKind, entry: u32, message: String) {
        self.reload_templates();
        self.send_templates();
        let guids: Vec<u32> = self
            .conn
            .exec(format!("SELECT `guid` FROM {}.`{}` WHERE `id` = ?", q(&self.world), kind.table()), (entry,))
            .unwrap_or_default();
        let read = if guids.len() > IN_PLACE_LIMIT {
            None
        } else if kind == SpawnKind::Creature {
            self.load_spawns_by_guid(&guids, &[]).ok()
        } else {
            self.load_spawns_by_guid(&[], &guids).ok()
        };
        match read {
            Some(updated) => self.send(DbEvent::Changed { removed: Vec::new(), updated, reload: false, message }),
            None => self.reload_map(message),
        }
    }

    /// A creature or gameobject template was deleted: its spawns leave the view, then as any
    /// change to a template.
    pub(super) fn template_deleted(&mut self, kind: SpawnKind, entry: u32, deleted: &Deleted) {
        if !deleted.spawns.is_empty() {
            self.send(DbEvent::Changed { removed: deleted.spawns.clone(), updated: Vec::new(), reload: false, message: String::new() });
        }
        self.template_changed(kind, entry, format!("{}.", deleted.label));
    }

    /// Read the templates in memory again (looks, names, equipment), after an edit to them.
    pub(super) fn reload_templates(&mut self) {
        if let Ok(c) = load_creature_templates(&mut self.conn, self.patch) {
            self.creatures = c;
        }
        if let Ok(g) = load_gameobject_templates(&mut self.conn, self.patch) {
            self.gameobjects = g;
        }
        if let Ok(e) = load_equipment(&mut self.conn, self.patch) {
            self.equipment = e;
        }
        if let Ok(i) = load_items(&mut self.conn, self.patch) {
            self.items = i;
        }
    }

    /// The template list (Add spawn's, and the names the editors look up), to the app.
    pub(super) fn send_templates(&self) {
        self.send(DbEvent::Templates(Arc::new(self.template_list())));
    }

    /// Whether these changes touched the creature display tables.
    fn touches_displays(&mut self, ids: &[u64]) -> bool {
        self.touches(ids, crate::client::schemas::is_display_table)
    }

    /// Whether these changes touched `Lock.dbc`.
    fn touches_locks(&mut self, ids: &[u64]) -> bool {
        let lock = crate::client::schemas::table_name(&crate::client::schemas::LOCK);
        self.touches(ids, |table| table == lock)
    }

    /// Whether these changes touched a template's rows (or the equipment sets they name).
    fn touches_templates(&mut self, ids: &[u64]) -> bool {
        self.touches(ids, |table| matches!(table, "creature_template" | "creature_equip_template" | "gameobject_template" | "item_template"))
    }

    /// Whether any of these changes wrote to a table `is` says yes to.
    fn touches(&mut self, ids: &[u64], is: impl Fn(&str) -> bool) -> bool {
        ids.iter().any(|&id| self.history.entry_rows(&mut self.conn, id).is_ok_and(|rows| rows.iter().any(|(table, _)| is(table))))
    }

    /// The spawns these changes touch (their own rows, or rows on their guid that change how
    /// they look), or `None` when there are too many to read one by one.
    fn touched_spawns(&mut self, ids: &[u64]) -> Option<(Vec<u32>, Vec<u32>)> {
        let world = self.history.world().to_string();
        let mut creatures: HashSet<u32> = HashSet::new();
        let mut gameobjects: HashSet<u32> = HashSet::new();
        let mut templates: HashSet<u32> = HashSet::new();
        let mut go_templates: HashSet<u32> = HashSet::new();
        for &id in ids {
            let rows = self.history.entry_rows(&mut self.conn, id).ok()?;
            for (table, key) in rows {
                let first = serde_json::from_str::<serde_json::Value>(&key)
                    .ok()
                    .and_then(|j| j.get(0).cloned())
                    .and_then(|j| crate::changes::history::json_to_cell(&j).ok())
                    .and_then(|v| mysql::from_value_opt::<u32>(v).ok());
                // An item creatures hold re-dresses them: read the map.
                if table == "item_template" {
                    if first.is_none_or(|e| item_dresses(&mut self.conn, &world, e)) {
                        return None;
                    }
                    continue;
                }
                let set = match table.as_str() {
                    "creature" | "creature_addon" => &mut creatures,
                    "gameobject" => &mut gameobjects,
                    // A template: its spawns (by entry, the key's first value).
                    "creature_template" => &mut templates,
                    "gameobject_template" => &mut go_templates,
                    // An equipment set may dress any number of creatures: read the map.
                    "creature_equip_template" => return None,
                    _ => continue,
                };
                // A key forge can't read: read the map instead.
                set.insert(first?);
            }
            if creatures.len() + gameobjects.len() > IN_PLACE_LIMIT {
                return None;
            }
        }
        for (table, entries) in [("creature", templates), ("gameobject", go_templates)] {
            for entry in entries {
                let guids: Vec<u32> = self.conn.exec(format!("SELECT `guid` FROM {}.`{table}` WHERE `id` = ?", q(&world)), (entry,)).ok()?;
                if table == "creature" {
                    creatures.extend(guids);
                } else {
                    gameobjects.extend(guids);
                }
                if creatures.len() + gameobjects.len() > IN_PLACE_LIMIT {
                    return None;
                }
            }
        }
        let mut c: Vec<u32> = creatures.into_iter().collect();
        let mut g: Vec<u32> = gameobjects.into_iter().collect();
        c.sort_unstable();
        g.sort_unstable();
        Some((c, g))
    }
}
