//! This session's changes: undo and redo, refused while a later change touched the same
//! rows, and the list of them.

use super::*;

impl History {
    /// The changes still applied, made after `id`, that touch any of these folder rows,
    /// newest first.
    pub(super) fn folder_blockers(&mut self, conn: &mut Conn, id: u64, folder: &[FolderRow]) -> HResult<Vec<(u64, String)>> {
        let ids: HashSet<&Id> = folder.iter().map(|f| &f.id).collect();
        let turn = self.done.iter().find(|d| d.id == id).map_or(0, |d| d.turn);
        let later: Vec<(u64, String, Vec<Item>, Vec<Id>)> = self
            .done
            .iter()
            .filter(|d| d.id != id && !d.undone && d.turn > turn)
            .map(|d| (d.id, d.label.clone(), d.items.clone(), d.folder.iter().map(|f| f.id.clone()).collect()))
            .collect();
        let mut out = Vec::new();
        for (other_id, label, its, theirs) in later {
            let mut hit = theirs.iter().any(|i| ids.contains(i));
            for it in &its {
                let pk = self.key_columns(conn, &it.table)?;
                hit |= [&it.before, &it.after].into_iter().flatten().any(|row| ids.contains(&Id::of(&it.table, &Self::key_of(&pk, row))));
            }
            if hit {
                out.push((other_id, label));
            }
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.0));
        Ok(out)
    }

    /// The other changes still applied that touch the same rows as `items[i]` for each `i`
    /// in `which`, newest first.
    pub(super) fn blockers(&mut self, conn: &mut Conn, id: u64, items: &[Item], which: &[usize]) -> HResult<Vec<(u64, String)>> {
        let mut keys: HashSet<(String, String)> = HashSet::new();
        for &i in which {
            let pk = self.key_columns(conn, &items[i].table)?;
            for row in [&items[i].before, &items[i].after].into_iter().flatten() {
                keys.insert((items[i].table.clone(), Self::key_json(&Self::key_of(&pk, row))));
            }
        }
        let turn = self.done.iter().find(|d| d.id == id).map_or(0, |d| d.turn);
        let mut out = Vec::new();
        let later: Vec<(u64, String, Vec<Item>)> = self
            .done
            .iter()
            .filter(|d| d.id != id && !d.undone && d.turn > turn)
            .map(|d| (d.id, d.label.clone(), d.items.clone()))
            .collect();
        for (other_id, label, its) in later {
            let mut hit = false;
            for it in &its {
                let pk = self.key_columns(conn, &it.table)?;
                hit |= [&it.before, &it.after]
                    .into_iter()
                    .flatten()
                    .any(|row| keys.contains(&(it.table.clone(), Self::key_json(&Self::key_of(&pk, row)))));
            }
            if hit {
                out.push((other_id, label));
            }
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.0));
        Ok(out)
    }

    /// Undo or redo one of this session's changes.
    pub(super) fn turn(&mut self, conn: &mut Conn, id: u64, dir: Dir) -> HResult<String> {
        let word = if dir == Dir::Back { "undone" } else { "redone" };
        let Some(at) = self.done.iter().position(|d| d.id == id) else {
            return Err(HistoryError::Other(format!("that change isn't one of this session's, so it can't be {word}")));
        };
        if self.done[at].undone != (dir == Dir::Forward) {
            return Err(HistoryError::Other(format!("that change can't be {word}: it already is")));
        }
        let items = self.done[at].items.clone();
        let stands = self.stands(conn, &items, dir)?;
        let off: Vec<usize> = stands.iter().enumerate().filter(|(_, s)| **s != Stand::AtOrigin).map(|(i, _)| i).collect();
        if !off.is_empty() {
            let blockers = self.blockers(conn, id, &items, &off)?;
            return Err(HistoryError::Conflict { blockers, items: off.len() });
        }
        let folder = self.done[at].folder.clone();
        if dir == Dir::Back && !folder.is_empty() {
            // The folder rows a Keep or Discard set go back as they were only if nothing
            // since changed them again.
            let blockers = self.folder_blockers(conn, id, &folder)?;
            if !blockers.is_empty() {
                return Err(HistoryError::Conflict { items: folder.len(), blockers });
            }
        }
        // A file keeps the label of what last changed it; taking a change back isn't that.
        let label = self.done[at].label.clone();
        let names = dir == Dir::Forward && self.done[at].names_files;
        let log = self.done[at].log.clone();
        self.make(conn, names.then_some(label.as_str()), &items, dir, Log::Again(&log))?;
        if !folder.is_empty() {
            let rows: Vec<FolderSet> = folder
                .iter()
                .map(|f| (f.id.clone(), f.key.clone(), if dir == Dir::Back { f.before.clone() } else { f.after.clone() }))
                .collect();
            self.set_folder(&rows)?;
        }
        let answered = self.done[at].answered.clone();
        match dir {
            Dir::Back => self.relisted.extend(answered),
            Dir::Forward => self.unlisted.extend(answered.into_iter().map(|(o, _)| o)),
        }
        self.turns += 1;
        let d = &mut self.done[at];
        d.undone = dir == Dir::Back;
        d.turn = self.turns;
        self.redo.retain(|r| *r != id);
        if dir == Dir::Back {
            self.redo.push(id);
        }
        Ok(label)
    }

    pub fn undo(&mut self, conn: &mut Conn, id: u64) -> HResult<String> {
        self.turn(conn, id, Dir::Back)
    }

    pub fn redo(&mut self, conn: &mut Conn, id: u64) -> HResult<String> {
        self.turn(conn, id, Dir::Forward)
    }

    /// The change Ctrl+Z undoes: the applied one made (or made again) last.
    pub fn latest_applied(&self) -> Option<u64> {
        self.done.iter().filter(|d| !d.undone).max_by_key(|d| d.turn).map(|d| d.id)
    }

    /// The change Ctrl+Shift+Z redoes: the one undone last, as long as no new change was made
    /// since.
    pub fn latest_redoable(&self) -> Option<u64> {
        self.redo.last().copied()
    }

    /// The rows a change writes: (table, key json) for each, in order.
    pub fn entry_rows(&mut self, conn: &mut Conn, id: u64) -> HResult<Vec<(String, String)>> {
        let items: Vec<Item> = self.done.iter().find(|d| d.id == id).map(|d| d.items.clone()).unwrap_or_default();
        let mut out = Vec::new();
        for it in &items {
            let pk = self.key_columns(conn, &it.table)?;
            if let Some(row) = it.before.as_ref().or(it.after.as_ref()) {
                out.push((it.table.clone(), Self::key_json(&Self::key_of(&pk, row))));
            }
        }
        Ok(out)
    }

    /// This session's changes, newest first.
    pub fn list(&self, limit: usize) -> Vec<EntrySummary> {
        self.done
            .iter()
            .rev()
            .take(limit)
            .map(|d| EntrySummary { id: d.id, label: d.label.clone(), applied: !d.undone })
            .collect()
    }
}
