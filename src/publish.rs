//! Publish: sending the sandbox's changes to the real server, and per-record SQL files.
//!
//! **What's pending.** Every row the history ever touched is compared between the sandbox and the
//! real world database; where they differ, publishing would change the real row. That folds a
//! change and its later changes into one, and makes an undo after a publish show up as pending
//! again. Rows are grouped into records: a spawn and every row hanging off its guid (as a spawn
//! delete takes them, [`crate::edits`]); any other table's row is a record of its own.
//!
//! **Changed on the real server too.** forge knows what each real row was when it last saw it:
//! what the latest publish (or unpublish) wrote there (kept in `publish_seen` once that publish is
//! let go, [`crate::history::KEEP`]), else what the sandbox was cloned with (the row's first
//! "before" in the history, the base's for folded changes). A record whose real rows differ from that is flagged and
//! left out unless the user ticks it, which overwrites the real rows.
//!
//! **Writing.** A publish is an entry in Publish's own history ([`History::for_publish`]): the
//! real rows before and after, and the SQL files' versions, recorded *before* anything is
//! written, then the writes, so a crash is finished on the next connect, and Unpublish puts
//! everything back (refused, naming the reason, when the real rows changed since). Only the real
//! world database is written, by this code alone; the sandbox history can't write it.
//!
//! **SQL files.** Each published record gets `<sql folder>/<group>/<id>-<name>.sql`: its state,
//! re-runnable: delete the record's rows, then insert them as they are now (a deleted record's
//! file only deletes). Running the folder on a rebuilt world database puts the custom content
//! back.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy_egui::egui;
use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::copy::copy_icon;
use crate::db::{Db, SpawnKind};
use crate::history::{
    json_to_cell, q, read_rows, row_from_json, same_row, History, HistoryError, Item, Row,
};
use crate::store::Store;

/// One record waiting to be published, for the window.
#[derive(Clone, Debug)]
pub struct PendingRecord {
    /// Stable id: `creature/6462`, `npc_vendor/…`.
    pub key: String,
    /// "Delete creature Master Gadrin (guid 6462)".
    pub label: String,
    pub rows: usize,
    /// Set when the real rows changed since forge last saw them: what changed.
    pub conflict: Option<String>,
    /// The SQL file it gets, relative to the SQL folder.
    pub file: String,
}

/// The pending list, and whether forge may write the real world database.
#[derive(Clone, Debug, Default)]
pub struct PendingInfo {
    pub records: Vec<PendingRecord>,
    pub can_write: bool,
    pub real_db: String,
    /// Tables left out (no primary key: a row can't be told from its copies).
    pub skipped_tables: Vec<String>,
}

/// The grant Publish needs, for the window.
pub fn grant_sql(real_db: &str, user: &str) -> String {
    format!(
        "-- Run once as the MySQL root user.\nGRANT INSERT, UPDATE, DELETE ON `{real_db}`.* TO \
         '{user}'@'localhost';"
    )
}

// ---------------------------------------------------------------------------------------------
// Records.

/// The kinds of record whose rows live in several tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Group {
    Creature,
    GameObject,
    Quest,
    /// A creature template (by entry), not a spawn.
    CreatureTemplate,
    /// A gameobject template (by entry), not a spawn.
    GoTemplate,
    /// An item template (by entry).
    ItemTemplate,
    /// A list of rows by its id ([`crate::lists::KINDS`]): a creature's own vendor or
    /// trainer rows (by its entry), or a list templates name (loot, equipment, shared vendor
    /// and trainer lists).
    List(&'static str),
}

/// The lists Publish carries whole: (table, what one is called, whether its id is a creature's
/// entry, so it's named after the creature).
const LIST_GROUPS: &[(&str, &str, bool)] = &[
    ("creature_equip_template", "equipment set", false),
    ("creature_loot_template", "loot table", false),
    ("pickpocketing_loot_template", "pickpocket loot table", false),
    ("skinning_loot_template", "skinning loot table", false),
    ("reference_loot_template", "shared drop list", false),
    ("gameobject_loot_template", "object loot table", false),
    ("item_loot_template", "item contents", false),
    ("disenchant_loot_template", "disenchant table", false),
    ("npc_vendor_template", "shared vendor list", false),
    ("npc_trainer_template", "shared trainer list", false),
    ("gossip_menu", "gossip menu", false),
    ("npc_text", "gossip text", false),
    ("broadcast_text", "broadcast text", false),
    ("creature_spells", "spell list", false),
    ("creature_ai_events", "AI events", true),
    ("npc_vendor", "vendor list", true),
    ("npc_trainer", "trainer list", true),
];

fn list_group(table: &str) -> Option<&'static (&'static str, &'static str, bool)> {
    LIST_GROUPS.iter().find(|(t, _, _)| *t == table)
}

impl Group {
    fn name(self) -> &'static str {
        match self {
            Group::Creature => "creature",
            Group::GameObject => "gameobject",
            Group::Quest => "quest",
            Group::CreatureTemplate => "creature_template",
            Group::GoTemplate => "gameobject_template",
            Group::ItemTemplate => "item_template",
            Group::List(t) => t,
        }
    }

    /// What a template record is called in a label ("quest", "creature"); `None` for spawns.
    fn noun(self) -> Option<&'static str> {
        match self {
            Group::Quest => Some("quest"),
            Group::CreatureTemplate => Some("creature"),
            Group::GoTemplate => Some("gameobject"),
            Group::ItemTemplate => Some("item"),
            Group::List(t) => list_group(t).map(|(_, n, _)| *n),
            Group::Creature | Group::GameObject => None,
        }
    }

    /// A list named after its creature ("vendor list of Hogger (448)").
    fn of_creature(self) -> bool {
        matches!(self, Group::List(t) if list_group(t).is_some_and(|(_, _, by_entry)| *by_entry))
    }

    /// A template record's name: (table, column) of its main row.
    fn title(self) -> Option<(&'static str, &'static str)> {
        match self {
            Group::Quest => Some(("quest_template", "Title")),
            Group::CreatureTemplate => Some(("creature_template", "name")),
            Group::GoTemplate => Some(("gameobject_template", "name")),
            Group::ItemTemplate => Some(("item_template", "name")),
            g @ Group::List(_) if g.of_creature() => Some(("creature_template", "name")),
            Group::List(_) | Group::Creature | Group::GameObject => None,
        }
    }

    /// The table holding the record's own row.
    fn main_table(self) -> &'static str {
        match self {
            Group::Creature => "creature",
            Group::GameObject => "gameobject",
            Group::Quest => "quest_template",
            Group::CreatureTemplate => "creature_template",
            Group::GoTemplate => "gameobject_template",
            Group::ItemTemplate => "item_template",
            Group::List(t) => t,
        }
    }

    fn spawn(self) -> Option<SpawnKind> {
        match self {
            Group::Creature => Some(SpawnKind::Creature),
            Group::GameObject => Some(SpawnKind::GameObject),
            Group::Quest
            | Group::CreatureTemplate
            | Group::GoTemplate
            | Group::ItemTemplate
            | Group::List(_) => None,
        }
    }
}

/// The tables whose rows belong to a record, and the column holding the record's id: a spawn's
/// guid, a quest's entry. (A row that also names another spawn, a formation leader, still
/// belongs to its own.) A quest's script steps aren't here: those tables have no primary key.
const OWNED_TABLES: &[(Group, &str, &str)] = &[
    (Group::Creature, "creature", "guid"),
    (Group::Creature, "creature_addon", "guid"),
    (Group::Creature, "creature_movement", "id"),
    (Group::Creature, "creature_linking", "guid"),
    (Group::Creature, "creature_groups", "member_guid"),
    (Group::Creature, "creature_battleground", "guid"),
    (Group::Creature, "game_event_creature", "guid"),
    (Group::Creature, "game_event_creature_data", "guid"),
    (Group::Creature, "pool_creature", "guid"),
    (Group::GameObject, "gameobject", "guid"),
    (Group::GameObject, "gameobject_battleground", "guid"),
    (Group::GameObject, "gameobject_requirement", "guid"),
    (Group::GameObject, "game_event_gameobject", "guid"),
    (Group::GameObject, "pool_gameobject", "guid"),
    (Group::Quest, "quest_template", "entry"),
    (Group::Quest, "creature_questrelation", "quest"),
    (Group::Quest, "creature_involvedrelation", "quest"),
    (Group::Quest, "gameobject_questrelation", "quest"),
    (Group::Quest, "gameobject_involvedrelation", "quest"),
    (Group::Quest, "areatrigger_involvedrelation", "quest"),
    (Group::Quest, "game_event_quest", "quest"),
    (Group::Quest, "locales_quest", "entry"),
    (Group::CreatureTemplate, "creature_template", "entry"),
    (Group::CreatureTemplate, "locales_creature", "entry"),
    (Group::CreatureTemplate, "creature_onkill_reputation", "creature_id"),
    (Group::GoTemplate, "gameobject_template", "entry"),
    (Group::GoTemplate, "locales_gameobject", "entry"),
    (Group::ItemTemplate, "item_template", "entry"),
    (Group::ItemTemplate, "locales_item", "entry"),
    (Group::List("creature_equip_template"), "creature_equip_template", "entry"),
    (Group::List("creature_loot_template"), "creature_loot_template", "entry"),
    (Group::List("pickpocketing_loot_template"), "pickpocketing_loot_template", "entry"),
    (Group::List("skinning_loot_template"), "skinning_loot_template", "entry"),
    (Group::List("reference_loot_template"), "reference_loot_template", "entry"),
    (Group::List("gameobject_loot_template"), "gameobject_loot_template", "entry"),
    (Group::List("item_loot_template"), "item_loot_template", "entry"),
    (Group::List("disenchant_loot_template"), "disenchant_loot_template", "entry"),
    (Group::List("npc_vendor_template"), "npc_vendor_template", "entry"),
    (Group::List("npc_trainer_template"), "npc_trainer_template", "entry"),
    (Group::List("gossip_menu"), "gossip_menu", "entry"),
    (Group::List("gossip_menu"), "gossip_menu_option", "menu_id"),
    (Group::List("gossip_menu"), "locales_gossip_menu_option", "menu_id"),
    (Group::List("npc_text"), "npc_text", "ID"),
    (Group::List("broadcast_text"), "broadcast_text", "entry"),
    (Group::List("broadcast_text"), "locales_broadcast_text", "entry"),
    (Group::List("creature_spells"), "creature_spells", "entry"),
    (Group::List("creature_ai_events"), "creature_ai_events", "creature_id"),
    (Group::List("npc_vendor"), "npc_vendor", "entry"),
    (Group::List("npc_trainer"), "npc_trainer", "entry"),
];

