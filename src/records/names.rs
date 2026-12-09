//! Names for ids the world database gives meaning to but forge has no editor for: game events
//! (`game_event.description`), area triggers (`areatrigger_template.name`, the row of the
//! newest build the server uses) and random suffix lists (`item_enchantment_template`: the
//! page names a list by its suffixes). The page's id boxes show and search them.

use mysql::prelude::Queryable;
use mysql::Conn;

use crate::changes::history::{q, HistoryError};
use crate::records::record::BUILD;

/// Every game event: (id, what it is), "Midsummer Fire Festival".
pub fn game_events(conn: &mut Conn, world: &str) -> Result<Vec<(u32, String)>, HistoryError> {
    let all: Vec<(u32, Option<String>)> =
        conn.query(format!("SELECT `entry`, `description` FROM {}.`game_event` ORDER BY `entry`", q(world)))?;
    Ok(all.into_iter().map(|(id, d)| (id, d.unwrap_or_default())).collect())
}

/// Every random suffix list: (id, its suffixes' `ItemRandomProperties.dbc` ids), the ones any
/// patch has.
pub fn suffix_lists(conn: &mut Conn, world: &str) -> Result<Vec<(u32, Vec<u32>)>, HistoryError> {
    let all: Vec<(u32, u32)> = conn.query(format!(
        "SELECT DISTINCT `entry`, `ench` FROM {}.`item_enchantment_template` ORDER BY `entry`, `ench`",
        q(world)
    ))?;
    let mut out: Vec<(u32, Vec<u32>)> = Vec::new();
    for (entry, ench) in all {
        match out.last_mut() {
            Some((e, list)) if *e == entry => list.push(ench),
            _ => out.push((entry, vec![ench])),
        }
    }
    Ok(out)
}

/// Every area trigger: (id, its name), "Stormwind - Visitor's Center", from the newest row
/// at or under the client's build.
pub fn area_triggers(conn: &mut Conn, world: &str) -> Result<Vec<(u32, String)>, HistoryError> {
    let mut all: Vec<(u32, u32, String)> = conn.query(format!(
        "SELECT `id`, `build`, `name` FROM {}.`areatrigger_template` WHERE `build` <= {BUILD} ORDER BY `id`, `build` DESC",
        q(world)
    ))?;
    all.dedup_by_key(|(id, _, _)| *id);
    Ok(all.into_iter().map(|(id, _, name)| (id, name)).collect())
}
