//! Restore: taking back changes that are in the folder (one, or every change of one thing),
//! whenever they were made.

use super::*;

impl History {
    /// Take back the changes `ids` (lines of the Changes window, or every change of one
    /// record): each row they wrote goes back to how it was before the first of them, and
    /// later changes lose what they did to the same columns ([`content::Content::restore_plan`]).
    /// One change like any other, which Undo takes back; refused when a row was changed
    /// outside forge since. Returns how many rows were written.
    pub fn restore(&mut self, conn: &mut Conn, ids: &BTreeSet<String>, label: &str) -> HResult<usize> {
        self.open(conn)?;
        let plan = self.content.as_ref().expect("opened").restore_plan(ids);
        if plan.rows.is_empty() {
            return Err(HistoryError::Other("that change isn't in the changes folder any more".into()));
        }
        let wanted: BTreeMap<Id, Vec<(String, Value)>> = plan.rows.iter().map(|r| (r.id.clone(), r.key.clone())).collect();
        let actual = self.actual(conn, &wanted)?;
        let mut items = Vec::new();
        for r in &plan.rows {
            let now = actual.get(&r.id);
            let outside = || {
                HistoryError::Other(format!(
                    "{} was changed outside forge since, so it can't be restored. Check for changes outside forge first.",
                    key_text(&r.id.table, &r.key)
                ))
            };
            // The row must be as the folder says (a change outside forge is answered first).
            match (&r.expect, now) {
                (Change::Deleted(_), None) => {}
                (Change::Changed(cols), Some(a)) => {
                    if let Goal::Cols { cols: back, .. } = &r.goal {
                        for (name, _) in back {
                            if let Some(c) = cols.iter().find(|c| c.name == *name) {
                                if !a.iter().any(|(n, v)| n == name && same_cell(v, &c.set)) {
                                    return Err(outside());
                                }
                            }
                        }
                    }
                }
                (Change::New(_), Some(_)) => {}
                _ => return Err(outside()),
            }
            let goal = match &r.goal {
                Goal::Gone => None,
                Goal::Back(row) => Some(row.clone()),
                Goal::Cols { cols, base } => {
                    let Some(mut g) = now.cloned().or_else(|| base.clone()) else { return Err(outside()) };
                    for (name, v) in cols {
                        content::put_cell(&mut g, name, v);
                    }
                    Some(g)
                }
            };
            let same = match (&goal, now) {
                (Some(g), Some(a)) => same_row(g, a),
                (None, None) => true,
                _ => false,
            };
            if !same {
                items.push(Item { table: r.id.table.clone(), before: now.cloned(), after: goal });
            }
        }
        if items.is_empty() {
            // Already as it was: only the list still named it.
            let content = self.content.as_mut().expect("opened");
            let mut files = BTreeSet::new();
            for op in &plan.ops {
                files.insert(content.apply(op, true));
            }
            content.save(&files, None)?;
            return Ok(0);
        }
        let n = items.len();
        self.record_as(conn, &format!("Restore: {label}"), false, Log::Restore(&plan.ops), &items)?;
        Ok(n)
    }
}
