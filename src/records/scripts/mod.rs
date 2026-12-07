//! Scripts: VMaNGOS' step lists (`*_scripts` tables), run by AI events, quests, gossip, spell
//! lists, objects, waypoints, spells and other scripts. A script is the rows of one table that
//! share an `id`, run in order of `delay` (seconds) then `priority`. The tables have no key, so
//! a step is its values ([`crate::records::record::diff_keyless`] saves them).
//!
//! - [`ScriptTable`] / [`TABLES`]: each table, what runs its scripts ([`ScriptTable::refs`]),
//!   and whether its steps can wait (`creature_ai_scripts` can't);
//! - [`Key`]: a script as one number, for the Scripts editor's list;
//! - [`load`] a script (its steps, the words its Say steps show, who runs it), [`index`] every
//!   script of a table, [`free_id`] an id for a new one, [`save_items`];
//! - [`commands`]: what each step can do, for the page.

pub mod commands;

use std::collections::HashMap;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::changes::history::{q, History, HistoryError, Item};
use crate::records::broadcast;
use crate::records::record::{self, Record};

/// One script table.
pub struct ScriptTable {
    pub table: &'static str,
    /// "Quest start script".
    pub title: &'static str,
    /// What runs its scripts, in a sentence (the ? beside a script box).
    pub help: &'static str,
    /// Whether its steps can wait (a delay in seconds). AI events' scripts run at once.
    pub delays: bool,
    /// What runs each script: SQL giving `(script id, kind, id, text)` rows, `{w}` = the world
    /// database. `kind` is what the page can open: "creature", "quest", "object", or a plain
    /// word it only shows.
    refs: &'static str,
}

impl ScriptTable {
    /// [`Self::refs`] for `world`.
    fn refs_sql(&self, world: &str) -> String {
        self.refs.replace("{w}", &q(world))
    }
}

/// The steps that start a generic script, wherever they are (`{t}` = a script table).
const GENERIC_REFS: &str = "SELECT x.sid, 'script', x.id, CONCAT('{title} ', x.id) FROM (\
     SELECT `dataint2` sid, `id` FROM {w}.{t} WHERE `command` = 10 \
     UNION ALL SELECT `datalong` sid, `id` FROM {w}.{t} WHERE `command` IN (39, 68, 90, 92) \
     UNION ALL SELECT `datalong2` sid, `id` FROM {w}.{t} WHERE `command` IN (39, 90) \
     UNION ALL SELECT `datalong3` sid, `id` FROM {w}.{t} WHERE `command` IN (39, 90) \
     UNION ALL SELECT `datalong4` sid, `id` FROM {w}.{t} WHERE `command` IN (39, 90) \
     UNION ALL SELECT `dataint2` sid, `id` FROM {w}.{t} WHERE `command` IN (61, 63, 69) \
     UNION ALL SELECT `dataint4` sid, `id` FROM {w}.{t} WHERE `command` IN (61, 63, 69)) x WHERE x.sid > 0";

