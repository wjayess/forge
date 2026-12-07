//! Reading one list ([`load`]): its rows, who uses it, and what its layout shows beside the
//! rows (a gossip menu's texts and conditions, an AI event's script steps, the items of the
//! shared drop lists its rows roll).

use super::*;

/// How many free ids [`AiInfo::free_ids`] holds (more than a creature ever has events).
pub(super) const FREE_EVENT_IDS: usize = 40;

/// Rows in the order the editor shows them: loot by group (shared drop lists last) then item,
/// vendor by slot, trainer by level then spell.
pub fn sort_rows(kind: &ListKind, rows: &mut [crate::changes::history::Row]) {
    let i = |r: &crate::changes::history::Row, c: &str| record::int(r, c);
    match kind.layout {
        Layout::Loot => {
            rows.sort_by_key(|r| (i(r, "mincountOrRef") < 0, i(r, "groupid"), i(r, "item")))
        }
        Layout::Vendor => rows.sort_by_key(|r| (i(r, "slot"), i(r, "item"))),
        Layout::Trainer => rows.sort_by_key(|r| (i(r, "reqlevel"), i(r, "spell"))),
        Layout::Gossip => rows.sort_by_key(|r| (i(r, "condition_id"), i(r, "text_id"))),
        Layout::AiEvents => rows.sort_by_key(|r| i(r, "id")),
        Layout::Equipment | Layout::Spells => {}
    }
}

/// One list (an empty one for an id with no rows: a new list starts from it).
pub fn load(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    kind: &'static ListKind,
    id: u32,
) -> Result<ListRecord, HistoryError> {
    let mut record = record::load(conn, world, &[(kind.table, kind.id_column, Value::from(id))])?;
    if !record.defaults.contains_key(kind.table) {
        return Err(HistoryError::Other(format!("this world has no {} table", kind.table)));
    }
    if id == 0 {
        // Entry 0 is no list (creature loot 0 is the players' insignia).
        record.rows_mut(kind.table).clear();
    }
    sort_rows(kind, record.rows_mut(kind.table));
    // Id 0 is nobody's list (every creature without one "uses" it).
    let users = if id == 0 { Vec::new() } else { users(conn, world, patch, kind, id)? };
    let references = references(conn, world, kind, &record)?;
    let gossip = match kind.layout {
        Layout::Gossip => Some(Box::new(load_gossip(conn, world, id, &mut record)?)),
        _ => None,
    };
    let scripts = match (kind.layout, record.rows(kind.table).first()) {
        (Layout::Spells, Some(row)) => {
            let mut ids: Vec<u32> = (1..=SPELL_SLOTS)
                .map(|k| int(row, &format!("scriptId_{k}")))
                .filter(|&x| x > 0)
                .map(|x| x as u32)
                .collect();
            ids.sort_unstable();
            ids.dedup();
            script_steps(conn, world, "creature_spells_scripts", &ids)?
        }
        (Layout::AiEvents, _) => {
            let mut ids: Vec<u32> = Vec::new();
            for r in record.rows(kind.table) {
                for c in ["action1_script", "action2_script", "action3_script"] {
                    let x = int(r, c);
                    if x > 0 && !ids.contains(&(x as u32)) {
                        ids.push(x as u32);
                    }
                }
            }
            script_steps(conn, world, "creature_ai_scripts", &ids)?
        }
        _ => HashMap::new(),
    };
    let ai = match kind.layout {
        Layout::AiEvents => Some(Box::new(load_ai(conn, world, id, &record)?)),
        _ => None,
    };
    Ok(ListRecord {
        kind,
        id,
        record,
        users,
        references,
        gossip,
        scripts,
        ai,
    })
}

