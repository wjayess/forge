//! Rows changed outside forge, found by the snapshot ([`crate::changes::snapshot`]): Keep makes one a
//! change of forge's, Discard writes it back; both are steps Undo takes back.

use super::*;

impl History {
    /// Counts the times the game was written to: a snapshot read while it moved is read again.
    pub fn stamp(&self) -> u64 {
        self.writes
    }

    /// Every row forge tracks, with what forge made of it (what it last wrote where that is
    /// known, else what the changes folder says).
    pub fn tracked(&mut self, conn: &mut Conn) -> HResult<Vec<Tracked>> {
        self.open(conn)?;
        let mut all: BTreeMap<Id, (Vec<(String, Value)>, Change)> =
            self.content.as_ref().expect("opened").entries().map(|e| (e.id.clone(), (e.key.clone(), e.change.clone()))).collect();
        all.extend(self.applied_all()?);
        Ok(all.into_iter().map(|(id, (key, change))| (id, key, Some(change))).collect())
    }

    /// A row changed outside forge as it is now and as the snapshot has it (`was`, the row
    /// without forge). For a row forge changed, the snapshot's row is what is there with every
    /// column forge didn't change put back to `was`'s: forge's own columns are a clash's.
    pub(super) fn outside_rows(&mut self, conn: &mut Conn, table: &str, key: &[(String, Value)], was: Option<&Row>) -> HResult<(Option<Row>, Option<Row>)> {
        self.open(conn)?;
        let id = Id::of(table, key);
        let actual = self.current_rows(conn, table, &[key.to_vec()])?.into_values().next();
        let file = self.content.as_ref().expect("opened").get(&id).map(|e| e.change.clone());
        let applied = self.applied_all()?.remove(&id).map(|(_, c)| c);
        let changes: Vec<&Change> = [file.as_ref(), applied.as_ref()].into_iter().flatten().collect();
        if changes.is_empty() {
            return Ok((actual, was.cloned()));
        }
        let forge_cols: HashSet<&str> = changes
            .iter()
            .flat_map(|c| match c {
                Change::Changed(cols) => cols.iter().map(|c| c.name.as_str()).collect(),
                _ => Vec::new(),
            })
            .collect();
        let only_changed = changes.iter().all(|c| matches!(c, Change::Changed(_)));
        let (true, Some(a), Some(w)) = (only_changed, actual.as_ref(), was) else {
            return Err(HistoryError::Other(format!(
                "{} is one of forge's changes: if it was changed outside forge, Changes lists it at the top.",
                key_text(table, key)
            )));
        };
        let mut target = a.clone();
        for (name, v) in w {
            if !forge_cols.contains(name.as_str()) {
                content::put_cell(&mut target, name, v);
            }
        }
        Ok((actual, Some(target)))
    }

    /// Keep a row changed outside forge: it becomes one of forge's changes (from `was`, the
    /// snapshot's row, to what is there now), in the changes folder; on a row forge changed,
    /// the columns changed outside it join that change. Nothing is written to the game.
    /// Returns the row as it is and as the snapshot has it.
    pub fn adopt(&mut self, conn: &mut Conn, table: &str, key: &[(String, Value)], was: Option<&Row>) -> HResult<(Option<Row>, Option<Row>)> {
        let (actual, target) = self.outside_rows(conn, table, key, was)?;
        let id = Id::of(table, key);
        let old = self.content.as_ref().expect("opened").get(&id).map(|e| e.change.clone());
        let change = content::merge(old.as_ref(), target.as_ref(), actual.as_ref());
        // (As it was again: nothing to keep.)
        if change == old {
            return Ok((actual, target));
        }
        let content = self.content.as_mut().expect("opened");
        let file = content.put(id.clone(), key.to_vec(), change.clone());
        // A file forge already keeps changes in keeps its label.
        let label = (!content.labelled(&file)).then(|| format!("Changed outside forge: {}", key_text(table, key)));
        content.save(&BTreeSet::from([file]), label.as_deref())?;
        let applied = self.applied_all()?.remove(&id).map(|(_, c)| c);
        let made = content::merge(applied.as_ref().or(old.as_ref()), target.as_ref(), actual.as_ref());
        self.applied_put(&[(id, key.to_vec(), made)])?;
        Ok((actual, target))
    }

    /// Write a row changed outside forge back to `was` (the snapshot's row; on a row forge
    /// changed, only the columns forge didn't change), as a change like any other: Undo takes
    /// it back. `false`: it was as `was` already.
    pub fn put_back(&mut self, conn: &mut Conn, table: &str, key: &[(String, Value)], was: Option<&Row>, label: &str) -> HResult<bool> {
        let (actual, target) = self.outside_rows(conn, table, key, was)?;
        self.write_back(conn, table, actual, target, label)
    }

    /// Write a row from `actual` to `target` as a change of its own (unless they are the same).
    pub(super) fn write_back(&mut self, conn: &mut Conn, table: &str, actual: Option<Row>, target: Option<Row>, label: &str) -> HResult<bool> {
        let same = match (&actual, &target) {
            (None, None) => true,
            (Some(a), Some(w)) => same_row(a, w),
            _ => false,
        };
        if same {
            return Ok(false);
        }
        let item = Item { table: table.to_string(), before: actual, after: target };
        // A Discard leaves the changes folder as it was: no change of its own to list.
        let log = if label.starts_with("Discard: ") { Log::Quiet } else { Log::New(label) };
        self.record_as(conn, label, false, log, &[item])?;
        Ok(true)
    }

