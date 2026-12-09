//! Who uses a list ([`users`]), every list of a kind with its users' names ([`index`]), and
//! the id a new one gets ([`next_id`]).

use super::*;

/// Who uses a list: the creatures naming it (or owning it), or for a shared drop list the loot
/// tables rolling it.
pub fn users(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    kind: &ListKind,
    id: u32,
) -> Result<Vec<User>, HistoryError> {
    if id == 0 {
        return Ok(Vec::new());
    }
    Ok(users_of(conn, world, patch, kind, Some(id))?.remove(&id).unwrap_or_default())
}

/// Who uses each list of a kind, by list id, read at once (what [`users`] says of one, for
/// every list: a page naming many lists' users reads them in one go).
pub fn users_by_list(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    kind: &ListKind,
) -> Result<HashMap<u32, Vec<User>>, HistoryError> {
    users_of(conn, world, patch, kind, None)
}

/// Who uses the lists of a kind, by list id: list `only`'s, or every list's.
fn users_of(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    kind: &ListKind,
    only: Option<u32>,
) -> Result<HashMap<u32, Vec<User>>, HistoryError> {
    let mut out: HashMap<u32, Vec<User>> = HashMap::new();
    let wanted = |id: u32| only.is_none_or(|o| o == id);
    if kind.key == "reference" {
        for k in LOOT_KINDS {
            if !crate::records::sql::has_column(conn, world, k.table, "mincountOrRef")? {
                continue;
            }
            let rows: Vec<(i64, u32)> = conn.exec(
                format!(
                    "SELECT DISTINCT -`mincountOrRef`, `entry` FROM {}.{} \
                     WHERE `mincountOrRef` < 0 AND (? = 0 OR `mincountOrRef` = -?) ORDER BY `entry`",
                    q(world),
                    q(k.table)
                ),
                (only.unwrap_or(0), only.unwrap_or(0)),
            )?;
            for (r, e) in rows {
                out.entry(r as u32).or_default().push(User::List(k.key, e));
            }
        }
        return Ok(out);
    }
    if kind.key == GO_LOOT.key {
        // Chests (type 3), fishing bobbers (17) and pools (25) naming it in data1.
        for (id, objects) in object_loot_users(conn, world, patch)? {
            if wanted(id) {
                out.insert(id, objects.into_iter().map(|(e, n)| User::Object(e, n)).collect());
            }
        }
        return Ok(out);
    }
    if kind.for_items() {
        // Contents: the item with that entry; a disenchant table: items naming it.
        let column = if kind.key == ITEM_LOOT.key { "entry" } else { "disenchant_id" };
        for (id, items) in item_users(conn, world, patch, column)? {
            if wanted(id) {
                out.insert(id, items.into_iter().map(|(e, n)| User::Item(e, n)).collect());
            }
        }
        return Ok(out);
    }
    let column = kind.column.unwrap_or("entry");
    // Creatures with a row of any patch naming it, called by the row the server uses.
    let rows: Vec<(u32, u32, Option<String>)> = conn.exec(
        format!(
            "SELECT t.`entry`, t.{c}, (SELECT n.`name` FROM {w}.`creature_template` n \
                WHERE n.`entry` = t.`entry` AND n.`patch` <= ? ORDER BY n.`patch` DESC LIMIT 1) \
             FROM {w}.`creature_template` t WHERE t.{c} > 0 AND (? = 0 OR t.{c} = ?) \
             GROUP BY t.`entry`, t.{c} ORDER BY t.`entry`",
            w = q(world),
            c = q(column)
        ),
        (patch, only.unwrap_or(0), only.unwrap_or(0)),
    )?;
    for (e, id, n) in rows {
        out.entry(id).or_default().push(User::Creature(e, n.unwrap_or_default()));
    }
    if kind.layout == Layout::Gossip {
        // Gameobjects showing it: quest givers (type 2, data3) and goobers (type 10, data19).
        if crate::records::sql::has_column(conn, world, "gameobject_template", "data19")? {
            let rows: Vec<(u32, u32, Option<String>)> = conn.exec(
                format!(
                    "SELECT `entry`, IF(`type` = 2, `data3`, `data19`) AS m, MAX(`name`) \
                     FROM {}.`gameobject_template` \
                     WHERE ((`type` = 2 AND `data3` > 0) OR (`type` = 10 AND `data19` > 0)) \
                     GROUP BY `entry`, m HAVING ? = 0 OR m = ? ORDER BY `entry`",
                    q(world)
                ),
                (only.unwrap_or(0), only.unwrap_or(0)),
            )?;
            for (e, id, n) in rows {
                out.entry(id).or_default().push(User::Object(e, n.unwrap_or_default()));
            }
        }
        // Menus whose options open it.
        let menus: Vec<(u32, u32)> = conn.exec(
            format!(
                "SELECT DISTINCT `action_menu_id`, `menu_id` FROM {}.`gossip_menu_option` \
                 WHERE `option_id` = 1 AND `action_menu_id` > 0 AND `menu_id` <> `action_menu_id` \
                 AND (? = 0 OR `action_menu_id` = ?) ORDER BY `menu_id`",
                q(world)
            ),
            (only.unwrap_or(0), only.unwrap_or(0)),
        )?;
        for (id, m) in menus {
            out.entry(id).or_default().push(User::List(GOSSIP.key, m));
        }
    }
    Ok(out)
}

