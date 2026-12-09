//! What the record modules ask about the world database itself: the next free id of a
//! table, whether it has a row or a column (forks and versions differ), a table's default
//! row, the name a template goes by (one, or every one's).

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, HistoryError};

/// One past the highest `column` of `table`: the id a new record, list or spawn gets.
pub(crate) fn next_id(conn: &mut Conn, world: &str, table: &str, column: &str) -> Result<u32, HistoryError> {
    let top: Option<Option<u64>> = conn.query_first(format!("SELECT MAX({}) FROM {}.{}", q(column), q(world), q(table)))?;
    u32::try_from(top.flatten().unwrap_or(0) + 1).map_err(|_| HistoryError::Other(format!("{table} has no ids left")))
}

/// Whether any row of `table` has `column` = `id` (a new record's id must be free).
pub(crate) fn has_row(conn: &mut Conn, world: &str, table: &str, column: &str, id: u32) -> Result<bool, HistoryError> {
    let n: Option<u64> = conn.exec_first(format!("SELECT COUNT(*) FROM {}.{} WHERE {} = ?", q(world), q(table), q(column)), (id,))?;
    Ok(n.unwrap_or(0) > 0)
}

/// The name a record goes by: `column` of the row of `table` the server uses (the newest whose
/// `patch` is no later than `patch`; with none, its newest). Empty when it has no row.
pub(crate) fn template_name(conn: &mut Conn, world: &str, patch: u32, table: &str, column: &str, entry: u32) -> Result<String, HistoryError> {
    let name: Option<Option<String>> = conn.exec_first(
        format!(
            "SELECT {} FROM {}.{} WHERE `entry` = ? ORDER BY (`patch` <= ?) DESC, `patch` DESC LIMIT 1",
            q(column),
            q(world),
            q(table)
        ),
        (entry, patch),
    )?;
    Ok(name.flatten().unwrap_or_default())
}

/// [`template_name`] of every record of `table` at once, by entry.
pub(crate) fn template_names(conn: &mut Conn, world: &str, patch: u32, table: &str, column: &str) -> Result<std::collections::HashMap<u32, String>, HistoryError> {
    // Rows by entry, the ones the server could use last: the last row of each entry wins.
    let rows: Vec<(u32, Option<String>)> = conn.exec(
        format!("SELECT `entry`, {} FROM {}.{} ORDER BY `entry`, (`patch` <= ?), `patch`", q(column), q(world), q(table)),
        (patch,),
    )?;
    Ok(rows.into_iter().map(|(e, n)| (e, n.unwrap_or_default())).collect())
}

/// A row of `table`'s column defaults, typed as reading the row back would type it (FLOAT as
/// f32, DOUBLE as f64, BIGINT UNSIGNED as unsigned, other integers signed, text as bytes).
pub(crate) fn default_row(
    conn: &mut Conn,
    world: &str,
    table: &str,
) -> Result<Vec<(String, Value)>, HistoryError> {
    let cols: Vec<(String, String, String, Option<String>, String)> = conn.exec(
        "SELECT `COLUMN_NAME`, `DATA_TYPE`, `COLUMN_TYPE`, `COLUMN_DEFAULT`, `IS_NULLABLE` \
         FROM information_schema.`COLUMNS` WHERE `TABLE_SCHEMA` = ? AND `TABLE_NAME` = ? \
         ORDER BY `ORDINAL_POSITION`",
        (world, table),
    )?;
    if cols.is_empty() {
        return Err(HistoryError::Other(format!("{world} has no {table} table")));
    }
    Ok(cols
        .into_iter()
        .map(|(name, data, full, default, nullable)| {
            let v = typed_default(&data, &full, default.as_deref(), nullable == "YES");
            (name, v)
        })
        .collect())
}

/// A column default as its value (MariaDB quotes text defaults and spells NULL out).
fn typed_default(data: &str, full: &str, default: Option<&str>, nullable: bool) -> Value {
    let default = default.filter(|d| !d.eq_ignore_ascii_case("NULL"));
    let Some(d) = default else {
        if nullable {
            return Value::NULL;
        }
        return typed_default(data, full, Some("0"), false);
    };
    let text = d.trim_matches('\'');
    let n = text.parse::<f64>().unwrap_or(0.0);
    match data {
        "float" => Value::Float(n as f32),
        "double" | "decimal" => Value::Double(n),
        "bigint" if full.contains("unsigned") => Value::UInt(n.max(0.0) as u64),
        "tinyint" | "smallint" | "mediumint" | "int" | "bigint" => Value::Int(n as i64),
        _ if default.is_none() => Value::Bytes(Vec::new()),
        _ => Value::Bytes(text.as_bytes().to_vec()),
    }
}

/// Whether `world` has this table and column (forks and versions differ; a missing one is
/// skipped).
pub(crate) fn has_column(
    conn: &mut Conn,
    world: &str,
    table: &str,
    column: &str,
) -> mysql::Result<bool> {
    let n: Option<u64> = conn.exec_first(
        "SELECT COUNT(*) FROM information_schema.`COLUMNS` \
         WHERE `TABLE_SCHEMA` = ? AND `TABLE_NAME` = ? AND `COLUMN_NAME` = ?",
        (world, table, column),
    )?;
    Ok(n.unwrap_or(0) > 0)
}