/// AI events' conditions and free event ids.
pub(super) fn load_ai(
    conn: &mut Conn,
    world: &str,
    creature: u32,
    rec: &Record,
) -> Result<AiInfo, HistoryError> {
    let conds: Vec<u32> = {
        let mut v: Vec<u32> = rec
            .rows(AI_EVENTS.table)
            .iter()
            .map(|r| int(r, "condition_id"))
            .filter(|&x| x > 0)
            .map(|x| x as u32)
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let mut info = AiInfo {
        conditions: condition_texts(conn, world, &conds)?,
        free_ids: Vec::new(),
    };
    let base = u64::from(creature) * 100;
    let mut taken: Vec<u32> = Vec::new();
    if base + 99 <= u64::from(u32::MAX) && crate::records::sql::has_column(conn, world, AI_EVENTS.table, "id")? {
        taken = conn.exec(
            format!("SELECT `id` FROM {}.{} WHERE `id` BETWEEN ? AND ?", q(world), q(AI_EVENTS.table)),
            (base + 1, base + 99),
        )?;
    }
    if base + 99 <= u64::from(u32::MAX) {
        info.free_ids.extend(
            (base + 1..=base + 99)
                .map(|x| x as u32)
                .filter(|x| !taken.contains(x))
                .take(FREE_EVENT_IDS),
        );
    }
    let next = crate::records::sql::next_id(conn, world, AI_EVENTS.table, "id")?;
    let more = FREE_EVENT_IDS.saturating_sub(info.free_ids.len()) as u32;
    info.free_ids.extend(next..next.saturating_add(more));
    Ok(info)
}

/// What conditions `ids` check: id → "Quest rewarded (8): 123".
pub(super) fn condition_texts(
    conn: &mut Conn,
    world: &str,
    ids: &[u32],
) -> Result<HashMap<u32, String>, HistoryError> {
    let mut out = HashMap::new();
    if ids.is_empty() || !crate::records::sql::has_column(conn, world, "conditions", "type")? {
        return Ok(out);
    }
    let rows: Vec<(u32, i64, i64, i64, i64, i64)> = conn.exec(
        format!(
            "SELECT `condition_entry`, `type`, `value1`, `value2`, `value3`, `value4` FROM \
             {}.`conditions` WHERE `condition_entry` IN ({})",
            q(world),
            vec!["?"; ids.len()].join(", ")
        ),
        ids.iter().map(|i| Value::from(*i)).collect::<Vec<_>>(),
    )?;
    for (c, t, a, b, x, y) in rows {
        let mut v = vec![a, b, x, y];
        while v.last() == Some(&0) {
            v.pop();
        }
        let v: Vec<String> = v.iter().map(i64::to_string).collect();
        out.insert(c, format!("{} ({t}): {}", condition_name(t), v.join(", ")));
    }
    Ok(out)
}

/// Script `ids`' steps in `table` (`gossip_scripts`, `creature_spells_scripts`), read only:
/// id → "delay · command · comment" lines. A table this world lacks gives none.
pub(crate) fn script_steps(
    conn: &mut Conn,
    world: &str,
    table: &str,
    ids: &[u32],
) -> Result<HashMap<u32, Vec<String>>, HistoryError> {
    let mut out: HashMap<u32, Vec<String>> = HashMap::new();
    if ids.is_empty() || !crate::records::sql::has_column(conn, world, table, "id")? {
        return Ok(out);
    }
    let rows: Vec<(u32, u32, i64, String)> = conn.exec(
        format!(
            "SELECT `id`, `delay`, `command`, `comments` FROM {}.`{table}` WHERE `id` IN ({}) \
             ORDER BY `id`, `delay`",
            q(world),
            vec!["?"; ids.len()].join(", ")
        ),
        ids.iter().map(|i| Value::from(*i)).collect::<Vec<_>>(),
    )?;
    for (s, delay, command, comment) in rows {
        out.entry(s)
            .or_default()
            .push(format!("{delay}s · command {command} · {comment}"));
    }
    Ok(out)
}

/// Rows of `table` whose `column` is one of `ids` into `rec`, with the table's new-row template
/// and ranges (even with no ids). A table this world lacks is skipped.
pub(super) fn load_in(
    conn: &mut Conn,
    world: &str,
    rec: &mut Record,
    table: &str,
    column: &str,
    ids: &[u32],
) -> Result<(), HistoryError> {
    // The template and ranges: no row has this id.
    let part = record::load(conn, world, &[(table, column, Value::from(u32::MAX))])?;
    if !part.defaults.contains_key(table) {
        return Ok(());
    }
    rec.defaults.extend(part.defaults);
    rec.limits.extend(part.limits);
    let rows = rec.rows_mut(table);
    if ids.is_empty() {
        return Ok(());
    }
    let list = vec!["?"; ids.len()].join(", ");
    rows.extend(crate::changes::history::read_rows(
        conn,
        &format!("SELECT * FROM {}.{} WHERE {} IN ({list})", q(world), q(table), q(column)),
        ids.iter().map(|i| Value::from(*i)).collect(),
    )?);
    Ok(())
}

/// The `broadcast_text` ids a gossip record's texts and options show.
pub fn broadcast_ids(rec: &Record) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    let mut add = |b: i64| {
        if b > 0 && !out.contains(&(b as u32)) {
            out.push(b as u32);
        }
    };
    for r in rec.rows(NPC_TEXT) {
        for k in 0..8 {
            add(record::int(r, &format!("BroadcastTextID{k}")));
        }
    }
    for r in rec.rows(OPTIONS) {
        add(record::int(r, "option_broadcast_text"));
        add(record::int(r, "box_broadcast_text"));
    }
    out
}