/// Which record a row belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum RecordId {
    /// A spawn (by guid) or a quest (by entry) and its rows in [`OWNED_TABLES`].
    Owned(Group, u64),
    /// A table and its key values, rendered.
    Other(String, String),
    /// A client table file (`client/Data/patch-F.MPQ`, `server/data/5875/dbc/…`): the display
    /// editor's, copied whole to the real folder.
    File(String),
}

impl RecordId {
    fn group(&self) -> Option<Group> {
        match self {
            RecordId::Owned(g, _) => Some(*g),
            RecordId::Other(..) | RecordId::File(_) => None,
        }
    }

    fn key(&self) -> String {
        match self {
            RecordId::Owned(g, id) => format!("{}/{id}", g.name()),
            RecordId::Other(table, id) => format!("{table}/{id}"),
            RecordId::File(path) => format!("file/{path}"),
        }
    }
}

fn as_u64(v: &Value) -> Option<u64> {
    match v {
        Value::Int(i) if *i >= 0 => Some(*i as u64),
        Value::UInt(u) => Some(*u),
        Value::Bytes(b) => std::str::from_utf8(b).ok()?.parse().ok(),
        _ => None,
    }
}

fn get<'a>(row: &'a Row, col: &str) -> Option<&'a Value> {
    row.iter().find(|(c, _)| c == col).map(|(_, v)| v)
}

/// A key value as a file-name part.
fn token(v: &Value) -> String {
    match v {
        Value::NULL => "null".into(),
        Value::Int(i) => i.to_string(),
        Value::UInt(u) => u.to_string(),
        Value::Bytes(b) => slug(&String::from_utf8_lossy(b)),
        other => slug(&format!("{other:?}")),
    }
}

/// `Master Gadrin` → `master-gadrin`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    out.chars()
        .take(48)
        .collect::<String>()
        .trim_end_matches('-')
        .to_string()
}

/// One row that differs between the sandbox and the real database.
#[derive(Clone, Debug)]
struct RowChange {
    table: String,
    real: Option<Row>,
    sandbox: Option<Row>,
    /// What forge last saw in the real database.
    expected: Option<Row>,
}

impl RowChange {
    fn conflict(&self) -> bool {
        match (&self.real, &self.expected) {
            (None, None) => false,
            (Some(a), Some(b)) => !same_row(a, b),
            _ => true,
        }
    }

    fn any_row(&self) -> Option<&Row> {
        self.sandbox
            .as_ref()
            .or(self.real.as_ref())
            .or(self.expected.as_ref())
    }
}

/// What a conflict is, briefly.
fn describe_conflict(c: &RowChange) -> String {
    match (&c.expected, &c.real) {
        (Some(_), None) => format!("{}: deleted on the real server", c.table),
        (None, Some(_)) => format!("{}: added on the real server", c.table),
        (Some(e), Some(r)) => {
            let cols: Vec<String> = r
                .iter()
                .filter(|(col, v)| get(e, col) != Some(v))
                .take(4)
                .map(|(col, v)| format!("{col} = {}", sql_value(v).unwrap_or_default()))
                .collect();
            format!("{}: now {} on the real server", c.table, cols.join(", "))
        }
        (None, None) => String::new(),
    }
}

/// A client table file that differs between the sandbox and the real folder (SHA-256s).
#[derive(Clone, Debug)]
struct FileChange {
    sandbox: Option<String>,
    real: Option<String>,
    /// What forge last saw in the real folder.
    expected: Option<String>,
}

/// A record and its changed rows (or, for a client table, its file).
struct Record {
    id: RecordId,
    name: String,
    changes: Vec<RowChange>,
    client: Option<FileChange>,
}

impl Record {
    fn conflict(&self) -> Option<String> {
        if let Some(f) = &self.client {
            return (f.real != f.expected).then(|| {
                "the real copy changed since forge last saw it (another tool, or a hand copy)"
                    .to_string()
            });
        }
        let parts: Vec<String> = self
            .changes
            .iter()
            .filter(|c| c.conflict())
            .map(describe_conflict)
            .collect();
        (!parts.is_empty()).then(|| parts.join("; "))
    }

    /// Delete / Add / Change, from the record's main row (a spawn's own) or its rows.
    fn verb(&self) -> &'static str {
        if let Some(f) = &self.client {
            return match (&f.sandbox, &f.real) {
                (None, _) => "Delete",
                (_, None) => "Add",
                _ => "Change",
            };
        }
        if let RecordId::Owned(Group::List(_), _) = &self.id {
            // A list is new (or gone) only when every row is.
            if self.changes.iter().all(|c| c.real.is_none()) {
                return "Add";
            }
            if self.changes.iter().all(|c| c.sandbox.is_none()) {
                return "Delete";
            }
            return "Change";
        }
        if let Some(f) = &self.client {
            return match (&f.sandbox, &f.real) {
                (Some(_), None) => "Add",
                (None, Some(_)) => "Delete",
                _ => "Change",
            };
        }
        let main = match &self.id {
            RecordId::Owned(g, _) => self.changes.iter().find(|c| c.table == g.main_table()),
            RecordId::Other(..) | RecordId::File(_) => self.changes.first(),
        };
        match main {
            Some(c) if c.sandbox.is_none() && c.real.is_some() => "Delete",
            Some(c) if c.sandbox.is_some() && c.real.is_none() => "Add",
            _ => "Change",
        }
    }

    fn label(&self) -> String {
        match &self.id {
            RecordId::Owned(g, entry) if g.noun().is_some() => {
                let noun = g.noun().unwrap_or_default();
                if g.of_creature() && !self.name.is_empty() {
                    return format!("{} {noun} of {} ({entry})", self.verb(), self.name);
                }
                if self.name.is_empty() {
                    format!("{} {noun} {entry}", self.verb())
                } else {
                    format!("{} {noun} {} ({entry})", self.verb(), self.name)
                }
            }
            RecordId::Owned(g, guid) => {
                let kind = g.name();
                if self.name.is_empty() {
                    format!("{} {kind} (guid {guid})", self.verb())
                } else {
                    format!("{} {kind} {} (guid {guid})", self.verb(), self.name)
                }
            }
            RecordId::Other(table, id) => format!("{} {table} {id}", self.verb()),
            RecordId::File(path) => {
                let name = path.rsplit('/').next().unwrap_or(path);
                if path.starts_with("client/") {
                    format!("{} client patch {name} (creature displays)", self.verb())
                } else {
                    format!("{} server table {name}", self.verb())
                }
            }
        }
    }

    fn file(&self) -> String {
        match &self.id {
            RecordId::Owned(g, id) => {
                let s = slug(&self.name);
                let group = g.name();
                if s.is_empty() {
                    format!("{group}/{id}.sql")
                } else {
                    format!("{group}/{id}-{s}.sql")
                }
            }
            RecordId::Other(table, id) => format!("{table}/{id}.sql"),
            // No SQL file: the file itself is what's copied.
            RecordId::File(path) => path.clone(),
        }
    }

    fn pending(&self) -> PendingRecord {
        PendingRecord {
            key: self.id.key(),
            label: self.label(),
            rows: self.changes.len(),
            conflict: self.conflict(),
            file: self.file(),
        }
    }
}

/// Names for spawns' templates: (kind, entry) → name.
pub type Names<'a> = &'a dyn Fn(SpawnKind, u32) -> Option<String>;

