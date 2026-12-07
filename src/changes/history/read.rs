//! Reading the game as it is now: the rows at a set of keys, and whether each still stands
//! as a change left it.

use super::*;

impl History {
    /// The current rows at these keys, by key json.
    pub(crate) fn current_rows(
        &mut self,
        conn: &mut Conn,
        table: &str,
        keys: &[Vec<(String, Value)>],
    ) -> HResult<HashMap<String, Row>> {
        let pk = self.key_columns(conn, table)?;
        let mut out = HashMap::new();
        if let Some(schema) = schemas::schema_of(table) {
            let t = self.client()?.read(schema).map_err(other)?;
            for key in keys {
                let id = key.first().map_or(0, |(_, v)| match v {
                    Value::UInt(u) => *u as u32,
                    Value::Int(i) => *i as u32,
                    _ => 0,
                });
                if let Some(r) = t.find(id) {
                    out.insert(Self::key_json(&Self::key_of(&pk, r)), r.clone());
                }
            }
            return Ok(out);
        }
        let t = format!("{}.{}", q(&self.world), q(table));
        if pk.is_empty() {
            // No key: one lookup per row, matching every column (null-safe).
            for key in keys {
                let cond: Vec<String> = key.iter().map(|(c, _)| format!("{} <=> ?", q(c))).collect();
                let params = key.iter().map(|(_, v)| v.clone()).collect();
                let rows = read_rows(conn, &format!("SELECT * FROM {t} WHERE {} LIMIT 1", cond.join(" AND ")), params)?;
                if let Some(r) = rows.into_iter().next() {
                    out.insert(Self::key_json(&Self::key_of(&pk, &r)), r);
                }
            }
            return Ok(out);
        }
        let cols = pk.iter().map(|c| q(c)).collect::<Vec<_>>().join(", ");
        let one = format!("({})", vec!["?"; pk.len()].join(", "));
        let mut seen = HashSet::new();
        let unique: Vec<&Vec<(String, Value)>> = keys.iter().filter(|k| seen.insert(Self::key_json(k))).collect();
        for chunk in unique.chunks(CHUNK) {
            let list = vec![one.as_str(); chunk.len()].join(", ");
            let params: Vec<Value> = chunk.iter().flat_map(|k| k.iter().map(|(_, v)| v.clone())).collect();
            let rows = read_rows(conn, &format!("SELECT * FROM {t} WHERE ({cols}) IN ({list})"), params)?;
            for r in rows {
                out.insert(Self::key_json(&Self::key_of(&pk, &r)), r);
            }
        }
        Ok(out)
    }

    /// Where each item stands, for writing it in `dir`.
    pub(super) fn stands(&mut self, conn: &mut Conn, items: &[Item], dir: Dir) -> HResult<Vec<Stand>> {
        // Batch the row lookups per table.
        let mut wanted: HashMap<String, Vec<Vec<(String, Value)>>> = HashMap::new();
        for item in items {
            let pk = self.key_columns(conn, &item.table)?;
            for row in [&item.before, &item.after].into_iter().flatten() {
                wanted.entry(item.table.clone()).or_default().push(Self::key_of(&pk, row));
            }
        }
        let mut current: HashMap<String, HashMap<String, Row>> = HashMap::new();
        for (table, keys) in &wanted {
            let rows = self.current_rows(conn, table, keys)?;
            current.insert(table.clone(), rows);
        }
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let pk = self.key_columns(conn, &item.table)?;
            let (origin, target) = match dir {
                Dir::Forward => (&item.before, &item.after),
                Dir::Back => (&item.after, &item.before),
            };
            let now = current.get(&item.table);
            let at = |row: &Row| now.and_then(|m| m.get(&Self::key_json(&Self::key_of(&pk, row))));
            // Is the table in the state `want`, as far as `want` and `other` cover?
            let holds = |want: &Option<Row>, other: &Option<Row>| -> bool {
                let want_ok = match want {
                    Some(w) => at(w).is_some_and(|cur| same_row(cur, w)),
                    None => true,
                };
                // The other side's key must be empty, unless the two share a key.
                let other_ok = match (other, want) {
                    (Some(o), Some(w)) if Self::key_of(&pk, o) == Self::key_of(&pk, w) => true,
                    (Some(o), _) => at(o).is_none(),
                    (None, _) => true,
                };
                want_ok && other_ok
            };
            out.push(if holds(origin, target) {
                Stand::AtOrigin
            } else if holds(target, origin) {
                Stand::AtTarget
            } else {
                Stand::Neither
            });
        }
        Ok(out)
    }
}