/// A gossip menu's other parts (options, their translations, the texts and their translations)
/// and what the editor shows about them.
pub(super) fn load_gossip(
    conn: &mut Conn,
    world: &str,
    id: u32,
    rec: &mut Record,
) -> Result<GossipInfo, HistoryError> {
    let none: &[u32] = &[];
    let menu: &[u32] = if id == 0 { none } else { &[id] };
    load_in(conn, world, rec, OPTIONS, "menu_id", menu)?;
    load_in(conn, world, rec, OPTION_LOCALES, "menu_id", menu)?;
    rec.rows_mut(OPTIONS).sort_by_key(|r| record::int(r, "id"));
    let texts: Vec<u32> = rec
        .rows(GOSSIP.table)
        .iter()
        .map(|r| record::int(r, "text_id").max(0) as u32)
        .filter(|t| *t != 0)
        .collect();
    load_in(conn, world, rec, NPC_TEXT, "ID", &texts)?;
    let broadcasts = broadcast_ids(rec);
    load_in(conn, world, rec, BROADCAST, "entry", &broadcasts)?;
    load_in(conn, world, rec, BROADCAST_LOCALES, "entry", &broadcasts)?;

    let mut info = GossipInfo {
        next_text: crate::records::sql::next_id(conn, world, NPC_TEXT, "ID")?,
        next_broadcast: crate::records::sql::next_id(conn, world, BROADCAST, "entry")?,
        ..Default::default()
    };
    let qs = |ids: &[u32]| vec!["?"; ids.len()].join(", ");
    let vals = |ids: &[u32]| ids.iter().map(|i| Value::from(*i)).collect::<Vec<_>>();
    // Other menus showing its texts.
    if !texts.is_empty() {
        let mut params = vals(&texts);
        params.push(Value::from(id));
        let rows: Vec<(u32, u32)> = conn.exec(
            format!(
                "SELECT `text_id`, `entry` FROM {}.`gossip_menu` WHERE `text_id` IN ({})                  AND `entry` <> ? ORDER BY `entry`",
                q(world),
                qs(&texts)
            ),
            params,
        )?;
        for (t, e) in rows {
            let v = info.text_others.entry(t).or_default();
            if !v.contains(&e) {
                v.push(e);
            }
        }
    }
    // Where else its broadcast texts are used.
    if !broadcasts.is_empty() {
        let b = qs(&broadcasts);
        let mut count = |found: Vec<i64>| {
            for x in found {
                if x > 0 && broadcasts.contains(&(x as u32)) {
                    *info.broadcast_others.entry(x as u32).or_default() += 1;
                }
            }
        };
        // Other npc_text rows.
        let slots: Vec<String> = (0..8).map(|k| format!("`BroadcastTextID{k}`")).collect();
        let any = slots.iter().map(|c| format!("{c} IN ({b})")).collect::<Vec<_>>().join(" OR ");
        let mut params: Vec<Value> = Vec::new();
        for _ in 0..8 {
            params.extend(vals(&broadcasts));
        }
        let mut not_mine = String::new();
        if !texts.is_empty() {
            not_mine = format!(" AND `ID` NOT IN ({})", qs(&texts));
            params.extend(vals(&texts));
        }
        let rows: Vec<mysql::Row> = conn.exec(
            format!(
                "SELECT {} FROM {}.`npc_text` WHERE ({any}){not_mine}",
                slots.join(", "),
                q(world)
            ),
            params,
        )?;
        for r in rows {
            count((0..8).filter_map(|k| r.get::<i64, _>(k)).collect());
        }
        // Other menus' options.
        let mut params = vals(&broadcasts);
        params.extend(vals(&broadcasts));
        params.push(Value::from(id));
        let rows: Vec<(i64, i64)> = conn.exec(
            format!(
                "SELECT `option_broadcast_text`, `box_broadcast_text` FROM {}.`gossip_menu_option`                  WHERE (`option_broadcast_text` IN ({b}) OR `box_broadcast_text` IN ({b}))                  AND `menu_id` <> ?",
                q(world)
            ),
            params,
        )?;
        for (o, x) in rows {
            count(vec![o, x]);
        }
        // Scripts' talk steps (command 0).
        let tables: Vec<String> = conn.exec(
            "SELECT `TABLE_NAME` FROM information_schema.`COLUMNS` WHERE `TABLE_SCHEMA` = ?              AND `COLUMN_NAME` = 'dataint4'",
            (world,),
        )?;
        for t in tables {
            let mut params = Vec::new();
            for _ in 0..4 {
                params.extend(vals(&broadcasts));
            }
            let rows: Vec<(i64, i64, i64, i64)> = conn.exec(
                format!(
                    "SELECT `dataint`, `dataint2`, `dataint3`, `dataint4` FROM {}.{} WHERE                      `command` = 0 AND (`dataint` IN ({b}) OR `dataint2` IN ({b}) OR                      `dataint3` IN ({b}) OR `dataint4` IN ({b}))",
                    q(world),
                    q(&t)
                ),
                params,
            )?;
            for (a, b2, c, d) in rows {
                count(vec![a, b2, c, d]);
            }
        }
    }
    // Conditions, scripts and map points named.
    let mut conds: Vec<u32> = Vec::new();
    let mut scripts: Vec<u32> = Vec::new();
    let mut pois: Vec<u32> = Vec::new();
    let push = |v: &mut Vec<u32>, x: i64| {
        if x > 0 && !v.contains(&(x as u32)) {
            v.push(x as u32);
        }
    };
    for r in rec.rows(GOSSIP.table) {
        push(&mut conds, record::int(r, "condition_id"));
        push(&mut scripts, record::int(r, "script_id"));
    }
    for r in rec.rows(OPTIONS) {
        push(&mut conds, record::int(r, "condition_id"));
        push(&mut scripts, record::int(r, "action_script_id"));
        push(&mut pois, record::int(r, "action_poi_id"));
    }
    info.conditions = condition_texts(conn, world, &conds)?;
    info.scripts = script_steps(conn, world, "gossip_scripts", &scripts)?;
    if !pois.is_empty() && crate::records::sql::has_column(conn, world, "points_of_interest", "entry")? {
        let rows: Vec<(u32, String)> = conn.exec(
            format!(
                "SELECT `entry`, `icon_name` FROM {}.`points_of_interest` WHERE `entry` IN ({})",
                q(world),
                qs(&pois)
            ),
            vals(&pois),
        )?;
        info.poi.extend(rows);
    }
    Ok(info)
}