/// Every key the sandbox history touched, with the real row forge last saw there (as stored
/// JSON; `None` = no row).
fn expected_rows(
    conn: &mut Conn,
    meta: &str,
) -> Result<HashMap<(String, String), Option<String>>, HistoryError> {
    let m = q(meta);
    let mut out: HashMap<(String, String), Option<String>> = HashMap::new();
    // The sandbox's starting point: each key's first "before". One ordered scan, the first per
    // key kept (a join on the grouped keys can be planned very badly on a fresh table).
    let firsts: Vec<(String, String, Option<String>)> = conn.query(format!(
        "SELECT `target`, `row_key`, `before_val` FROM {m}.`change_item` \
         WHERE `kind` = 'row' ORDER BY `entry_id`, `seq`"
    ))?;
    for (t, k, before) in firsts {
        out.entry((t, k)).or_insert(before);
    }
    // Then what publishing and unpublishing wrote, the latest last: the publishes still kept,
    // and what was last seen for the rows of those let go ([`crate::history::KEEP`]).
    let when = "'%Y-%m-%d %H:%i:%s.%f'";
    let mut seen: Vec<(String, String, String, Option<String>)> = conn.query(format!(
        "SELECT DATE_FORMAT(`changed`, {when}), `target`, `row_key`, `seen` \
         FROM {m}.`publish_seen`"
    ))?;
    // (changed, target, row_key, state, before, after)
    type Published = (String, String, String, String, Option<String>, Option<String>);
    let published: Vec<Published> =
        conn.query(format!(
            "SELECT DATE_FORMAT(e.`changed`, {when}), i.`target`, i.`row_key`, e.`state`, \
                    i.`before_val`, i.`after_val` \
             FROM {m}.`publish_item` i JOIN {m}.`publish_entry` e ON e.`id` = i.`entry_id` \
             WHERE i.`kind` = 'row' AND e.`state` IN ('applied', 'undone') \
             ORDER BY e.`changed`, e.`id`, i.`seq`"
        ))?;
    seen.extend(published.into_iter().map(|(at, t, k, state, before, after)| {
        (at, t, k, if state == "applied" { after } else { before })
    }));
    // Stable: at the same moment a kept publish comes after what was seen.
    seen.sort_by_key(|a| a.0.clone());
    for (_, t, k, now) in seen {
        out.insert((t, k), now);
    }
    Ok(out)
}

/// What differs between the sandbox (`sandbox`'s world) and the real database (`real`'s),
/// grouped into records, sorted.
fn records(
    conn: &mut Conn,
    meta: &str,
    sandbox: &mut History,
    real: &mut History,
    names: Names,
) -> Result<(Vec<Record>, Vec<String>), HistoryError> {
    let expected = expected_rows(conn, meta)?;
    let mut by_table: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (t, k) in expected.keys() {
        by_table.entry(t.clone()).or_default().push(k.clone());
    }
    let mut skipped = Vec::new();
    let mut changes: Vec<RowChange> = Vec::new();
    for (table, keys) in by_table {
        let pk = sandbox.key_columns(conn, &table)?;
        if pk.is_empty() {
            skipped.push(table);
            continue;
        }
        let parsed: Vec<Vec<(String, Value)>> = keys
            .iter()
            .map(|k| {
                let j: serde_json::Value = serde_json::from_str(k)
                    .map_err(|e| HistoryError::Other(format!("stored key {k}: {e}")))?;
                let vals = j.as_array().cloned().unwrap_or_default();
                pk.iter()
                    .zip(vals.iter())
                    .map(|(c, v)| Ok((c.clone(), json_to_cell(v)?)))
                    .collect::<Result<Vec<_>, HistoryError>>()
            })
            .collect::<Result<_, _>>()?;
        let in_sandbox = sandbox.current_rows(conn, &table, &parsed)?;
        let in_real = real.current_rows(conn, &table, &parsed)?;
        for key in &keys {
            let sb = in_sandbox.get(key);
            let rl = in_real.get(key);
            let same = match (sb, rl) {
                (None, None) => true,
                (Some(a), Some(b)) => same_row(a, b),
                _ => false,
            };
            if same {
                continue;
            }
            let exp = expected
                .get(&(table.clone(), key.clone()))
                .cloned()
                .flatten()
                .map(|t| row_from_json(&t))
                .transpose()?;
            changes.push(RowChange {
                table: table.clone(),
                real: rl.cloned(),
                sandbox: sb.cloned(),
                expected: exp,
            });
        }
    }

    // Group.
    let owner: HashMap<&str, (Group, &str)> = OWNED_TABLES
        .iter()
        .map(|(g, t, c)| (*t, (*g, *c)))
        .collect();
    let mut grouped: BTreeMap<RecordId, Vec<RowChange>> = BTreeMap::new();
    for c in changes {
        let row = c.any_row().cloned().unwrap_or_default();
        let id = match owner.get(c.table.as_str()) {
            Some((group, col)) => match get(&row, col).and_then(as_u64) {
                Some(id) => RecordId::Owned(*group, id),
                None => RecordId::Other(c.table.clone(), "unknown".into()),
            },
            None => {
                let pk = sandbox.key_columns(conn, &c.table)?;
                let id = History::key_of(&pk, &row)
                    .iter()
                    .map(|(_, v)| token(v))
                    .collect::<Vec<_>>()
                    .join("-");
                RecordId::Other(c.table.clone(), id)
            }
        };
        grouped.entry(id).or_default().push(c);
    }

    // Name the spawns from their template, the quests and creatures by their own row.
    let mut out = Vec::new();
    for (id, changes) in grouped {
        let name = match (&id, id.group().and_then(Group::spawn)) {
            (RecordId::Owned(g, entry), _) if g.title().is_some() => {
                let (table, col) = g.title().unwrap_or_default();
                let title = |r: &Row| {
                    get(r, col).and_then(|v| match v {
                        Value::Bytes(b) => Some(String::from_utf8_lossy(b).into_owned()),
                        _ => None,
                    })
                };
                let mut name = changes
                    .iter()
                    .filter(|c| c.table == table)
                    .find_map(|c| c.sandbox.as_ref().or(c.real.as_ref()).and_then(title));
                if name.is_none() {
                    // Only its linked rows changed: the name from either side.
                    for world in [sandbox.world().to_string(), real.world().to_string()] {
                        let t: Option<Option<String>> = conn
                            .exec_first(
                                format!(
                                    "SELECT {} FROM {}.{} WHERE `entry` = ? \
                                     ORDER BY `patch` DESC LIMIT 1",
                                    q(col),
                                    q(&world),
                                    q(table)
                                ),
                                (*entry,),
                            )
                            .unwrap_or(None);
                        if let Some(Some(t)) = t {
                            name = Some(t);
                            break;
                        }
                    }
                }
                name.unwrap_or_default()
            }
            (RecordId::Owned(_, guid), Some(kind)) => {
                let table = id.group().map_or("", Group::main_table);
                let mut entry = changes
                    .iter()
                    .filter(|c| c.table == table)
                    .find_map(|c| c.any_row().and_then(|r| get(r, "id")).and_then(as_u64));
                if entry.is_none() {
                    // Only its linked rows changed: the spawn row itself, from either side.
                    let key = vec![("guid".to_string(), Value::from(*guid))];
                    let found = sandbox
                        .current_rows(conn, table, std::slice::from_ref(&key))?
                        .into_values()
                        .next()
                        .or(real
                            .current_rows(conn, table, std::slice::from_ref(&key))?
                            .into_values()
                            .next());
                    entry = found.as_ref().and_then(|r| get(r, "id")).and_then(as_u64);
                }
                entry
                    .and_then(|e| names(kind, e as u32))
                    .unwrap_or_default()
            }
            _ => String::new(),
        };
        out.push(Record {
            id,
            name,
            changes,
            client: None,
        });
    }
    out.extend(file_records(conn, meta, sandbox, real)?);
    Ok((out, skipped))
}

/// Every client table file the sandbox history touched, with the hash forge last saw in the real
/// folder: the latest publish or unpublish, else the sandbox's first "before" (what it was built
/// from).
fn expected_files(
    conn: &mut Conn,
    meta: &str,
) -> Result<BTreeMap<String, Option<String>>, HistoryError> {
    let m = q(meta);
    let mut out: BTreeMap<String, Option<String>> = BTreeMap::new();
    let firsts: Vec<(String, Option<String>)> = conn.query(format!(
        "SELECT `target`, `before_val` FROM {m}.`change_item` \
         WHERE `kind` = 'file' ORDER BY `entry_id`, `seq`"
    ))?;
    for (t, before) in firsts {
        out.entry(t).or_insert(before);
    }
    let when = "'%Y-%m-%d %H:%i:%s.%f'";
    let mut seen: Vec<(String, String, Option<String>)> = conn.query(format!(
        "SELECT DATE_FORMAT(`changed`, {when}), `target`, `seen` FROM {m}.`publish_seen` \
         WHERE `target` LIKE 'client/Data/%' OR `target` LIKE 'server/data/%'"
    ))?;
    let published: Vec<(String, String, String, Option<String>, Option<String>)> =
        conn.query(format!(
            "SELECT DATE_FORMAT(e.`changed`, {when}), i.`target`, e.`state`, i.`before_val`, \
                    i.`after_val` \
             FROM {m}.`publish_item` i JOIN {m}.`publish_entry` e ON e.`id` = i.`entry_id` \
             WHERE i.`kind` = 'file' AND e.`state` IN ('applied', 'undone') \
             ORDER BY e.`changed`, e.`id`, i.`seq`"
        ))?;
    seen.extend(published.into_iter().map(|(at, t, state, before, after)| {
        (at, t, if state == "applied" { after } else { before })
    }));
    seen.sort_by_key(|a| a.0.clone());
    for (_, t, now) in seen {
        if out.contains_key(&t) {
            out.insert(t, now);
        }
    }
    Ok(out)
}

/// The client table files that differ between the sandbox and the real folders.
fn file_records(
    conn: &mut Conn,
    meta: &str,
    sandbox: &History,
    real: &History,
) -> Result<Vec<Record>, HistoryError> {
    let mut out = Vec::new();
    for (path, expected) in expected_files(conn, meta)? {
        if !real.maps_file(&path) {
            // A server table with no server data folder known: nowhere to put it.
            continue;
        }
        let sb = crate::store::hash_file(&sandbox.file_path(&path))?;
        let rl = crate::store::hash_file(&real.file_path(&path))?;
        if sb == rl {
            continue;
        }
        out.push(Record {
            id: RecordId::File(path),
            name: String::new(),
            changes: Vec::new(),
            client: Some(FileChange {
                sandbox: sb,
                real: rl,
                expected,
            }),
        });
    }
    Ok(out)
}