/// Items by a column's value (`entry` or `disenchant_id`; effective rows), as (entry, name).
pub(super) fn item_users(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    column: &str,
) -> Result<HashMap<u32, Vec<(u32, String)>>, HistoryError> {
    let mut out: HashMap<u32, Vec<(u32, String)>> = HashMap::new();
    if !crate::records::sql::has_column(conn, world, "item_template", "disenchant_id")? {
        return Ok(out);
    }
    let rows: Vec<(u32, i64, Option<String>)> = conn.exec(
        format!(
            "SELECT `entry`, {}, `name` FROM {}.`item_template` WHERE `patch` <= ? \
             ORDER BY `entry`, `patch`",
            q(column),
            q(world)
        ),
        (patch,),
    )?;
    let mut last: Vec<(u32, i64, String)> = Vec::new();
    for (e, c, n) in rows {
        let row = (e, c, n.unwrap_or_default());
        match last.last_mut() {
            Some(l) if l.0 == e => *l = row,
            _ => last.push(row),
        }
    }
    for (e, c, n) in last {
        if c > 0 {
            out.entry(c as u32).or_default().push((e, n));
        }
    }
    Ok(out)
}

/// Gameobjects using a loot table, by table id: the effective rows of chests, fishing bobbers
/// and pools (types 3, 17, 25; `data1`), as (entry, name).
pub(super) fn object_loot_users(
    conn: &mut Conn,
    world: &str,
    patch: u32,
) -> Result<HashMap<u32, Vec<(u32, String)>>, HistoryError> {
    let mut out: HashMap<u32, Vec<(u32, String)>> = HashMap::new();
    if !crate::records::sql::has_column(conn, world, "gameobject_template", "data1")? {
        return Ok(out);
    }
    let rows: Vec<(u32, i64, i64, Option<String>)> = conn.exec(
        format!(
            "SELECT `entry`, `type`, `data1`, `name` FROM {}.`gameobject_template` \
             WHERE `patch` <= ? ORDER BY `entry`, `patch`",
            q(world)
        ),
        (patch,),
    )?;
    let mut last: Vec<(u32, i64, i64, String)> = Vec::new();
    for (e, t, d, n) in rows {
        let row = (e, t, d, n.unwrap_or_default());
        match last.last_mut() {
            Some(l) if l.0 == e => *l = row,
            _ => last.push(row),
        }
    }
    for (e, t, d, n) in last {
        if d > 0 && crate::records::gameobjects::types::loot_column(t).is_some() {
            out.entry(d as u32).or_default().push((e, n));
        }
    }
    Ok(out)
}

/// The shared drop lists a loot list's rows point at, with their items.
pub(super) fn references(
    conn: &mut Conn,
    world: &str,
    kind: &ListKind,
    rec: &Record,
) -> Result<HashMap<u32, RefItems>, HistoryError> {
    let mut out = HashMap::new();
    if kind.layout != Layout::Loot {
        return Ok(out);
    }
    let mut ids: Vec<u32> = Vec::new();
    for r in rec.rows(kind.table) {
        let m = record::int(r, "mincountOrRef");
        if m < 0 && !ids.contains(&(-m as u32)) {
            ids.push(-m as u32);
        }
    }
    if ids.is_empty() || !crate::records::sql::has_column(conn, world, REFERENCE.table, "entry")? {
        return Ok(out);
    }
    let list = vec!["?"; ids.len()].join(", ");
    let rows: Vec<(u32, u32, f64)> = conn.exec(
        format!(
            "SELECT `entry`, `item`, `ChanceOrQuestChance` FROM {}.{} \
             WHERE `entry` IN ({list}) ORDER BY `entry`, `groupid`, `item`",
            q(world),
            q(REFERENCE.table)
        ),
        ids.iter().map(|i| Value::from(*i)).collect::<Vec<_>>(),
    )?;
    for id in ids {
        out.insert(id, Vec::new());
    }
    for (e, item, chance) in rows {
        out.entry(e).or_insert_with(Vec::new).push((item, chance));
    }
    Ok(out)
}