/// Every script table VMaNGOS reads (`ScriptMgr::LoadScripts`).
pub static TABLES: [ScriptTable; 11] = [
    ScriptTable {
        table: "creature_ai_scripts",
        title: "AI event script",
        help: "What an AI event does (creature_ai_scripts): its steps, all at once, in order.",
        delays: false,
        refs: "SELECT e.sid, 'creature', e.creature_id, CONCAT('Event ', e.id, ' of ', COALESCE(t.name, '?'), ' (', e.creature_id, ')') FROM (\
               SELECT `id`, `creature_id`, `action1_script` sid FROM {w}.`creature_ai_events` \
               UNION ALL SELECT `id`, `creature_id`, `action2_script` FROM {w}.`creature_ai_events` \
               UNION ALL SELECT `id`, `creature_id`, `action3_script` FROM {w}.`creature_ai_events`) e \
               LEFT JOIN (SELECT `entry`, MAX(`name`) name FROM {w}.`creature_template` GROUP BY `entry`) t ON t.entry = e.creature_id WHERE e.sid > 0",
    },
    ScriptTable {
        table: "quest_start_scripts",
        title: "Quest start script",
        help: "What happens when a quest is taken (quest_start_scripts).",
        delays: true,
        refs: "SELECT `StartScript`, 'quest', `entry`, CONCAT('Quest ', MAX(`Title`), ' (', `entry`, ')') FROM {w}.`quest_template` WHERE `StartScript` > 0 GROUP BY `entry`, `StartScript`",
    },
    ScriptTable {
        table: "quest_end_scripts",
        title: "Quest end script",
        help: "What happens when a quest is turned in (quest_end_scripts).",
        delays: true,
        refs: "SELECT `CompleteScript`, 'quest', `entry`, CONCAT('Quest ', MAX(`Title`), ' (', `entry`, ')') FROM {w}.`quest_template` WHERE `CompleteScript` > 0 GROUP BY `entry`, `CompleteScript`",
    },
    ScriptTable {
        table: "gossip_scripts",
        title: "Gossip script",
        help: "What happens when a gossip menu shows, or an option of it is picked (gossip_scripts).",
        delays: true,
        refs: "SELECT `script_id`, 'menu', `entry`, CONCAT('Gossip menu ', `entry`, ' (greeting)') FROM {w}.`gossip_menu` WHERE `script_id` > 0 \
               UNION ALL SELECT `action_script_id`, 'menu', `menu_id`, CONCAT('Gossip menu ', `menu_id`, ', option ', `id`) FROM {w}.`gossip_menu_option` WHERE `action_script_id` > 0",
    },
    ScriptTable {
        table: "creature_spells_scripts",
        title: "Spell list script",
        help: "What happens when a spell of a creature's spell list is cast (creature_spells_scripts).",
        delays: true,
        refs: "SELECT s.sid, 'spell_list', s.entry, CONCAT('Spell list ', s.entry, ' (', s.name, ')') FROM (\
               SELECT `entry`, `name`, `scriptId_1` sid FROM {w}.`creature_spells` UNION ALL SELECT `entry`, `name`, `scriptId_2` FROM {w}.`creature_spells` \
               UNION ALL SELECT `entry`, `name`, `scriptId_3` FROM {w}.`creature_spells` UNION ALL SELECT `entry`, `name`, `scriptId_4` FROM {w}.`creature_spells` \
               UNION ALL SELECT `entry`, `name`, `scriptId_5` FROM {w}.`creature_spells` UNION ALL SELECT `entry`, `name`, `scriptId_6` FROM {w}.`creature_spells` \
               UNION ALL SELECT `entry`, `name`, `scriptId_7` FROM {w}.`creature_spells` UNION ALL SELECT `entry`, `name`, `scriptId_8` FROM {w}.`creature_spells`) s WHERE s.sid > 0",
    },
    ScriptTable {
        table: "event_scripts",
        title: "Event script",
        help: "What happens when an event is sent: by an object (used, looted, a transport's stop…) or by a spell (event_scripts).",
        delays: true,
        // Objects' event settings are added from their types ([`event_object_refs`]).
        refs: "SELECT s.sid, 'spell', s.entry, CONCAT('Spell ', MAX(s.name), ' (', s.entry, ')') FROM (\
               SELECT `entry`, `name`, `effectMiscValue1` sid FROM {w}.`spell_template` WHERE `effect1` = 61 \
               UNION ALL SELECT `entry`, `name`, `effectMiscValue2` FROM {w}.`spell_template` WHERE `effect2` = 61 \
               UNION ALL SELECT `entry`, `name`, `effectMiscValue3` FROM {w}.`spell_template` WHERE `effect3` = 61) s WHERE s.sid > 0 GROUP BY s.entry, s.sid",
    },
    ScriptTable {
        table: "generic_scripts",
        title: "Generic script",
        help: "A script other scripts start (generic_scripts): \"Start a script\", a summoned creature's script, map events.",
        delays: true,
        // Other scripts' steps (every table: [`generic_refs`]).
        refs: "",
    },
    ScriptTable {
        table: "creature_movement_scripts",
        title: "Waypoint script",
        help: "What a creature does on reaching a waypoint (creature_movement_scripts).",
        delays: true,
        refs: "SELECT `script_id`, 'spawn', `id`, CONCAT('Point ', `point`, ' of creature spawn ', `id`) FROM {w}.`creature_movement` WHERE `script_id` > 0 \
               UNION ALL SELECT `script_id`, 'creature', `entry`, CONCAT('Point ', `point`, ' of creature ', `entry`) FROM {w}.`creature_movement_template` WHERE `script_id` > 0 \
               UNION ALL SELECT `script_id`, 'path', `id`, CONCAT('Point ', `point`, ' of special path ', `id`) FROM {w}.`creature_movement_special` WHERE `script_id` > 0",
    },
    ScriptTable {
        table: "spell_scripts",
        title: "Spell script",
        help: "What a spell with a \"script effect\" does (spell_scripts; the script's id is the spell's).",
        delays: true,
        refs: "SELECT `entry`, 'spell', `entry`, CONCAT('Spell ', MAX(`name`), ' (', `entry`, ')') FROM {w}.`spell_template` WHERE 77 IN (`effect1`, `effect2`, `effect3`) GROUP BY `entry`",
    },
    ScriptTable {
        table: "areatrigger_scripts",
        title: "Area trigger script",
        help: "What happens when a player walks into an area trigger (areatrigger_scripts).",
        delays: true,
        refs: "SELECT `script_id`, 'areatrigger', `id`, CONCAT('Area trigger ', `name`, ' (', `id`, ')') FROM {w}.`areatrigger_template` WHERE `script_id` > 0",
    },
    ScriptTable {
        table: "gameobject_scripts",
        title: "Object spawn script",
        help: "What happens when one object spawn is used (gameobject_scripts; the script's id is the spawn's guid).",
        delays: true,
        refs: "SELECT g.`guid`, 'object', g.`id`, CONCAT(COALESCE(t.name, '?'), ', spawn ', g.`guid`) FROM {w}.`gameobject` g \
               LEFT JOIN (SELECT `entry`, MAX(`name`) name FROM {w}.`gameobject_template` GROUP BY `entry`) t ON t.entry = g.`id` \
               WHERE g.`guid` IN (SELECT `id` FROM {w}.`gameobject_scripts`)",
    },
];