/// Whether forge's login may change rows in `db`.
fn can_write(conn: &mut Conn, db: &str) -> bool {
    let need = ["INSERT", "UPDATE", "DELETE"];
    let schema: Vec<(String, String)> = conn
        .query(
            "SELECT `TABLE_SCHEMA`, `PRIVILEGE_TYPE` FROM information_schema.`SCHEMA_PRIVILEGES`",
        )
        .unwrap_or_default();
    let global: Vec<String> = conn
        .query("SELECT `PRIVILEGE_TYPE` FROM information_schema.`USER_PRIVILEGES`")
        .unwrap_or_default();
    // A grant on `a\_b` names the database `a_b`.
    let has = |p: &str| {
        global.iter().any(|g| g == p)
            || schema
                .iter()
                .any(|(s, g)| g == p && s.replace("\\_", "_").replace("\\%", "%") == db)
    };
    need.iter().all(|p| has(p))
}

/// The pending list.
pub fn pending(
    conn: &mut Conn,
    meta: &str,
    sandbox: &mut History,
    real: &mut History,
    names: Names,
) -> Result<PendingInfo, HistoryError> {
    let (recs, skipped_tables) = records(conn, meta, sandbox, real, names)?;
    let real_db = real.world().to_string();
    Ok(PendingInfo {
        records: recs.iter().map(Record::pending).collect(),
        can_write: can_write(conn, &real_db),
        real_db,
        skipped_tables,
    })
}

// ---------------------------------------------------------------------------------------------
// SQL files.