    /// Discard a row changed outside forge: it is kept first (so the row is one of forge's
    /// changes), then written back to `was`. One step on the Undo list: undone, the row is as
    /// it was changed outside forge, the changes folder as it was before, and the row listed
    /// again.
    pub fn discard(&mut self, conn: &mut Conn, o: &Outside) -> HResult<bool> {
        let (table, key, was) = (o.table.as_str(), o.key.as_slice(), o.was.as_ref());
        let id = Id::of(table, key);
        let before = self.folder_state(conn, &id)?;
        // What to write back is worked out before the keep: after it, the columns changed
        // outside forge are forge's own and would be left as they are.
        let (actual, target) = self.adopt(conn, table, key, was)?;
        let wrote = self.write_back(conn, table, actual, target, &format!("Discard: {}", key_text(table, key)));
        if !matches!(wrote, Ok(true)) {
            // Nothing written (or it failed): the folder goes back as it was.
            self.set_folder(&[(id, key.to_vec(), before)])?;
            return wrote;
        }
        self.answered(conn, o, before, false)?;
        Ok(true)
    }

    /// Keep a row changed outside forge ([`Self::adopt`]) as one step on the Undo list:
    /// undone, the changes folder is as it was and the row is listed again. `false`: there was
    /// nothing to keep.
    pub fn keep(&mut self, conn: &mut Conn, o: &Outside) -> HResult<bool> {
        let (table, key, was) = (o.table.as_str(), o.key.as_slice(), o.was.as_ref());
        let id = Id::of(table, key);
        let before = self.folder_state(conn, &id)?;
        let (actual, target) = self.adopt(conn, table, key, was)?;
        if self.folder_state(conn, &id)? == before {
            return Ok(false);
        }
        let label = format!("Keep: {}", key_text(table, key));
        // Listed as a change of its own: what was kept.
        let mut log = Vec::new();
        if let Some(change) = content::merge(None, target.as_ref(), actual.as_ref()) {
            let (step_id, time) = new_step_id();
            let op = LogOp::Add(id.clone(), key.to_vec(), Logged { id: step_id, time, label: label.clone(), change });
            let content = self.content.as_mut().expect("opened");
            let file = content.apply(&op, true);
            content.save(&BTreeSet::from([file]), None)?;
            log.push(op);
        }
        self.push_done(&label, &[], false);
        if let Some(d) = self.done.last_mut() {
            d.log = log;
        }
        self.answered(conn, o, before, false)?;
        Ok(true)
    }

    /// Put a row a VMaNGOS update changed back to before it ([`Self::put_back`]), as one
    /// step on the Undo list that lists the row again when undone.
    pub fn discard_update(&mut self, conn: &mut Conn, o: &Outside) -> HResult<bool> {
        let (table, key, was) = (o.table.as_str(), o.key.as_slice(), o.was.as_ref());
        let id = Id::of(table, key);
        let before = self.folder_state(conn, &id)?;
        if !self.put_back(conn, table, key, was, &format!("Discard update: {}", key_text(table, key)))? {
            return Ok(false);
        }
        self.answered(conn, o, before, true)?;
        Ok(true)
    }

    /// The newest change (just made) answered `o`, a row changed outside forge whose folder
    /// row was `before`: it remembers both, for Undo.
    pub(super) fn answered(&mut self, conn: &mut Conn, o: &Outside, before: (Option<Change>, Option<Change>), update: bool) -> HResult<()> {
        let id = Id::of(&o.table, &o.key);
        let after = self.folder_state(conn, &id)?;
        if let Some(d) = self.done.last_mut() {
            d.folder.push(FolderRow { id, key: o.key.clone(), before, after });
            d.answered.push((o.clone(), update));
        }
        Ok(())
    }

    /// What the changes folder and the applied note say of one row.
    pub(super) fn folder_state(&mut self, conn: &mut Conn, id: &Id) -> HResult<(Option<Change>, Option<Change>)> {
        self.open(conn)?;
        let file = self.content.as_ref().expect("opened").get(id).map(|e| e.change.clone());
        let applied = self.applied_all()?.remove(id).map(|(_, c)| c);
        Ok((file, applied))
    }

    /// Set rows of the changes folder and the applied note outright (`None`: not there).
    pub(super) fn set_folder(&mut self, rows: &[FolderSet]) -> HResult<()> {
        let content = self.content.as_mut().expect("opened");
        let mut files = BTreeSet::new();
        let mut unlabelled = BTreeSet::new();
        let mut label = None;
        for (id, key, (file, _)) in rows {
            let f = content.put(id.clone(), key.clone(), file.clone());
            if file.is_some() && !content.labelled(&f) {
                unlabelled.insert(f.clone());
                label = Some(format!("Changed outside forge: {}", key_text(&id.table, key)));
            }
            files.insert(f);
        }
        files.retain(|f| !unlabelled.contains(f));
        content.save(&files, None)?;
        if !unlabelled.is_empty() {
            content.save(&unlabelled, label.as_deref())?;
        }
        let applied: Vec<Tracked> = rows.iter().map(|(id, key, (_, a))| (id.clone(), key.clone(), a.clone())).collect();
        self.applied_put(&applied)
    }

    /// The rows an undo or redo listed again (with whether a VMaNGOS update's) and took off
    /// the list of rows changed outside forge, since this was last asked.
    pub fn take_answered(&mut self) -> (Vec<(Outside, bool)>, Vec<Outside>) {
        (std::mem::take(&mut self.relisted), std::mem::take(&mut self.unlisted))
    }
}