/// A condition type's name (VMaNGOS `ConditionType`).
pub fn condition_name(t: i64) -> &'static str {
    const NAMES: &[&str] = &[
        "None", "Aura", "Item", "Item equipped", "Area", "Reputation at least", "Team", "Skill",
        "Quest rewarded", "Quest taken", "AD commission aura", "Saved variable",
        "Active game event", "Can't path to victim", "Race and class", "Level", "Source entry",
        "Spell", "Instance script", "Quest available", "Nearby creature", "Nearby gameobject",
        "Quest none", "Item (with bank)", "WoW patch", "Escort", "Active holiday", "Gender",
        "Is player", "Skill below", "Reputation at most", "Has flag", "Last waypoint", "Map",
        "Instance data", "Map event data", "Map event active", "Line of sight",
        "Distance to target", "Is moving", "Has pet", "Health percent", "Mana percent",
        "In combat", "Reaction", "In group", "Is alive", "Map event targets",
        "Object is spawned", "Object loot state", "Object fits condition", "PvP rank",
        "DB guid", "Local time", "Distance to position", "Object GO state", "Nearby player",
        "Creature group member", "Creature group dead", "Area explored",
    ];
    match t {
        -3 => "Not",
        -2 => "Or",
        -1 => "And",
        t => NAMES.get(t as usize).copied().unwrap_or("Condition"),
    }
}