/// A value as a MySQL literal that reads back as the same value.
pub fn sql_value(v: &Value) -> Result<String, String> {
    Ok(match v {
        Value::NULL => "NULL".into(),
        Value::Int(i) => i.to_string(),
        Value::UInt(u) => u.to_string(),
        Value::Float(f) if f.is_finite() => format!("{f:?}"),
        Value::Double(d) if d.is_finite() => format!("{d:?}"),
        Value::Float(_) | Value::Double(_) => {
            return Err("a value isn't a finite number".into());
        }
        Value::Bytes(b) => match std::str::from_utf8(b) {
            Ok(s) => {
                let mut out = String::with_capacity(s.len() + 2);
                out.push('\'');
                for c in s.chars() {
                    match c {
                        '\\' => out.push_str("\\\\"),
                        '\'' => out.push_str("\\'"),
                        '\0' => out.push_str("\\0"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\x1a' => out.push_str("\\Z"),
                        c => out.push(c),
                    }
                }
                out.push('\'');
                out
            }
            Err(_) => {
                let hex: String = b.iter().map(|x| format!("{x:02X}")).collect();
                if hex.is_empty() {
                    "''".into()
                } else {
                    format!("X'{hex}'")
                }
            }
        },
        Value::Date(y, mo, d, h, mi, s, us) => {
            if (*h, *mi, *s, *us) == (0, 0, 0, 0) {
                format!("'{y:04}-{mo:02}-{d:02}'")
            } else if *us == 0 {
                format!("'{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}'")
            } else {
                format!("'{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}.{us:06}'")
            }
        }
        Value::Time(neg, d, h, mi, s, us) => {
            let hours = *d * 24 + *h as u32;
            let sign = if *neg { "-" } else { "" };
            if *us == 0 {
                format!("'{sign}{hours:02}:{mi:02}:{s:02}'")
            } else {
                format!("'{sign}{hours:02}:{mi:02}:{s:02}.{us:06}'")
            }
        }
    })
}

fn insert_sql(table: &str, row: &Row) -> Result<String, String> {
    let cols: Vec<String> = row.iter().map(|(c, _)| q(c)).collect();
    let vals: Vec<String> = row
        .iter()
        .map(|(_, v)| sql_value(v))
        .collect::<Result<_, _>>()?;
    Ok(format!(
        "INSERT INTO {} ({}) VALUES ({});\n",
        q(table),
        cols.join(", "),
        vals.join(", ")
    ))
}

/// The sandbox's rows for these records, read once per table for all of them: which tables
/// exist (index into [`OWNED_TABLES`]), and (table index, id) → rows.
struct OwnedRows {
    present: Vec<bool>,
    rows: HashMap<(usize, u64), Vec<Row>>,
}

fn owned_rows(conn: &mut Conn, world: &str, recs: &[&Record]) -> Result<OwnedRows, HistoryError> {
    let mut present = Vec::with_capacity(OWNED_TABLES.len());
    let mut rows: HashMap<(usize, u64), Vec<Row>> = HashMap::new();
    for (i, (group, table, col)) in OWNED_TABLES.iter().enumerate() {
        let here = crate::edits::has_column(conn, world, table, col)?;
        present.push(here);
        if !here {
            continue;
        }
        let guids: Vec<u64> = recs
            .iter()
            .filter_map(|r| match r.id {
                RecordId::Owned(g, id) if g == *group => Some(id),
                _ => None,
            })
            .collect();
        for chunk in guids.chunks(500) {
            let list = vec!["?"; chunk.len()].join(", ");
            let found = read_rows(
                conn,
                &format!(
                    "SELECT * FROM {}.{} WHERE {} IN ({list})",
                    q(world),
                    q(table),
                    q(col)
                ),
                chunk.iter().map(|&g| Value::from(g)).collect(),
            )?;
            for row in found {
                if let Some(g) = get(&row, col).and_then(as_u64) {
                    rows.entry((i, g)).or_default().push(row);
                }
            }
        }
    }
    Ok(OwnedRows { present, rows })
}

/// A record's file: its rows in the sandbox now, re-runnable.
fn record_sql(
    conn: &mut Conn,
    sandbox: &mut History,
    owned: &OwnedRows,
    rec: &Record,
) -> Result<String, HistoryError> {
    let mut deletes = String::new();
    let mut inserts = String::new();
    let head = match &rec.id {
        RecordId::File(path) => format!("-- forge: {path} (a file, not rows).\n"),
        RecordId::Owned(group, guid) => {
            for (i, (g, table, col)) in OWNED_TABLES.iter().enumerate() {
                if g != group || !owned.present[i] {
                    continue;
                }
                deletes.push_str(&format!(
                    "DELETE FROM {} WHERE {} = {guid};\n",
                    q(table),
                    q(col)
                ));
                for row in owned.rows.get(&(i, *guid)).into_iter().flatten() {
                    inserts.push_str(&insert_sql(table, row).map_err(HistoryError::Other)?);
                }
            }
            let name = if rec.name.is_empty() {
                String::new()
            } else {
                format!(", {}", rec.name)
            };
            format!("-- forge: {} {guid}{name}.\n", group.name())
        }
        RecordId::Other(table, id) => {
            let pk = sandbox.key_columns(conn, table)?;
            for c in &rec.changes {
                let Some(row) = c.any_row() else { continue };
                let key = History::key_of(&pk, row);
                let cond: Vec<String> = key
                    .iter()
                    .map(|(col, v)| Ok(format!("{} = {}", q(col), sql_value(v)?)))
                    .collect::<Result<_, String>>()
                    .map_err(HistoryError::Other)?;
                deletes.push_str(&format!(
                    "DELETE FROM {} WHERE {};\n",
                    q(table),
                    cond.join(" AND ")
                ));
                if let Some(row) = &c.sandbox {
                    inserts.push_str(&insert_sql(table, row).map_err(HistoryError::Other)?);
                }
            }
            format!("-- forge: {table} {id}.\n")
        }
    };
    Ok(format!(
        "{head}-- Run on the world database: it removes this record's rows, then puts back what \
         forge published.\n\n{deletes}{}{inserts}",
        if inserts.is_empty() { "" } else { "\n" }
    ))
}

/// The record's other files in its folder (an earlier name): `<id>-*.sql` or `<id>.sql`.
fn older_files(sql_root: &Path, file: &str) -> Vec<String> {
    let Some((group, name)) = file.split_once('/') else {
        return Vec::new();
    };
    let id = name
        .trim_end_matches(".sql")
        .split('-')
        .next()
        .unwrap_or_default()
        .to_string();
    let Ok(dir) = std::fs::read_dir(sql_root.join(group)) else {
        return Vec::new();
    };
    dir.flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n != name && (*n == format!("{id}.sql") || n.starts_with(&format!("{id}-"))))
        .filter(|n| n.ends_with(".sql"))
        .map(|n| format!("{group}/{n}"))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Publishing.

/// Publish the records named in `picks` (conflicting ones only when also in `overwrite`).
/// Returns what was done, for the user.
#[allow(clippy::too_many_arguments)]
pub fn publish(
    conn: &mut Conn,
    meta: &str,
    sandbox: &mut History,
    real: &mut History,
    store_root: &Path,
    sql_root: &Path,
    names: Names,
    picks: &HashSet<String>,
    overwrite: &HashSet<String>,
) -> Result<String, HistoryError> {
    let (recs, _) = records(conn, meta, sandbox, real, names)?;
    let store = Store::new(store_root);
    let picked: Vec<&Record> = recs
        .iter()
        .filter(|r| picks.contains(&r.id.key()))
        .collect();
    let world = sandbox.world().to_string();
    let owned = owned_rows(conn, &world, &picked)?;
    let mut items = Vec::new();
    let mut labels = Vec::new();
    let mut left_out = 0;
    for rec in &recs {
        let key = rec.id.key();
        if !picks.contains(&key) {
            continue;
        }
        if rec.conflict().is_some() && !overwrite.contains(&key) {
            left_out += 1;
            continue;
        }
        if let (RecordId::File(path), Some(f)) = (&rec.id, &rec.client) {
            // The real file as it is now, kept so Unpublish can put it back.
            let before = store.put_file(&real.file_path(path))?;
            items.push(Item::File {
                path: path.clone(),
                before,
                after: f.sandbox.clone(),
            });
            labels.push(rec.label());
            continue;
        }
        for c in &rec.changes {
            // The real row as it is now, so the publish refuses if it changes before the write.
            items.push(Item::Row {
                table: c.table.clone(),
                before: c.real.clone(),
                after: c.sandbox.clone(),
            });
        }
        let file = rec.file();
        let text = record_sql(conn, sandbox, &owned, rec)?;
        let after = store.put(text.as_bytes())?;
        // The file as it is now (perhaps edited by hand), kept so Unpublish can put it back.
        let before = match std::fs::read(rel_path(sql_root, &file)) {
            Ok(bytes) => Some(store.put(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if before.as_deref() != Some(after.as_str()) {
            items.push(Item::File {
                path: file.clone(),
                before,
                after: Some(after),
            });
        }
        for old in older_files(sql_root, &file) {
            // An earlier name's file goes; kept so Unpublish can put it back.
            let bytes = std::fs::read(rel_path(sql_root, &old))?;
            items.push(Item::File {
                path: old,
                before: Some(store.put(&bytes)?),
                after: None,
            });
        }
        labels.push(rec.label());
    }
    if labels.is_empty() {
        return Err(HistoryError::Other(if left_out > 0 {
            "every picked record changed on the real server too; tick them to overwrite".into()
        } else {
            "nothing picked is waiting to be published".into()
        }));
    }
    let label = match labels.as_slice() {
        [one] => one.clone(),
        many => format!("{} records: {}", many.len(), many[0]),
    };
    let label: String = label.chars().take(200).collect();
    let note = format!("{} record(s) published.", labels.len());
    let id = real.record(conn, &label, Some(&note), &items)?;
    let mut said = format!(
        "Published #{id}: {label}. SQL files in {}.",
        sql_root.display()
    );
    if left_out > 0 {
        said.push_str(&format!(
            " {left_out} record(s) changed on the real server too were left out."
        ));
    }
    Ok(said)
}

fn rel_path(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(root.to_path_buf(), |p, part| p.join(part))
}

// ---------------------------------------------------------------------------------------------
// The window.

/// The Publish window's state.
#[derive(Resource, Default)]
pub struct PublishUi {
    pub show: bool,
    /// Records unticked (everything else that isn't a conflict is published).
    pub unticked: HashSet<String>,
    /// Conflicting records ticked to overwrite.
    pub overwrite: HashSet<String>,
    asked: bool,
    /// The real server's world port, and when it was last checked.
    real_port: Option<u16>,
    real_up: bool,
    checked: Option<std::time::Instant>,
}

/// The real mangosd's `WorldServerPort`.
fn world_port(conf: &Path) -> u16 {
    std::fs::read_to_string(conf)
        .ok()
        .and_then(|t| {
            t.lines()
                .map(str::trim)
                .filter(|l| !l.starts_with('#'))
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| k.trim() == "WorldServerPort")
                .and_then(|(_, v)| v.trim().trim_matches('"').parse().ok())
        })
        .unwrap_or(8085)
}

pub fn publish_window(
    ctx: &egui::Context,
    ui_state: &mut PublishUi,
    db: &mut Db,
    cfg: &mut crate::config::ForgeConfig,
    setup: Option<&crate::sandbox::SandboxSetup>,
) {
    if !ui_state.show {
        ui_state.asked = false;
        return;
    }
    if !ui_state.asked {
        ui_state.asked = true;
        ui_state.unticked.clear();
        ui_state.overwrite.clear();
        db.check_publish();
        db.refresh_published();
    }
    // Is the real server up? (It loads the world at startup.)
    if let Some(setup) = setup {
        let port = *ui_state
            .real_port
            .get_or_insert_with(|| world_port(&setup.server_conf));
        if ui_state
            .checked
            .is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(3))
        {
            ui_state.checked = Some(std::time::Instant::now());
            ui_state.real_up = crate::process::port_in_use("0.0.0.0", port);
        }
    }
    let sql_dir = cfg.publish_sql_dir();
    let mut open = !crate::esc::closes(ctx, egui::Id::new("forge_publish"));
    crate::windows::fixed(
        egui::Window::new("Publish").id(egui::Id::new("forge_publish")),
        ctx,
        Some(egui::vec2(680.0, 560.0)),
    )
        .open(&mut open)
        .show(ctx, |ui| {
            ui.label(
                "Send the sandbox's changes to the real server. Each record also gets an SQL \
                 file, so it survives a rebuild of the world database. Unpublish from History.",
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("SQL folder");
                let text = sql_dir.display().to_string();
                ui.monospace(&text);
                copy_icon(ui, "publish-sql-dir", text);
                if ui.button("Browse…").clicked() {
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_directory(sql_dir.parent().unwrap_or(&sql_dir))
                        .pick_folder()
                    {
                        cfg.config.publish.sql_folder = cfg.store_path(&dir);
                        if let Err(e) = cfg.save() {
                            db.notices.push(format!("Saving forge.toml: {e}"));
                        }
                    }
                }
            });
            if ui_state.real_up {
                ui.colored_label(
                    egui::Color32::from_rgb(240, 170, 80),
                    "The real server is running. It reads the world at startup: restart it \
                     after publishing to see the changes.",
                );
            }
            ui.separator();
            let info = match &db.pending {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Comparing the sandbox with the real server…");
                    });
                    return;
                }
                Some(Err(e)) => {
                    ui.colored_label(egui::Color32::from_rgb(240, 110, 110), e);
                    if ui.button("Try again").clicked() {
                        db.check_publish();
                    }
                    return;
                }
                Some(Ok(info)) => info.clone(),
            };
            if !info.can_write {
                ui.colored_label(
                    egui::Color32::from_rgb(240, 170, 80),
                    format!(
                        "forge's MySQL user can't change rows in `{}` yet. Run this once as root, \
                         then press Check again:",
                        info.real_db
                    ),
                );
                let user = cfg.config.sandbox.db_user.clone();
                let sql = grant_sql(&info.real_db, &user);
                ui.horizontal(|ui| {
                    ui.monospace(&sql);
                    copy_icon(ui, "publish-grant", sql.clone());
                });
                ui.separator();
            }
            if info.records.iter().any(|r| r.key.starts_with("file/")) {
                ui.colored_label(
                    egui::Color32::from_rgb(240, 170, 80),
                    "Creature display changes go to the client as forge's patch-F.MPQ in its Data \
                     folder, and to the server's dbc folder: restart benilla and the server to \
                     see them.",
                );
            }
            if !info.skipped_tables.is_empty() {
                ui.label(
                    egui::RichText::new(format!(
                        "Left out (no primary key): {}",
                        info.skipped_tables.join(", ")
                    ))
                    .weak(),
                );
            }
            if info.records.is_empty() {
                ui.label("Nothing to publish: the real server matches the sandbox.");
                if ui.button("Check again").clicked() {
                    db.check_publish();
                }
                return;
            }
            let picked: Vec<&PendingRecord> = info
                .records
                .iter()
                .filter(|r| {
                    if r.conflict.is_some() {
                        ui_state.overwrite.contains(&r.key)
                    } else {
                        !ui_state.unticked.contains(&r.key)
                    }
                })
                .collect();
            let conflicts = info.records.iter().filter(|r| r.conflict.is_some()).count();
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} record(s) differ; {} picked.",
                    info.records.len(),
                    picked.len()
                ));
                if conflicts > 0 {
                    ui.colored_label(
                        egui::Color32::from_rgb(240, 170, 80),
                        format!("{conflicts} also changed on the real server (unticked)."),
                    );
                }
            });
            ui.horizontal(|ui| {
                if ui.small_button("Tick all").clicked() {
                    ui_state.unticked.clear();
                }
                if ui.small_button("Untick all").clicked() {
                    ui_state.unticked = info.records.iter().map(|r| r.key.clone()).collect();
                    ui_state.overwrite.clear();
                }
            });
            let row_h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
            crate::fields::scroll()
                .id_salt("publish_list")
                .max_height(300.0)
                .auto_shrink([false, true])
                .show_rows(ui, row_h, info.records.len(), |ui, range| {
                    for r in &info.records[range] {
                        ui.horizontal(|ui| {
                            let conflict = r.conflict.is_some();
                            let mut on = if conflict {
                                ui_state.overwrite.contains(&r.key)
                            } else {
                                !ui_state.unticked.contains(&r.key)
                            };
                            if ui.checkbox(&mut on, "").changed() {
                                let set = if conflict {
                                    &mut ui_state.overwrite
                                } else {
                                    &mut ui_state.unticked
                                };
                                if on == conflict {
                                    set.insert(r.key.clone());
                                } else {
                                    set.remove(&r.key);
                                }
                            }
                            let hover = if r.key.starts_with("file/") {
                                format!("The whole file · {}", r.file)
                            } else {
                                format!("{} row(s) · {}", r.rows, r.file)
                            };
                            ui.label(&r.label).on_hover_text(hover);
                            if let Some(c) = &r.conflict {
                                ui.colored_label(egui::Color32::from_rgb(240, 170, 80), "⚠")
                                    .on_hover_text(format!(
                                        "Changed on the real server since forge last saw it \
                                         ({c}). Tick to overwrite it with the sandbox's."
                                    ));
                            }
                        });
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                let can = info.can_write && !picked.is_empty() && !db.publish_busy;
                if ui
                    .add_enabled(can, egui::Button::new(format!("Publish {}", picked.len())))
                    .clicked()
                {
                    let picks = picked.iter().map(|r| r.key.clone()).collect();
                    let overwrite = ui_state.overwrite.iter().cloned().collect();
                    db.publish(picks, overwrite);
                }
                if ui.button("Check again").clicked() {
                    db.check_publish();
                }
                if db.publish_busy {
                    ui.spinner();
                }
            });
        });
    if !open {
        ui_state.show = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_read_back_as_the_same_values() {
        assert_eq!(sql_value(&Value::NULL).unwrap(), "NULL");
        assert_eq!(sql_value(&Value::Int(-5)).unwrap(), "-5");
        assert_eq!(sql_value(&Value::UInt(7)).unwrap(), "7");
        assert_eq!(sql_value(&Value::Float(-8913.23)).unwrap(), "-8913.23");
        assert_eq!(sql_value(&Value::Float(1e-7)).unwrap(), "1e-7");
        assert_eq!(
            sql_value(&Value::Bytes(b"O'Neil\\ \n".to_vec())).unwrap(),
            "'O\\'Neil\\\\ \\n'"
        );
        assert_eq!(
            sql_value(&Value::Bytes(vec![0xff, 0x00])).unwrap(),
            "X'FF00'"
        );
        assert_eq!(
            sql_value(&Value::Date(2026, 1, 2, 3, 4, 5, 0)).unwrap(),
            "'2026-01-02 03:04:05'"
        );
        assert_eq!(
            sql_value(&Value::Date(2026, 1, 2, 0, 0, 0, 0)).unwrap(),
            "'2026-01-02'"
        );
        assert!(sql_value(&Value::Float(f32::NAN)).is_err());
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Master Gadrin"), "master-gadrin");
        assert_eq!(slug("  Kor'gresh Coldrage!! "), "kor-gresh-coldrage");
        assert_eq!(slug("???"), "");
    }
}