/// The table called `name`.
pub fn table(name: &str) -> Option<&'static ScriptTable> {
    TABLES.iter().find(|t| t.table == name)
}

/// The script tables this world database has.
pub fn present_tables(conn: &mut Conn, world: &str) -> Result<Vec<&'static str>, HistoryError> {
    let have: Vec<String> = conn.exec(
        "SELECT `TABLE_NAME` FROM information_schema.`TABLES` WHERE `TABLE_SCHEMA` = ?",
        (world,),
    )?;
    Ok(TABLES.iter().map(|t| t.table).filter(|t| have.iter().any(|h| h == t)).collect())
}

/// A script as one number (the Scripts editor's records): its table's place in [`TABLES`]
/// (from 1) × 100,000,000 + its id. Script ids stay far below that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub table: &'static ScriptTable,
    pub id: u32,
}

const KEY_STEP: u32 = 100_000_000;

impl Key {
    pub fn pack(&self) -> u32 {
        let at = TABLES.iter().position(|t| t.table == self.table.table).unwrap_or(0) as u32;
        (at + 1) * KEY_STEP + self.id
    }

    pub fn unpack(key: u32) -> Option<Key> {
        let at = (key / KEY_STEP).checked_sub(1)? as usize;
        Some(Key { table: TABLES.get(at)?, id: key % KEY_STEP })
    }
}

impl PartialEq for ScriptTable {
    fn eq(&self, other: &Self) -> bool {
        self.table == other.table
    }
}
impl Eq for ScriptTable {}
impl std::fmt::Debug for ScriptTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.table)
    }
}

/// Something that runs a script: what kind of thing (the page opens "creature", "quest" and
/// "object"), its id, and a line naming it.
#[derive(Clone, Debug)]
pub struct User {
    pub kind: String,
    pub id: u32,
    pub text: String,
}

/// A script as read.
pub struct ScriptRecord {
    pub key: Key,
    /// Its steps (in order), and the broadcast texts its Say steps show with their
    /// translations.
    pub record: Record,
    pub users: Vec<User>,
    /// How many places outside this script show each of its texts.
    pub texts_elsewhere: HashMap<u32, u32>,
    /// The id a new broadcast text gets.
    pub next_broadcast: u32,
}

/// One script of a table: its id, how many steps, who runs it, its first step's note.
#[derive(Clone, Debug)]
pub struct Summary {
    pub table: &'static ScriptTable,
    pub id: u32,
    pub steps: u32,
    pub users: Vec<User>,
    pub comment: String,
}

/// What runs scripts of `t`: (script id, user), every one.
fn all_refs(conn: &mut Conn, world: &str, t: &ScriptTable) -> Result<Vec<(u32, User)>, HistoryError> {
    let mut sql: Vec<String> = Vec::new();
    if !t.refs.is_empty() {
        sql.push(t.refs_sql(world));
    }
    if t.table == "event_scripts" {
        sql.extend(event_object_refs(world));
    }
    if t.table == "generic_scripts" {
        for other in present_tables(conn, world)? {
            let title = table(other).map_or(other, |x| x.title);
            sql.push(GENERIC_REFS.replace("{w}", &q(world)).replace("{t}", &q(other)).replace("{title}", title));
        }
    }
    let mut out = Vec::new();
    for s in sql {
        let rows: Vec<(i64, String, i64, Option<String>)> = conn.query(s)?;
        out.extend(rows.into_iter().filter(|r| r.0 > 0).map(|(sid, kind, id, text)| {
            (sid as u32, User { kind, id: id.max(0) as u32, text: text.unwrap_or_default() })
        }));
    }
    Ok(out)
}

