//! What the tables look like: the columns, kinds and keys of the world database's tables and
//! of the client tables forge edits, read once per connection.

use super::*;

/// The world database's tables and the client tables forge edits: their columns, kinds and
/// keys, read once per connection.
pub struct Tables {
    columns: HashMap<String, Vec<(String, Kind)>>,
    keys: HashMap<String, Vec<String>>,
}

impl Tables {
    pub(crate) fn read(conn: &mut Conn, world: &str) -> HResult<Self> {
        let mut columns: HashMap<String, Vec<(String, Kind)>> = HashMap::new();
        let cols: Vec<(String, String, String, String)> = conn.exec(
            "SELECT `TABLE_NAME`, `COLUMN_NAME`, `DATA_TYPE`, `COLUMN_TYPE` \
             FROM information_schema.`COLUMNS` WHERE `TABLE_SCHEMA` = ? \
             ORDER BY `TABLE_NAME`, `ORDINAL_POSITION`",
            (world,),
        )?;
        for (table, column, data, full) in cols {
            let kind = match data.to_ascii_lowercase().as_str() {
                "tinyint" | "smallint" | "mediumint" | "int" | "bigint" | "year" | "bit" => {
                    if full.to_ascii_lowercase().contains("unsigned") { Kind::UInt } else { Kind::Int }
                }
                "float" => Kind::Float,
                "double" => Kind::Double,
                _ => Kind::Text,
            };
            columns.entry(table).or_default().push((column, kind));
        }
        let mut keys: HashMap<String, Vec<String>> = HashMap::new();
        let primary: Vec<(String, String)> = conn.exec(
            "SELECT `TABLE_NAME`, `COLUMN_NAME` FROM information_schema.`KEY_COLUMN_USAGE` \
             WHERE `TABLE_SCHEMA` = ? AND `CONSTRAINT_NAME` = 'PRIMARY' \
             ORDER BY `TABLE_NAME`, `ORDINAL_POSITION`",
            (world,),
        )?;
        for (table, column) in primary {
            keys.entry(table).or_default().push(column);
        }
        // A table without a primary key: its first unique key whose columns are all NOT NULL
        // (such a key tells rows apart as a primary key would; `npc_trainer`'s entry + spell +
        // build). With none, every column is the key.
        let unique: Vec<(String, String, String, String)> = conn.exec(
            "SELECT `TABLE_NAME`, `INDEX_NAME`, `COLUMN_NAME`, `NULLABLE` \
             FROM information_schema.`STATISTICS` \
             WHERE `TABLE_SCHEMA` = ? AND `NON_UNIQUE` = 0 AND `INDEX_NAME` <> 'PRIMARY' \
             ORDER BY `TABLE_NAME`, `INDEX_NAME`, `SEQ_IN_INDEX`",
            (world,),
        )?;
        let mut found: Vec<(String, String, Vec<String>, bool)> = Vec::new();
        for (table, index, column, nullable) in unique {
            match found.last_mut() {
                Some((t, i, cols, ok)) if *t == table && *i == index => {
                    cols.push(column);
                    *ok &= nullable.is_empty();
                }
                _ => found.push((table, index, vec![column], nullable.is_empty())),
            }
        }
        for (table, _, cols, ok) in found {
            if ok && !keys.contains_key(&table) {
                keys.insert(table, cols);
            }
        }
        for schema in schemas::EDITABLE {
            let table = schemas::table_name(schema);
            let cols: Vec<(String, Kind)> = schema
                .fields
                .iter()
                .map(|(name, kind)| {
                    let kind = match kind {
                        crate::client::dbc_table::Kind::UInt => Kind::UInt,
                        crate::client::dbc_table::Kind::Int => Kind::Int,
                        crate::client::dbc_table::Kind::Float => Kind::Float,
                        crate::client::dbc_table::Kind::Str => Kind::Text,
                    };
                    (name.to_string(), kind)
                })
                .collect();
            keys.insert(table.clone(), cols.first().map(|(n, _)| n.clone()).into_iter().collect());
            columns.insert(table, cols);
        }
        Ok(Self { columns, keys })
    }

    /// A table's columns in its own order, each with its kind.
    pub(crate) fn kinds(&self, table: &str) -> Vec<(String, Kind)> {
        self.columns.get(table).cloned().unwrap_or_default()
    }
}

impl Shape for Tables {
    fn key(&self, table: &str) -> Vec<String> {
        self.keys.get(table).cloned().unwrap_or_default()
    }

    fn columns(&self, table: &str) -> Vec<String> {
        self.columns.get(table).map(|c| c.iter().map(|(n, _)| n.clone()).collect()).unwrap_or_default()
    }

    fn kind(&self, table: &str, column: &str) -> Kind {
        match self.columns.get(table).and_then(|c| c.iter().find(|(n, _)| n == column)) {
            Some((_, kind)) => *kind,
            // A client table's fields past what forge names keep their raw numbers.
            None if table.starts_with("dbc:") && column.starts_with("field") => Kind::UInt,
            None => Kind::Unknown,
        }
    }
}