/// Database tests: a throwaway sandbox world, a throwaway "real" world and a history database,
/// all `forge_test_…`, so `mangos` is never touched. `FORGE_TEST_DB=user:pass@host:port`.
#[cfg(test)]
mod owned_tests {
    use super::*;

    /// Every table the gameobject editor saves by entry publishes with its object.
    #[test]
    fn gameobject_tables_are_owned_by_the_object() {
        for (table, column) in crate::gameobjects::GO_PARTS {
            assert!(
                OWNED_TABLES.contains(&(Group::GoTemplate, table, column)),
                "{table}.{column}"
            );
        }
    }

    /// Every table the item editor saves by entry publishes with its item.
    #[test]
    fn item_tables_are_owned_by_the_item() {
        for (table, column) in crate::items::ITEM_PARTS {
            assert!(
                OWNED_TABLES.contains(&(Group::ItemTemplate, table, column)),
                "{table}.{column}"
            );
        }
    }

    /// Every table the creature editor saves by entry publishes with its creature.
    #[test]
    fn creature_tables_are_owned_by_the_creature() {
        for (table, column) in crate::creatures::CREATURE_PARTS {
            assert!(
                OWNED_TABLES.contains(&(Group::CreatureTemplate, table, column)),
                "{table}.{column}"
            );
        }
    }

    /// Every list the creature editor saves publishes whole, as its own record.
    #[test]
    fn creature_lists_are_owned_by_their_list() {
        for kind in crate::lists::KINDS {
            assert!(
                OWNED_TABLES.contains(&(Group::List(kind.table), kind.table, kind.id_column)),
                "{}",
                kind.table
            );
            assert!(list_group(kind.table).is_some(), "{}", kind.table);
            for (table, column) in crate::lists::owned_parts(kind) {
                assert!(
                    OWNED_TABLES.contains(&(Group::List(kind.table), table, column)),
                    "{table}"
                );
            }
        }
        for t in [crate::lists::NPC_TEXT, crate::lists::BROADCAST, crate::lists::BROADCAST_LOCALES] {
            assert!(OWNED_TABLES.iter().any(|(_, table, _)| *table == t), "{t}");
        }
    }

    /// Every table the quest editor saves publishes with its quest.
    #[test]
    fn quest_tables_are_owned_by_the_quest() {
        for (table, column) in crate::quests::QUEST_PARTS {
            assert!(
                OWNED_TABLES.contains(&(Group::Quest, table, column)),
                "{table}.{column}"
            );
        }
    }
}

#[cfg(test)]
mod db_tests {
    use super::*;
    use mysql::OptsBuilder;

    fn conn() -> Option<Conn> {
        let spec = std::env::var("FORGE_TEST_DB").ok()?;
        let (login, addr) = spec.split_once('@')?;
        let (user, pass) = login.split_once(':')?;
        let (host, port) = addr.split_once(':')?;
        Conn::new(
            OptsBuilder::new()
                .ip_or_hostname(Some(host))
                .tcp_port(port.parse().ok()?)
                .user(Some(user))
                .pass(Some(pass)),
        )
        .ok()
    }

    struct Fixture {
        sandbox_db: String,
        real_db: String,
        meta: String,
        root: PathBuf,
    }