/// The objects whose type settings name an event: one query per type with event settings.
fn event_object_refs(world: &str) -> Vec<String> {
    use crate::records::gameobjects::types::{self, K};
    (0..=40)
        .filter_map(|ty| {
            let cols: Vec<String> = types::fields(ty).iter().filter(|f| f.kind == K::Event).map(|f| format!("`data{}`", f.data)).collect();
            if cols.is_empty() {
                return None;
            }
            Some(
                cols.iter()
                    .map(|c| {
                        format!(
                            "SELECT {c}, 'object', `entry`, CONCAT(MAX(`name`), ' (', `entry`, ')') FROM {w}.`gameobject_template` \
                             WHERE `type` = {ty} AND {c} > 0 GROUP BY `entry`, {c}",
                            w = q(world)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" UNION ALL "),
            )
        })
        .collect()
}

/// Who runs script `id` of `t`.
pub fn users(conn: &mut Conn, world: &str, t: &ScriptTable, id: u32) -> Result<Vec<User>, HistoryError> {
    Ok(all_refs(conn, world, t)?.into_iter().filter(|(sid, _)| *sid == id).map(|(_, u)| u).collect())
}

/// Every script of `t`.
pub fn index(conn: &mut Conn, world: &str, t: &'static ScriptTable) -> Result<Vec<Summary>, HistoryError> {
    let rows: Vec<(u32, u32, Option<String>)> =
        conn.query(format!("SELECT `id`, COUNT(*), MIN(`comments`) FROM {}.{} GROUP BY `id` ORDER BY `id`", q(world), q(t.table)))?;
    let mut users: HashMap<u32, Vec<User>> = HashMap::new();
    for (sid, u) in all_refs(conn, world, t)? {
        users.entry(sid).or_default().push(u);
    }
    Ok(rows
        .into_iter()
        .map(|(id, steps, comment)| Summary { table: t, id, steps, users: users.remove(&id).unwrap_or_default(), comment: comment.unwrap_or_default() })
        .collect())
}

/// Every script of every table this world has (the Scripts editor's list).
pub fn catalog(conn: &mut Conn, world: &str) -> Result<Vec<Summary>, HistoryError> {
    let mut out = Vec::new();
    for name in present_tables(conn, world)? {
        if let Some(t) = table(name) {
            out.extend(index(conn, world, t)?);
        }
    }
    Ok(out)
}

/// The broadcast texts a script's Say steps show.
fn say_texts(rows: &[crate::changes::history::Row]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for r in rows.iter().filter(|r| record::int(r, "command") == 0) {
        for c in broadcast::SAY_COLUMNS {
            let b = record::int(r, c);
            if b > 0 && !out.contains(&(b as u32)) {
                out.push(b as u32);
            }
        }
    }
    out
}

/// Read script `key` (id 0 or one with no steps: an empty script to fill).
pub fn load(conn: &mut Conn, world: &str, key: Key) -> Result<ScriptRecord, HistoryError> {
    let t = key.table;
    let mut rec = record::load(conn, world, &[(t.table, "id", Value::from(key.id))])?;
    rec.rows_mut(t.table).sort_by_key(|r| (record::int(r, "delay"), record::int(r, "priority")));
    let texts = say_texts(rec.rows(t.table));
    for part in [broadcast::TABLE, broadcast::LOCALES] {
        let more = record::load(conn, world, &[(part, "entry", Value::from(0u32))])?;
        rec.defaults.extend(more.defaults);
        rec.limits.extend(more.limits);
        for b in &texts {
            let rows = record::load(conn, world, &[(part, "entry", Value::from(*b))])?;
            rec.rows_mut(part).extend(rows.rows(part).iter().cloned());
        }
    }
    let users = if key.id == 0 { Vec::new() } else { users(conn, world, t, key.id)? };
    Ok(ScriptRecord {
        key,
        texts_elsewhere: broadcast::elsewhere(conn, world, &rec, &texts)?,
        next_broadcast: broadcast::next_id(conn, world)?,
        record: rec,
        users,
    })
}

/// An id for a new script of `t`: `prefer` when no script has it and it isn't in `taken` (ids
/// already handed out for this save), else one past the highest.
pub fn free_id(conn: &mut Conn, world: &str, t: &ScriptTable, prefer: u32, taken: &[u32]) -> Result<u32, HistoryError> {
    if prefer > 0 && !taken.contains(&prefer) && !crate::records::sql::has_row(conn, world, t.table, "id", prefer)? {
        return Ok(prefer);
    }
    let mut id = crate::records::sql::next_id(conn, world, t.table, "id")?;
    while taken.contains(&id) {
        id += 1;
    }
    Ok(id)
}

/// A script edited beside a record (or in the Scripts editor), saved in its change: its rows
/// as read and as edited (the page sends both, typed).
#[derive(Clone, Debug)]
pub struct ScriptSave {
    pub table: &'static ScriptTable,
    pub id: u32,
    pub before: Record,
    pub after: Record,
}

/// The items that save `after` over `before` (steps without a key: as many copies of each
/// as asked for; the words of its Say steps updated, added or dropped).
pub fn save_items(h: &mut History, conn: &mut Conn, s: &ScriptSave) -> Result<Vec<Item>, HistoryError> {
    for r in s.after.rows(s.table.table) {
        if record::int(r, "id") != s.id as i64 {
            return Err(HistoryError::Other(format!("a step of {} {} names another script", s.table.title, s.id)));
        }
    }
    record::diff_record(h, conn, &s.before, &s.after)
}

/// The items of every script saved beside a record, in one change.
pub fn saves_items(h: &mut History, conn: &mut Conn, saves: &[ScriptSave]) -> Result<Vec<Item>, HistoryError> {
    let mut items = Vec::new();
    for s in saves {
        items.extend(save_items(h, conn, s)?);
    }
    Ok(items)
}

/// What deleting script `key` would do: its steps go; while anything runs it, it can't.
pub fn plan_delete(conn: &mut Conn, world: &str, key: Key) -> Result<crate::records::delete::DeletePlan, HistoryError> {
    let read = load(conn, world, key)?;
    let steps = read.record.rows(key.table.table).len();
    Ok(crate::records::delete::DeletePlan {
        entry: key.id,
        name: key.table.title.to_string(),
        blockers: read.users.iter().map(|u| format!("{} runs it.", u.text)).collect(),
        always: vec![format!("its {steps} step{}", if steps == 1 { "" } else { "s" })],
        ..Default::default()
    })
}

/// The items that delete script `key` (its steps; the words its Say steps show stay).
pub fn delete_items(h: &mut History, conn: &mut Conn, world: &str, key: Key) -> Result<Vec<Item>, HistoryError> {
    let read = load(conn, world, key)?;
    let mut gone = read.record.clone();
    gone.rows_mut(key.table.table).clear();
    record::diff_record(h, conn, &read.record, &gone)
}

/// A new generic script with one step (`command`), as one change.
pub fn new_generic(conn: &mut Conn, world: &str, h: &mut History, command: u32, comment: &str) -> Result<(u32, Vec<Item>), HistoryError> {
    let t = table("generic_scripts").expect("listed");
    let id = free_id(conn, world, t, 0, &[])?;
    let mut row = crate::records::sql::default_row(conn, world, t.table)?;
    record::set_int(&mut row, "id", id as i64);
    record::set_int(&mut row, "command", command as i64);
    record::set_text(&mut row, "comments", comment);
    let before = Record::default();
    let mut after = Record::default();
    after.rows_mut(t.table).push(row);
    Ok((id, record::diff_record(h, conn, &before, &after)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_unique_and_keys_round_trip() {
        for (i, t) in TABLES.iter().enumerate() {
            assert!(TABLES.iter().skip(i + 1).all(|o| o.table != t.table), "{} twice", t.table);
            assert!(t.table.ends_with("_scripts"));
            let k = Key { table: t, id: 13_491_002 };
            assert_eq!(Key::unpack(k.pack()), Some(k));
        }
        assert!(u32::MAX / KEY_STEP > TABLES.len() as u32);
        assert_eq!(Key::unpack(5), None);
    }

    #[test]
    fn say_steps_name_their_texts() {
        let step = |command: i64, a: i64, b: i64| -> crate::changes::history::Row {
            vec![("command".into(), Value::Int(command)), ("dataint".into(), Value::Int(a)), ("dataint2".into(), Value::Int(b))]
        };
        assert_eq!(say_texts(&[step(0, 7, 0), step(15, 9, 0), step(0, 7, 8)]), vec![7, 8]);
    }
}