/// Every list of a kind (ids with rows), with its users, by id.
pub fn index(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    kind: &ListKind,
) -> Result<Vec<ListSummary>, HistoryError> {
    if !crate::records::sql::has_column(conn, world, kind.table, kind.id_column)? {
        return Ok(Vec::new());
    }
    let c = q(kind.id_column);
    let counts: Vec<(u32, u64)> = conn.query(format!(
        "SELECT {c}, CAST({} AS UNSIGNED) FROM {}.{} WHERE {c} <> 0 GROUP BY {c} ORDER BY {c}",
        count_sql(kind),
        q(world),
        q(kind.table)
    ))?;
    // A spell list's own description, searchable too.
    let mut described: HashMap<u32, String> = HashMap::new();
    if kind.layout == Layout::Spells && crate::records::sql::has_column(conn, world, kind.table, "name")? {
        let rows: Vec<(u32, String)> =
            conn.query(format!("SELECT `entry`, `name` FROM {}.{}", q(world), q(kind.table)))?;
        described.extend(rows);
    }
    // id → user names.
    let mut names: HashMap<u32, Vec<String>> = HashMap::new();
    if kind.key == "reference" {
        for k in LOOT_KINDS {
            if !crate::records::sql::has_column(conn, world, k.table, "mincountOrRef")? {
                continue;
            }
            let rows: Vec<(i64, u32)> = conn.query(format!(
                "SELECT DISTINCT -`mincountOrRef`, `entry` FROM {}.{} WHERE `mincountOrRef` < 0",
                q(world),
                q(k.table)
            ))?;
            for (r, e) in rows {
                names
                    .entry(r as u32)
                    .or_default()
                    .push(format!("{} #{e}", k.title.to_lowercase()));
            }
        }
    } else if kind.for_items() {
        let column = if kind.key == ITEM_LOOT.key { "entry" } else { "disenchant_id" };
        for (id, items) in item_users(conn, world, patch, column)? {
            names
                .entry(id)
                .or_default()
                .extend(items.into_iter().map(|(e, n)| format!("{n} ({e})")));
        }
    } else if kind.key == GO_LOOT.key {
        for (id, objects) in object_loot_users(conn, world, patch)? {
            names
                .entry(id)
                .or_default()
                .extend(objects.into_iter().map(|(e, n)| format!("{n} ({e})")));
        }
    } else {
        let column = kind.column.unwrap_or("entry");
        // Each creature's effective row (rows come by entry then patch: the last one wins).
        let rows: Vec<(u32, i64, Option<String>)> = conn.exec(
            format!(
                "SELECT `entry`, {}, `name` FROM {}.`creature_template` WHERE `patch` <= ? \
                 ORDER BY `entry`, `patch`",
                q(column),
                q(world)
            ),
            (patch,),
        )?;
        let mut last: Vec<(u32, i64, String)> = Vec::new();
        for (e, c, n) in rows {
            match last.last_mut() {
                Some(l) if l.0 == e => *l = (e, c, n.unwrap_or_default()),
                _ => last.push((e, c, n.unwrap_or_default())),
            }
        }
        for (e, c, n) in last {
            if c > 0 {
                names.entry(c as u32).or_default().push(format!("{n} ({e})"));
            }
        }
    }
    Ok(counts
        .into_iter()
        .map(|(id, rows)| {
            let users = names.remove(&id).unwrap_or_default();
            let about = described.remove(&id).unwrap_or_default();
            let first = users.first().cloned().unwrap_or_else(|| about.clone());
            ListSummary {
                id,
                rows: rows as u32,
                users: users.len() as u32,
                first,
                names_lc: format!("{} {about}", users.join(" ")).to_lowercase(),
            }
        })
        .collect())
}

/// The id a new list of a kind gets: `prefer` when no row has it (VMaNGOS gives a creature's
/// loot table its entry), else one past the highest.
pub fn next_id(
    conn: &mut Conn,
    world: &str,
    kind: &ListKind,
    prefer: Option<u32>,
) -> Result<u32, HistoryError> {
    if let Some(p) = prefer.filter(|p| *p != 0) {
        // A fork without the table has no row to be in the way.
        let taken = crate::records::sql::has_column(conn, world, kind.table, kind.id_column)?
            && crate::records::sql::has_row(conn, world, kind.table, kind.id_column, p)?;
        if !taken {
            return Ok(p);
        }
    }
    let mut next = crate::records::sql::next_id(conn, world, kind.table, kind.id_column)?;
    if kind.layout == Layout::Gossip {
        next = next.max(crate::records::sql::next_id(conn, world, OPTIONS, "menu_id")?);
    }
    Ok(next)
}
