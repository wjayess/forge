//! Writing to the game: rows of the world database (in chunked statements), and whole
//! client tables into forge's patch and the server's copy.

use super::*;

impl History {
    /// Write `items` (all at their origin) to their target side.
    pub(super) fn write(&mut self, conn: &mut Conn, items: &[&Item], dir: Dir) -> HResult<()> {
        if !items.is_empty() {
            self.writes += 1;
        }
        // Deletes and inserts batch per table; updates go one by one. Client tables are
        // written whole, once.
        let mut deletes: HashMap<String, Vec<Row>> = HashMap::new();
        let mut inserts: HashMap<String, Vec<Row>> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        let mut client: Vec<(&Item, Dir)> = Vec::new();
        for item in items {
            if item.table.starts_with("dbc:") {
                client.push((item, dir));
                continue;
            }
            let (origin, target) = match dir {
                Dir::Forward => (&item.before, &item.after),
                Dir::Back => (&item.after, &item.before),
            };
            if !order.contains(&item.table) {
                order.push(item.table.clone());
            }
            match (origin, target) {
                (Some(o), None) => deletes.entry(item.table.clone()).or_default().push(o.clone()),
                (None, Some(t)) => inserts.entry(item.table.clone()).or_default().push(t.clone()),
                (Some(o), Some(t)) => self.update_row(conn, &item.table, o, t)?,
                (None, None) => {}
            }
        }
        for table in &order {
            if let Some(rows) = deletes.get(table) {
                self.delete_rows(conn, table, rows)?;
            }
            if let Some(rows) = inserts.get(table) {
                self.insert_rows(conn, table, rows)?;
            }
        }
        self.write_client(&client)
    }

    /// Client tables: each changed table read as its bytes, its rows put or taken out, and
    /// written back into forge's patch and the server's copy.
    pub(super) fn write_client(&mut self, items: &[(&Item, Dir)]) -> HResult<()> {
        if items.is_empty() {
            return Ok(());
        }
        let client = self.client()?;
        let mut tables: Vec<(&'static crate::client::dbc_table::Schema, crate::client::dbc_file::DbcFile)> = Vec::new();
        for (item, dir) in items {
            let schema = schemas::schema_of(&item.table)
                .ok_or_else(|| HistoryError::Other(format!("forge doesn't edit the client's {}", item.table)))?;
            if !tables.iter().any(|(s, _)| s.file == schema.file) {
                tables.push((schema, client.file(schema).map_err(other)?));
            }
            let (_, t) = tables.iter_mut().find(|(s, _)| s.file == schema.file).expect("just added");
            let (origin, target) = match dir {
                Dir::Forward => (&item.before, &item.after),
                Dir::Back => (&item.after, &item.before),
            };
            if let Some(o) = origin {
                let moved = target.as_ref().is_none_or(|t| crate::client::dbc_table::id_of(t) != crate::client::dbc_table::id_of(o));
                if moved {
                    t.remove(crate::client::dbc_table::id_of(o));
                }
            }
            if let Some(row) = target {
                t.put(row);
            }
        }
        let refs: Vec<(&crate::client::dbc_table::Schema, &crate::client::dbc_file::DbcFile)> = tables.iter().map(|(s, t)| (*s, t)).collect();
        client.write(&refs).map_err(other)
    }

    pub(super) fn delete_rows(&mut self, conn: &mut Conn, table: &str, rows: &[Row]) -> HResult<()> {
        let pk = self.key_columns(conn, table)?;
        let t = format!("{}.{}", q(&self.world), q(table));
        if pk.is_empty() {
            for row in rows {
                let cond: Vec<String> = row.iter().map(|(c, _)| format!("{} <=> ?", q(c))).collect();
                let params: Vec<Value> = row.iter().map(|(_, v)| v.clone()).collect();
                conn.exec_drop(format!("DELETE FROM {t} WHERE {} LIMIT 1", cond.join(" AND ")), Params::Positional(params))?;
            }
            return Ok(());
        }
        let cols = pk.iter().map(|c| q(c)).collect::<Vec<_>>().join(", ");
        let one = format!("({})", vec!["?"; pk.len()].join(", "));
        for chunk in rows.chunks(CHUNK) {
            let list = vec![one.as_str(); chunk.len()].join(", ");
            let params: Vec<Value> = chunk.iter().flat_map(|r| Self::key_of(&pk, r).into_iter().map(|(_, v)| v)).collect();
            conn.exec_drop(format!("DELETE FROM {t} WHERE ({cols}) IN ({list})"), Params::Positional(params))?;
        }
        Ok(())
    }

    pub(super) fn insert_rows(&mut self, conn: &mut Conn, table: &str, rows: &[Row]) -> HResult<()> {
        let t = format!("{}.{}", q(&self.world), q(table));
        // Rows are grouped by column list (normally all the same).
        let mut groups: Vec<(Vec<String>, Vec<&Row>)> = Vec::new();
        for row in rows {
            let cols: Vec<String> = row.iter().map(|(c, _)| c.clone()).collect();
            match groups.iter_mut().find(|(c, _)| *c == cols) {
                Some((_, list)) => list.push(row),
                None => groups.push((cols, vec![row])),
            }
        }
        for (cols, list) in groups {
            let names = cols.iter().map(|c| q(c)).collect::<Vec<_>>().join(", ");
            let one = format!("({})", vec!["?"; cols.len()].join(", "));
            // Keep under the prepared statement's 65,535 placeholders.
            let per = (60_000 / cols.len().max(1)).clamp(1, CHUNK);
            for chunk in list.chunks(per) {
                let values = vec![one.as_str(); chunk.len()].join(", ");
                let params: Vec<Value> = chunk.iter().flat_map(|r| r.iter().map(|(_, v)| v.clone())).collect();
                conn.exec_drop(format!("INSERT INTO {t} ({names}) VALUES {values}"), Params::Positional(params))?;
            }
        }
        Ok(())
    }

    pub(super) fn update_row(&mut self, conn: &mut Conn, table: &str, from: &Row, to: &Row) -> HResult<()> {
        let pk = self.key_columns(conn, table)?;
        let t = format!("{}.{}", q(&self.world), q(table));
        let set: Vec<String> = to.iter().map(|(c, _)| format!("{} = ?", q(c))).collect();
        let key = Self::key_of(&pk, from);
        let cond: Vec<String> = key.iter().map(|(c, _)| format!("{} <=> ?", q(c))).collect();
        let params: Vec<Value> = to.iter().map(|(_, v)| v.clone()).chain(key.iter().map(|(_, v)| v.clone())).collect();
        conn.exec_drop(
            format!("UPDATE {t} SET {} WHERE {} LIMIT 1", set.join(", "), cond.join(" AND ")),
            Params::Positional(params),
        )?;
        Ok(())
    }
}
