//! The changes folder and the game: what the folder holds, making the game match it
//! ([`History::sync`]), and the rows changed outside forge that wait for an answer
//! ([`Clash`], [`History::settle`]).

use super::*;

impl History {
    /// The changes in the folder, newest first.
    #[cfg(test)]
    pub fn changes(&mut self, conn: &mut Conn) -> HResult<Vec<content::ChangeSummary>> {
        self.open(conn)?;
        Ok(self.content.as_ref().expect("opened").changes())
    }

    /// The changes in the folder by the thing each was made to, the thing changed last first.
    pub fn records(&mut self, conn: &mut Conn) -> HResult<Vec<content::RecordSummary>> {
        self.open(conn)?;
        Ok(self.content.as_ref().expect("opened").records())
    }

    /// The folder's files with changes in them.
    pub fn files(&mut self, conn: &mut Conn) -> HResult<BTreeSet<String>> {
        self.open(conn)?;
        Ok(self.content.as_ref().expect("opened").entries().map(|e| e.id.file()).collect())
    }

    /// The rows changed outside forge, waiting for [`Self::settle`].
    pub fn clashes(&self) -> &[Clash] {
        &self.clashes
    }

    /// The current rows of these tracked rows, by id.
    pub(super) fn actual(&mut self, conn: &mut Conn, ids: &BTreeMap<Id, Vec<(String, Value)>>) -> HResult<HashMap<Id, Row>> {
        let mut by_table: HashMap<&str, Vec<Vec<(String, Value)>>> = HashMap::new();
        for (id, key) in ids {
            by_table.entry(id.table.as_str()).or_default().push(key.clone());
        }
        let mut out = HashMap::new();
        for (table, keys) in by_table {
            let pk = self.key_columns(conn, table)?;
            for (_, row) in self.current_rows(conn, table, &keys)? {
                out.insert(Id::of(table, &Self::key_of(&pk, &row)), row);
            }
        }
        Ok(out)
    }

    /// Read the changes folder again and make the game match it: every row it names is
    /// checked, written when it is in a state forge knows, and listed as a [`Clash`] when it
    /// isn't; rows that left the folder go back to what they were. This session's Undo list
    /// starts over when anything was written (its changes may no longer fit).
    pub fn sync(&mut self, conn: &mut Conn) -> HResult<Synced> {
        let content = self.read_folder(conn)?;
        let applied = self.applied_all()?;
        let mut ids: BTreeMap<Id, Vec<(String, Value)>> = BTreeMap::new();
        for e in content.entries() {
            ids.insert(e.id.clone(), e.key.clone());
        }
        for (id, (key, _)) in &applied {
            ids.entry(id.clone()).or_insert_with(|| key.clone());
        }
        let actual = self.actual(conn, &ids)?;
        let mut items: Vec<Item> = Vec::new();
        let mut touched: Vec<Tracked> = Vec::new();
        let mut clashes = Vec::new();
        for (id, key) in &ids {
            let now = content.get(id).map(|e| &e.change);
            let was = applied.get(id).map(|(_, c)| c);
            let row = actual.get(id);
            match content::step(now, was, row) {
                Step::Fine => {
                    if now != was {
                        touched.push((id.clone(), key.clone(), now.cloned()));
                    }
                }
                Step::Write(goal) => {
                    items.push(Item { table: id.table.clone(), before: row.cloned(), after: goal });
                    touched.push((id.clone(), key.clone(), now.cloned()));
                }
                Step::Conflict(why) => clashes.push(Clash {
                    token: Self::key_hash(id, key),
                    what: key_text(&id.table, key),
                    why,
                    id: id.clone(),
                    key: key.clone(),
                }),
            }
        }
        self.content = Some(content);
        let refs: Vec<&Item> = items.iter().collect();
        self.write(conn, &refs, Dir::Forward)?;
        self.applied_put(&touched)?;
        if !items.is_empty() {
            self.done.clear();
            self.redo.clear();
        }
        let done = Synced { written: items.len(), clashes: clashes.len(), tables: items.iter().map(|i| i.table.clone()).collect() };
        self.clashes = clashes;
        Ok(done)
    }

    /// Settle a row changed outside forge: `mine` writes what the changes folder says over it; else
    /// the changes folder takes what is there (a changed row keeps the columns that still differ
    /// from what they were; anything else is let go).
    pub fn settle(&mut self, conn: &mut Conn, token: &str, mine: bool) -> HResult<String> {
        self.open(conn)?;
        let Some(at) = self.clashes.iter().position(|c| c.token == token) else {
            return Err(HistoryError::Other("that row is settled already".into()));
        };
        let clash = self.clashes[at].clone();
        let now = self.content.as_ref().expect("opened").get(&clash.id).map(|e| e.change.clone());
        let was = self.applied_all()?.remove(&clash.id).map(|(_, c)| c);
        let mut one = BTreeMap::new();
        one.insert(clash.id.clone(), clash.key.clone());
        let row = self.actual(conn, &one)?.remove(&clash.id);
        let kept = if mine {
            let goal = content::forced(now.as_ref(), was.as_ref(), row.as_ref())
                .map_err(|why| HistoryError::Other(format!("{}: {why}, so the folder's change can't be made. Keep what's there instead.", clash.what)))?;
            let item = Item { table: clash.id.table.clone(), before: row, after: goal };
            self.write(conn, &[&item], Dir::Forward)?;
            now
        } else {
            let kept = content::adopted(now.as_ref(), row.as_ref());
            let content = self.content.as_mut().expect("opened");
            let mut files = BTreeSet::new();
            files.insert(content.put(clash.id.clone(), clash.key.clone(), kept.clone()));
            if kept.is_none() {
                content.drop_log(&clash.id);
            }
            content.save(&files, None)?;
            kept
        };
        self.applied_put(&[(clash.id.clone(), clash.key.clone(), kept)])?;
        self.clashes.remove(at);
        Ok(clash.what)
    }
}