    fn setup(c: &mut Conn, tag: &str) -> Fixture {
        let n = std::process::id();
        let f = Fixture {
            sandbox_db: format!("forge_test_pubsb_{tag}_{n}"),
            real_db: format!("forge_test_pubreal_{tag}_{n}"),
            meta: format!("forge_test_pubmeta_{tag}_{n}"),
            root: crate::store::tests::temp_dir(tag),
        };
        for db in [&f.sandbox_db, &f.real_db] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db)))
                .unwrap();
            c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            c.query_drop(format!(
                "CREATE TABLE {}.`creature` (`guid` INT UNSIGNED NOT NULL PRIMARY KEY, \
                 `id` MEDIUMINT UNSIGNED NOT NULL, `position_x` FLOAT NOT NULL, \
                 `comment` VARCHAR(64) NULL) ENGINE=MyISAM",
                q(db)
            ))
            .unwrap();
            c.query_drop(format!(
                "CREATE TABLE {}.`creature_addon` (`guid` INT UNSIGNED NOT NULL PRIMARY KEY, \
                 `stand_state` TINYINT UNSIGNED NOT NULL) ENGINE=MyISAM",
                q(db)
            ))
            .unwrap();
            c.query_drop(format!(
                "INSERT INTO {}.`creature` VALUES (1, 448, -8913.23, 'Hogger'), (2, 6, 0.1, NULL)",
                q(db)
            ))
            .unwrap();
            c.query_drop(format!(
                "INSERT INTO {}.`creature_addon` VALUES (1, 3)",
                q(db)
            ))
            .unwrap();
        }
        c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&f.meta)))
            .unwrap();
        History::ensure_schema(c, &f.meta).unwrap();
        f
    }

    fn teardown(c: &mut Conn, f: &Fixture) {
        for db in [&f.sandbox_db, &f.real_db, &f.meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db)))
                .unwrap();
        }
        let _ = std::fs::remove_dir_all(&f.root);
    }

    fn names(kind: SpawnKind, entry: u32) -> Option<String> {
        (kind == SpawnKind::Creature && entry == 448).then(|| "Hogger".to_string())
    }

    fn real_rows(c: &mut Conn, f: &Fixture, table: &str) -> Vec<Row> {
        read_rows(
            c,
            &format!("SELECT * FROM {}.{} ORDER BY 1", q(&f.real_db), q(table)),
            vec![],
        )
        .unwrap()
    }

    #[test]
    fn publish_and_unpublish_a_spawn_delete() {
        let Some(mut c) = conn() else { return };
        let f = setup(&mut c, "spawn");
        let sql = f.root.join("custom-sql");
        let store = f.root.join("store");
        let mut sb = History::new(&f.meta, &f.sandbox_db, &f.root).unwrap();
        let mut real = History::for_publish(&f.meta, &f.real_db, &sql, &store).unwrap();
        let before_creature = real_rows(&mut c, &f, "creature");

        // Delete Hogger in the sandbox (its addon goes with it).
        let items =
            crate::edits::delete_spawns(&mut c, &f.sandbox_db, SpawnKind::Creature, &[1]).unwrap();
        sb.record(&mut c, "Delete Hogger", None, &items).unwrap();

        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        assert_eq!(info.records.len(), 1, "{:?}", info.records);
        let r = &info.records[0];
        assert_eq!(r.key, "creature/1");
        assert_eq!(r.label, "Delete creature Hogger (guid 1)");
        assert_eq!(r.rows, 2);
        assert!(r.conflict.is_none());
        assert_eq!(r.file, "creature/1-hogger.sql");

        let picks: HashSet<String> = [r.key.clone()].into();
        let said = publish(
            &mut c,
            &f.meta,
            &mut sb,
            &mut real,
            &store,
            &sql,
            &names,
            &picks,
            &HashSet::new(),
        )
        .unwrap();
        assert!(said.starts_with("Published #1"), "{said}");
        assert_eq!(real_rows(&mut c, &f, "creature").len(), 1);
        assert!(real_rows(&mut c, &f, "creature_addon").is_empty());
        let file = std::fs::read_to_string(sql.join("creature/1-hogger.sql")).unwrap();
        assert!(
            file.contains("DELETE FROM `creature` WHERE `guid` = 1;"),
            "{file}"
        );
        assert!(!file.contains("INSERT"), "{file}");
        // Nothing left to publish.
        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        assert!(info.records.is_empty());

        // Unpublish: the real rows and the file come back as they were.
        real.undo(&mut c, 1).unwrap();
        assert_eq!(real_rows(&mut c, &f, "creature"), before_creature);
        assert_eq!(real_rows(&mut c, &f, "creature_addon").len(), 1);
        assert!(!sql.join("creature/1-hogger.sql").exists());
        // The unpublished entry leaves the list…
        assert!(real.list(&mut c, 50).unwrap().is_empty());
        // …and the sandbox's delete is pending again.
        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        assert_eq!(info.records.len(), 1);
        assert!(info.records[0].conflict.is_none());

        // Undo in the sandbox: nothing differs any more.
        sb.undo(&mut c, 1).unwrap();
        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        assert!(info.records.is_empty());
        teardown(&mut c, &f);
    }

    #[test]
    fn publish_and_unpublish_an_added_spawn() {
        let Some(mut c) = conn() else { return };
        let f = setup(&mut c, "add");
        let sql = f.root.join("custom-sql");
        let store = f.root.join("store");
        let mut sb = History::new(&f.meta, &f.sandbox_db, &f.root).unwrap();
        let mut real = History::for_publish(&f.meta, &f.real_db, &sql, &store).unwrap();
        // A real spawn made since the sandbox was built takes guid 5: the new one gets 6.
        c.query_drop(format!(
            "INSERT INTO {}.`creature` VALUES (5, 6, 1, NULL)",
            q(&f.real_db)
        ))
        .unwrap();
        let guid =
            crate::edits::next_guid(&mut c, &f.sandbox_db, &f.real_db, SpawnKind::Creature)
                .unwrap();
        assert_eq!(guid, 6);
        let new = crate::edits::NewSpawn {
            kind: SpawnKind::Creature,
            entry: 448,
            map: 0,
            at: crate::edits::Placement {
                pos: [-8900.5, 0.0, 0.0],
                orientation: 0.0,
                rotation: None,
            },
            movement_type: 0,
        };
        let items = crate::edits::add_spawn(&mut c, &f.sandbox_db, guid, &new).unwrap();
        sb.record(&mut c, "Add Hogger", None, &items).unwrap();

        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        let r = info
            .records
            .iter()
            .find(|r| r.key == "creature/6")
            .expect("the new spawn is pending");
        assert_eq!(r.label, "Add creature Hogger (guid 6)");
        assert!(r.conflict.is_none());
        let picks: HashSet<String> = [r.key.clone()].into();
        publish(
            &mut c,
            &f.meta,
            &mut sb,
            &mut real,
            &store,
            &sql,
            &names,
            &picks,
            &HashSet::new(),
        )
        .unwrap();
        let added = real_rows(&mut c, &f, "creature");
        assert!(added.iter().any(|row| row[0].1 == mysql::Value::Int(6)));
        let file = std::fs::read_to_string(sql.join("creature/6-hogger.sql")).unwrap();
        assert!(file.contains("INSERT INTO `creature`"), "{file}");

        // Unpublish takes it off the real server and removes the file.
        real.undo(&mut c, 1).unwrap();
        assert!(!real_rows(&mut c, &f, "creature")
            .iter()
            .any(|row| row[0].1 == mysql::Value::Int(6)));
        assert!(!sql.join("creature/6-hogger.sql").exists());
        teardown(&mut c, &f);
    }

    #[test]
    fn a_quest_edit_publishes_as_one_record() {
        let Some(mut c) = conn() else { return };
        let f = setup(&mut c, "quest");
        let sql = f.root.join("custom-sql");
        let store = f.root.join("store");
        for db in [&f.sandbox_db, &f.real_db] {
            c.query_drop(format!(
                "CREATE TABLE {}.`quest_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL, `Title` TEXT, \
                 PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM",
                q(db)
            ))
            .unwrap();
            c.query_drop(format!(
                "CREATE TABLE {}.`creature_questrelation` (`id` MEDIUMINT UNSIGNED NOT NULL, \
                 `quest` MEDIUMINT UNSIGNED NOT NULL, PRIMARY KEY (`id`, `quest`)) ENGINE=MyISAM",
                q(db)
            ))
            .unwrap();
            c.query_drop(format!(
                "INSERT INTO {}.`quest_template` VALUES (7, 0, 'Old'), (7, 5, 'Kobold Camp')",
                q(db)
            ))
            .unwrap();
        }
        let mut sb = History::new(&f.meta, &f.sandbox_db, &f.root).unwrap();
        let mut real = History::for_publish(&f.meta, &f.real_db, &sql, &store).unwrap();
        let rows = |c: &mut Conn, db: &str, t: &str| {
            read_rows(c, &format!("SELECT * FROM {}.{} ORDER BY 1, 2", q(db), q(t)), vec![])
                .unwrap()
        };
        let old = rows(&mut c, &f.sandbox_db, "quest_template")[1].clone();
        let mut new = old.clone();
        crate::record::set_text(&mut new, "Title", "Kobold Camp Cleanup");
        let rel = vec![
            ("id".to_string(), Value::Int(197)),
            ("quest".to_string(), Value::Int(7)),
        ];
        let items = vec![
            Item::Row {
                table: "quest_template".into(),
                before: Some(old),
                after: Some(new),
            },
            Item::Row {
                table: "creature_questrelation".into(),
                before: None,
                after: Some(rel),
            },
        ];
        sb.record(&mut c, "Edit quest", None, &items).unwrap();

        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        assert_eq!(info.records.len(), 1, "{:?}", info.records);
        let r = &info.records[0];
        assert_eq!(r.key, "quest/7");
        assert_eq!(r.label, "Change quest Kobold Camp Cleanup (7)");
        assert_eq!(r.rows, 2);
        assert_eq!(r.file, "quest/7-kobold-camp-cleanup.sql");
        let picks: HashSet<String> = [r.key.clone()].into();
        publish(
            &mut c,
            &f.meta,
            &mut sb,
            &mut real,
            &store,
            &sql,
            &names,
            &picks,
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(
            rows(&mut c, &f.real_db, "quest_template"),
            rows(&mut c, &f.sandbox_db, "quest_template")
        );
        assert_eq!(rows(&mut c, &f.real_db, "creature_questrelation").len(), 1);
        let file = std::fs::read_to_string(sql.join(&r.file)).unwrap();
        assert!(file.contains("DELETE FROM `quest_template` WHERE `entry` = 7;"), "{file}");
        assert!(file.contains("DELETE FROM `creature_questrelation` WHERE `quest` = 7;"), "{file}");
        // Both patch rows go back in, so the file rebuilds the whole quest.
        assert_eq!(file.matches("INSERT INTO `quest_template`").count(), 2, "{file}");

        real.undo(&mut c, 1).unwrap();
        assert!(rows(&mut c, &f.real_db, "creature_questrelation").is_empty());
        assert!(!sql.join(&r.file).exists());
        teardown(&mut c, &f);
    }

    #[test]
    fn a_new_quest_publishes_as_add() {
        let Some(mut c) = conn() else { return };
        let f = setup(&mut c, "newquest");
        let sql = f.root.join("custom-sql");
        let store = f.root.join("store");
        for db in [&f.sandbox_db, &f.real_db] {
            c.query_drop(format!(
                "CREATE TABLE {}.`quest_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `Title` TEXT, \
                 PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM",
                q(db)
            ))
            .unwrap();
            c.query_drop(format!(
                "CREATE TABLE {}.`creature_questrelation` (`id` MEDIUMINT UNSIGNED NOT NULL, \
                 `quest` MEDIUMINT UNSIGNED NOT NULL, PRIMARY KEY (`id`, `quest`)) ENGINE=MyISAM",
                q(db)
            ))
            .unwrap();
            c.query_drop(format!(
                "CREATE TABLE {}.`creature_involvedrelation` (`id` MEDIUMINT UNSIGNED NOT NULL, \
                 `quest` MEDIUMINT UNSIGNED NOT NULL, PRIMARY KEY (`id`, `quest`)) ENGINE=MyISAM",
                q(db)
            ))
            .unwrap();
        }
        let mut sb = History::new(&f.meta, &f.sandbox_db, &f.root).unwrap();
        let mut real = History::for_publish(&f.meta, &f.real_db, &sql, &store).unwrap();
        let nq = crate::quests::NewQuest {
            entry: 8,
            title: "Kobold Camp Cleanup".into(),
            level: 4,
            giver: (false, 197),
            ender: (false, 197),
            ..Default::default()
        };
        let items =
            crate::quests::new_quest(&mut c, &f.sandbox_db, &f.real_db, 10, &nq).unwrap();
        sb.record(&mut c, "Add quest", None, &items).unwrap();
        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        assert_eq!(info.records.len(), 1, "{:?}", info.records);
        let r = &info.records[0];
        assert_eq!(r.label, "Add quest Kobold Camp Cleanup (8)");
        assert_eq!(r.rows, 3);
        assert_eq!(r.file, "quest/8-kobold-camp-cleanup.sql");
        teardown(&mut c, &f);
    }

    #[test]
    fn a_real_change_is_a_conflict_and_blocks_unpublish() {
        let Some(mut c) = conn() else { return };
        let f = setup(&mut c, "conflict");
        let sql = f.root.join("custom-sql");
        let store = f.root.join("store");
        let mut sb = History::new(&f.meta, &f.sandbox_db, &f.root).unwrap();
        let mut real = History::for_publish(&f.meta, &f.real_db, &sql, &store).unwrap();
        let items =
            crate::edits::delete_spawns(&mut c, &f.sandbox_db, SpawnKind::Creature, &[2]).unwrap();
        sb.record(&mut c, "Delete 2", None, &items).unwrap();

        // Someone edits creature 2 on the real server.
        c.query_drop(format!(
            "UPDATE {}.`creature` SET `position_x` = 5 WHERE `guid` = 2",
            q(&f.real_db)
        ))
        .unwrap();
        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        let r = &info.records[0];
        assert!(
            r.conflict.as_deref().unwrap().contains("position_x = 5.0"),
            "{r:?}"
        );

        // Not overwritten unless asked.
        let picks: HashSet<String> = [r.key.clone()].into();
        let err = publish(
            &mut c,
            &f.meta,
            &mut sb,
            &mut real,
            &store,
            &sql,
            &names,
            &picks,
            &HashSet::new(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("tick them"), "{err}");
        publish(
            &mut c, &f.meta, &mut sb, &mut real, &store, &sql, &names, &picks, &picks,
        )
        .unwrap();
        assert_eq!(real_rows(&mut c, &f, "creature").len(), 1);

        // Someone puts it back on the real server: unpublish refuses.
        c.query_drop(format!(
            "INSERT INTO {}.`creature` VALUES (2, 6, 7, NULL)",
            q(&f.real_db)
        ))
        .unwrap();
        assert!(matches!(
            real.undo(&mut c, 1),
            Err(HistoryError::Conflict { .. })
        ));
        teardown(&mut c, &f);
    }

    /// A display edit's files: the client patch (new on the real side) and a server table
    /// (changed) publish as file records, unpublish back, and a hand change is a conflict.
    #[test]
    fn display_files_publish_and_unpublish() {
        let Some(mut c) = conn() else { return };
        let f = setup(&mut c, "files");
        let sql = f.root.join("custom-sql");
        let store = f.root.join("store");
        let real_client = f.root.join("real-client").join("Data");
        let real_server = f.root.join("real-server");
        let table = "server/data/5875/dbc/CreatureDisplayInfo.dbc";
        let patch = "client/Data/patch-F.MPQ";
        std::fs::create_dir_all(real_client.clone()).unwrap();
        std::fs::create_dir_all(real_server.join("5875").join("dbc")).unwrap();
        std::fs::create_dir_all(f.root.join("server/data/5875/dbc")).unwrap();
        std::fs::create_dir_all(f.root.join("client/Data")).unwrap();
        let old = b"WDBC old".to_vec();
        std::fs::write(real_server.join("5875/dbc/CreatureDisplayInfo.dbc"), &old).unwrap();
        std::fs::write(f.root.join(table), &old).unwrap();

        let mut sb = History::new(&f.meta, &f.sandbox_db, &f.root).unwrap();
        let mut real = History::for_publish(&f.meta, &f.real_db, &sql, &store)
            .unwrap()
            .with_real_folders(&real_client, Some(&real_server));
        let new_table = b"WDBC new".to_vec();
        let new_patch = crate::mpq_write::archive(&[(
            "DBFilesClient\\CreatureDisplayInfo.dbc".to_string(),
            new_table.clone(),
        )]);
        let items = vec![
            Item::File {
                path: table.to_string(),
                before: sb.store().put(&old).ok(),
                after: sb.store().put(&new_table).ok(),
            },
            Item::File {
                path: patch.to_string(),
                before: None,
                after: sb.store().put(&new_patch).ok(),
            },
        ];
        sb.record(&mut c, "Edit display 1 (Gnoll)", None, &items).unwrap();
        assert_eq!(std::fs::read(f.root.join(table)).unwrap(), new_table);

        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        let mut labels: Vec<&str> = info.records.iter().map(|r| r.label.as_str()).collect();
        labels.sort();
        assert_eq!(
            labels,
            [
                "Add client patch patch-F.MPQ (creature displays)",
                "Change server table CreatureDisplayInfo.dbc"
            ]
        );
        assert!(info.records.iter().all(|r| r.conflict.is_none()));
        let picks: HashSet<String> = info.records.iter().map(|r| r.key.clone()).collect();
        let said = publish(
            &mut c, &f.meta, &mut sb, &mut real, &store, &sql, &names, &picks, &HashSet::new(),
        )
        .unwrap();
        assert!(said.starts_with("Published #1"), "{said}");
        let real_table = real_server.join("5875/dbc/CreatureDisplayInfo.dbc");
        assert_eq!(std::fs::read(&real_table).unwrap(), new_table);
        assert_eq!(std::fs::read(real_client.join("patch-F.MPQ")).unwrap(), new_patch);
        assert!(!sql.join(table).exists(), "no SQL file for a file record");
        assert!(pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap().records.is_empty());

        // Unpublish: the real table is the old one again and the patch is gone.
        real.undo(&mut c, 1).unwrap();
        assert_eq!(std::fs::read(&real_table).unwrap(), old);
        assert!(!real_client.join("patch-F.MPQ").exists());
        assert_eq!(pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap().records.len(), 2);

        // Someone changes the real table by hand: that record is a conflict.
        std::fs::write(&real_table, b"WDBC hand").unwrap();
        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        let t = info.records.iter().find(|r| r.key == format!("file/{table}")).unwrap();
        assert!(t.conflict.is_some());
        let p = info.records.iter().find(|r| r.key == format!("file/{patch}")).unwrap();
        assert!(p.conflict.is_none());
        teardown(&mut c, &f);
    }

    #[test]
    fn a_let_go_publish_still_knows_what_it_left() {
        let Some(mut c) = conn() else { return };
        let f = setup(&mut c, "letgo");
        let sql = f.root.join("custom-sql");
        let store = f.root.join("store");
        let mut sb = History::new(&f.meta, &f.sandbox_db, &f.root).unwrap();
        let mut real = History::for_publish(&f.meta, &f.real_db, &sql, &store)
            .unwrap()
            .keeping(1);
        let hogger = real_rows(&mut c, &f, "creature").remove(0);
        for guid in [1, 2] {
            let items =
                crate::edits::delete_spawns(&mut c, &f.sandbox_db, SpawnKind::Creature, &[guid])
                    .unwrap();
            sb.record(&mut c, "Delete", None, &items).unwrap();
            let picks: HashSet<String> = [format!("creature/{guid}")].into();
            publish(
                &mut c, &f.meta, &mut sb, &mut real, &store, &sql, &names, &picks,
                &HashSet::new(),
            )
            .unwrap();
        }
        // One publish kept; the first let go.
        let ids: Vec<u64> = real.list(&mut c, 50).unwrap().iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![2]);
        assert!(pending(&mut c, &f.meta, &mut sb, &mut real, &names)
            .unwrap()
            .records
            .is_empty());
        // Someone puts Hogger back on the real server, exactly as cloned: forge last saw no
        // row there, so it's a conflict (not a plain pending delete).
        c.query_drop(format!(
            "INSERT INTO {}.`creature` VALUES (1, 448, -8913.23, 'Hogger')",
            q(&f.real_db)
        ))
        .unwrap();
        assert_eq!(real_rows(&mut c, &f, "creature")[0], hogger);
        let info = pending(&mut c, &f.meta, &mut sb, &mut real, &names).unwrap();
        assert_eq!(info.records.len(), 1);
        assert!(info.records[0].conflict.is_some(), "{:?}", info.records);
        teardown(&mut c, &f);
    }

    #[test]
    fn publish_refuses_the_sandbox_and_unplain_names() {
        let root = PathBuf::from("x");
        assert!(History::for_publish("forge_meta", "forge_world", &root, &root).is_err());
        assert!(History::for_publish("forge_meta", "mangos; DROP", &root, &root).is_err());
        assert!(History::for_publish("mangos", "mangos", &root, &root).is_err());
        assert!(History::for_publish("forge_meta", "mangos", &root, &root).is_ok());
    }
}

/// By hand, read only: how long the pending check takes on the real databases.
/// `FORGE_TEST_DB=forge:forge@127.0.0.1:3306 cargo test --release real_pending -- --ignored --nocapture`
#[cfg(test)]
mod real_check {
    use super::*;

    #[test]
    #[ignore]
    fn real_pending() {
        let Some(spec) = std::env::var("FORGE_TEST_DB").ok() else {
            return;
        };
        let (login, addr) = spec.split_once('@').unwrap();
        let (user, pass) = login.split_once(':').unwrap();
        let (host, port) = addr.split_once(':').unwrap();
        let mut c = Conn::new(
            mysql::OptsBuilder::new()
                .ip_or_hostname(Some(host))
                .tcp_port(port.parse().unwrap())
                .user(Some(user))
                .pass(Some(pass)),
        )
        .unwrap();
        // The history copied into a throwaway database: forge_meta itself is only read.
        let meta = "forge_test_realcheck";
        c.query_drop(format!("DROP DATABASE IF EXISTS {meta}"))
            .unwrap();
        History::ensure_schema(&mut c, meta).unwrap();
        for t in ["change_entry", "change_item"] {
            c.query_drop(format!(
                "INSERT INTO {meta}.{t} SELECT * FROM forge_meta.{t}"
            ))
            .unwrap();
        }
        let root = PathBuf::from("unused");
        let mut sb = History::new(meta, "forge_world", &root).unwrap();
        let mut real = History::for_publish(meta, "mangos", &root, &root).unwrap();
        let t = std::time::Instant::now();
        let info = pending(&mut c, meta, &mut sb, &mut real, &|_, _| None).unwrap();
        c.query_drop(format!("DROP DATABASE {meta}")).unwrap();
        println!(
            "{} record(s), can_write {}, skipped {:?}, in {:?}",
            info.records.len(),
            info.can_write,
            info.skipped_tables,
            t.elapsed()
        );
    }
}
