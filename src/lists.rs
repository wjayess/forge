//! Lists: tables whose rows share an id, and nothing else. A loot table *is* its rows in
//! `creature_loot_template` with that `entry`; a creature's `loot_id` only points at it, and every
//! creature pointing at the same id drops from the same list. Vendor and trainer lists, equipment
//! sets and the shared drop lists (`reference_loot_template`, which loot rows point at with a
//! negative `mincountOrRef`) work the same way. A creature's own vendor items and trainer spells
//! are lists too, under its own entry.
//!
//! The list editor ([`crate::list_editor`]) edits one list at a time through these: the ids of a
//! kind ([`index`]), one list ([`load`]), who uses it ([`users`]), and saving ([`save_items`],
//! one history entry per save).

use std::collections::HashMap;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::history::{q, History, HistoryError, Item};
use crate::record::{self, int, Record};

/// How a kind's rows are laid out in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Loot,
    Equipment,
    Vendor,
    Trainer,
    /// A gossip menu: its greeting texts, its options, and the texts they show.
    Gossip,
    /// A creature spell list: one row with up to 8 spells side by side.
    Spells,
    /// A creature's AI events (EventAI): one row per event, by `creature_id`.
    AiEvents,
}

/// One kind of list.
#[derive(Debug, PartialEq, Eq)]
pub struct ListKind {
    pub key: &'static str,
    /// "Loot table".
    pub title: &'static str,
    /// What one is called in a sentence: "table", "list", "set".
    pub noun: &'static str,
    pub table: &'static str,
    /// The column holding a row's list id (`entry`; AI events: `creature_id`).
    pub id_column: &'static str,
    pub layout: Layout,
    /// The `creature_template` column naming it; `None`: the list is a creature's own, under its
    /// entry (no other creature can use it).
    pub column: Option<&'static str>,
    /// One line on what it is, for the editor's header.
    pub about: &'static str,
}

impl ListKind {

    /// An item's list (its contents, or a disenchant table), not a creature's.
    pub fn for_items(&self) -> bool {
        matches!(self.key, "item_loot" | "disenchant")
    }
}

pub static LOOT: ListKind = ListKind {
    key: "loot",
    title: "Loot table",
    noun: "table",
    table: "creature_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: Some("loot_id"),
    about: "What drops when a creature using it dies.",
};
pub static PICKPOCKET: ListKind = ListKind {
    key: "pickpocket",
    title: "Pickpocket table",
    noun: "table",
    table: "pickpocketing_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: Some("pickpocket_loot_id"),
    about: "What a rogue can pickpocket from a creature using it.",
};
pub static SKINNING: ListKind = ListKind {
    key: "skinning",
    title: "Skinning table",
    noun: "table",
    table: "skinning_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: Some("skinning_loot_id"),
    about: "What skinning (or herbalism, mining) a creature using it gives.",
};
pub static REFERENCE: ListKind = ListKind {
    key: "reference",
    title: "Shared drop list",
    noun: "list",
    table: "reference_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: None,
    about: "A list of drops that loot tables roll as one row (world drops, a boss's set …).",
};
pub static EQUIPMENT: ListKind = ListKind {
    key: "equipment",
    title: "Equipment set",
    noun: "set",
    table: "creature_equip_template",
    id_column: "entry",
    layout: Layout::Equipment,
    column: Some("equipment_id"),
    about: "What a creature using it holds; with several rows, each spawn picks one by chance.",
};
pub static VENDOR_TEMPLATE: ListKind = ListKind {
    key: "vendor_template",
    title: "Shared vendor list",
    noun: "list",
    table: "npc_vendor_template",
    id_column: "entry",
    layout: Layout::Vendor,
    column: Some("vendor_id"),
    about: "Items sold by every vendor using it, after each vendor's own items.",
};
pub static TRAINER_TEMPLATE: ListKind = ListKind {
    key: "trainer_template",
    title: "Shared trainer list",
    noun: "list",
    table: "npc_trainer_template",
    id_column: "entry",
    layout: Layout::Trainer,
    column: Some("trainer_id"),
    about: "Spells taught by every trainer using it, with each trainer's own spells.",
};
pub static VENDOR: ListKind = ListKind {
    key: "vendor",
    title: "Vendor items",
    noun: "list",
    table: "npc_vendor",
    id_column: "entry",
    layout: Layout::Vendor,
    column: None,
    about: "Items only this vendor sells (its id is the creature's).",
};
pub static TRAINER: ListKind = ListKind {
    key: "trainer",
    title: "Trainer spells",
    noun: "list",
    table: "npc_trainer",
    id_column: "entry",
    layout: Layout::Trainer,
    column: None,
    about: "Spells only this trainer teaches (its id is the creature's).",
};

pub static GOSSIP: ListKind = ListKind {
    key: "gossip",
    title: "Gossip menu",
    noun: "menu",
    table: "gossip_menu",
    id_column: "entry",
    layout: Layout::Gossip,
    column: Some("gossip_menu_id"),
    about: "What a creature says when talked to, and the options under it.",
};

pub static GO_LOOT: ListKind = ListKind {
    key: "go_loot",
    title: "Object loot table",
    noun: "table",
    table: "gameobject_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: None,
    about: "What a chest, herb, ore vein or fishing pool using it gives.",
};
pub static ITEM_LOOT: ListKind = ListKind {
    key: "item_loot",
    title: "Item contents",
    noun: "list",
    table: "item_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: None,
    about: "What an item gives when it's opened (a bag of goodies, a lockbox, a clam).",
};
pub static DISENCHANT: ListKind = ListKind {
    key: "disenchant",
    title: "Disenchant table",
    noun: "table",
    table: "disenchant_loot_template",
    id_column: "entry",
    layout: Layout::Loot,
    column: None,
    about: "What enchanters get from disenchanting an item using it (`disenchant_id`).",
};
pub static SPELLS: ListKind = ListKind {
    key: "spells",
    title: "Spell list",
    noun: "list",
    table: "creature_spells",
    id_column: "entry",
    layout: Layout::Spells,
    column: Some("spell_list_id"),
    about: "The spells a creature casts in combat, in priority order, with their timers.",
};
pub static AI_EVENTS: ListKind = ListKind {
    key: "ai_events",
    title: "AI events",
    noun: "list",
    table: "creature_ai_events",
    id_column: "creature_id",
    layout: Layout::AiEvents,
    column: None,
    about: "What a creature does when something happens (EventAI): each event runs its scripts.",
};

/// A spell list's slots (`spellId_1` … `spellId_8`).
pub const SPELL_SLOTS: usize = 8;

/// What counts as one of a kind's rows, in SQL: a spell list's used slots, else its rows.
fn count_sql(kind: &ListKind) -> String {
    match kind.layout {
        Layout::Spells => format!(
            "SUM({})",
            (1..=SPELL_SLOTS).map(|k| format!("(`spellId_{k}` <> 0)")).collect::<Vec<_>>().join(" + ")
        ),
        _ => "COUNT(*)".into(),
    }
}

/// Every kind.
pub static KINDS: [&ListKind; 15] = [
    &LOOT,
    &PICKPOCKET,
    &SKINNING,
    &REFERENCE,
    &GO_LOOT,
    &ITEM_LOOT,
    &DISENCHANT,
    &EQUIPMENT,
    &VENDOR_TEMPLATE,
    &TRAINER_TEMPLATE,
    &GOSSIP,
    &SPELLS,
    &VENDOR,
    &TRAINER,
    &AI_EVENTS,
];

/// The tables a list's rows are in, each with the column holding its id (a gossip menu has its
/// greeting texts and its options; everything else, one table by `entry`). Copy to a new list
/// copies these.
pub fn owned_parts(kind: &ListKind) -> Vec<(&'static str, &'static str)> {
    match kind.layout {
        Layout::Gossip => vec![
            (GOSSIP.table, "entry"),
            (OPTIONS, "menu_id"),
            (OPTION_LOCALES, "menu_id"),
        ],
        _ => vec![(kind.table, kind.id_column)],
    }
}

pub const OPTIONS: &str = "gossip_menu_option";
pub const OPTION_LOCALES: &str = "locales_gossip_menu_option";
pub const NPC_TEXT: &str = "npc_text";
pub const BROADCAST: &str = "broadcast_text";
pub const BROADCAST_LOCALES: &str = "locales_broadcast_text";

/// What a gossip menu's editor reads besides its rows.
#[derive(Clone, Debug, Default)]
pub struct GossipInfo {
    /// Condition id → what it checks ("Quest rewarded (8): 123, 0").
    pub conditions: HashMap<u32, String>,
    /// `gossip_scripts` id → its steps (command and comment), read only.
    pub scripts: HashMap<u32, Vec<String>>,
    /// `npc_text` id → the other menus showing it.
    pub text_others: HashMap<u32, Vec<u32>>,
    /// `broadcast_text` id → how many places outside this menu use it (other texts and menus,
    /// scripts' talk steps).
    pub broadcast_others: HashMap<u32, u32>,
    /// `points_of_interest` id → its name.
    pub poi: HashMap<u32, String>,
    /// The next free `npc_text` and `broadcast_text` ids (sandbox and real DB).
    pub next_text: u32,
    pub next_broadcast: u32,
}

/// The loot kinds whose rows can point at a shared drop list.
pub static LOOT_KINDS: [&ListKind; 6] =
    [&LOOT, &PICKPOCKET, &SKINNING, &GO_LOOT, &ITEM_LOOT, &DISENCHANT];

pub fn kind(key: &str) -> Option<&'static ListKind> {
    KINDS.iter().copied().find(|k| k.key == key)
}

/// Who uses a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum User {
    /// A creature (entry, name).
    Creature(u32, String),
    /// Another list (a loot table using a shared drop list, a menu opening a menu).
    List(&'static str, u32),
    /// A gameobject (entry, name): a quest giver or goober showing a gossip menu.
    Object(u32, String),
    /// An item (entry, name): one opening into its contents, or disenchanting into a table.
    Item(u32, String),
}

impl User {
    /// Whether it is this creature, object or item.
    pub fn is(&self, owner: crate::list_editor::Owner, entry: u32) -> bool {
        use crate::list_editor::Owner;
        match (self, owner) {
            (User::Creature(e, _), Owner::Creature)
            | (User::Object(e, _), Owner::Object)
            | (User::Item(e, _), Owner::Item) => *e == entry,
            _ => false,
        }
    }

    /// "Hogger (448)", "Battered Chest (object 2843)", "Linen Cloth (item 2589)",
    /// "loot 448".
    pub fn text(&self) -> String {
        match self {
            User::Creature(e, n) => format!("{n} ({e})"),
            User::Object(e, n) => format!("{n} (object {e})"),
            User::Item(e, n) => format!("{n} (item {e})"),
            User::List(k, i) => format!("{k} {i}"),
        }
    }
}

/// A list in the editor's list of ids.
#[derive(Clone, Debug)]
pub struct ListSummary {
    pub id: u32,
    pub rows: u32,
    /// How many creatures (or tables) use it.
    pub users: u32,
    /// The first user's name (or "loot table #N").
    pub first: String,
    /// Every user's name, lowercase, for the search.
    pub names_lc: String,
}

/// A shared drop list's items, for the loot layout's ▸: (item, chance).
pub type RefItems = Vec<(u32, f64)>;

/// One list, loaded.
#[derive(Clone, Debug)]
pub struct ListRecord {
    pub kind: &'static ListKind,
    pub id: u32,
    /// Its rows (one part), with the table's new-row template and ranges.
    pub record: Record,
    pub users: Vec<User>,
    /// The shared drop lists its rows point at, with their items.
    pub references: HashMap<u32, RefItems>,
    /// A gossip menu's texts' and options' extras.
    pub gossip: Option<Box<GossipInfo>>,
    /// A spell list's `creature_spells_scripts` (AI events: `creature_ai_scripts`) steps by
    /// script id (read only).
    pub scripts: HashMap<u32, Vec<String>>,
    /// AI events' extras.
    pub ai: Option<Box<AiInfo>>,
}

/// What the AI events editor reads besides the rows.
#[derive(Clone, Debug, Default)]
pub struct AiInfo {
    /// Condition id → what it checks.
    pub conditions: HashMap<u32, String>,
    /// Event ids free in both DBs for new events: the creature's entry × 100 + 1 … 99 first
    /// (VMaNGOS' habit), then past the highest.
    pub free_ids: Vec<u32>,
}

/// How many free ids [`AiInfo::free_ids`] holds (more than a creature ever has events).
const FREE_EVENT_IDS: usize = 40;

/// Rows in the order the editor shows them: loot by group (shared drop lists last) then item,
/// vendor by slot, trainer by level then spell.
pub fn sort_rows(kind: &ListKind, rows: &mut [crate::history::Row]) {
    let i = |r: &crate::history::Row, c: &str| record::int(r, c);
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
    real: &str,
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
        Layout::Gossip => Some(Box::new(load_gossip(conn, world, real, id, &mut record)?)),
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
        Layout::AiEvents => Some(Box::new(load_ai(conn, world, real, id, &record)?)),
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
fn load_ai(
    conn: &mut Conn,
    world: &str,
    real: &str,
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
    for db in [world, real] {
        if !crate::edits::has_column(conn, db, AI_EVENTS.table, "id")? {
            continue;
        }
        if base + 99 <= u64::from(u32::MAX) {
            let rows: Vec<u32> = conn.exec(
                format!(
                    "SELECT `id` FROM {}.{} WHERE `id` BETWEEN ? AND ?",
                    q(db),
                    q(AI_EVENTS.table)
                ),
                (base + 1, base + 99),
            )?;
            taken.extend(rows);
        }
    }
    if base + 99 <= u64::from(u32::MAX) {
        info.free_ids.extend(
            (base + 1..=base + 99)
                .map(|x| x as u32)
                .filter(|x| !taken.contains(x))
                .take(FREE_EVENT_IDS),
        );
    }
    let next = crate::creatures::next_id(conn, world, real, AI_EVENTS.table, "id")?;
    let more = FREE_EVENT_IDS.saturating_sub(info.free_ids.len()) as u32;
    info.free_ids.extend(next..next.saturating_add(more));
    Ok(info)
}

/// What conditions `ids` check: id → "Quest rewarded (8): 123".
fn condition_texts(
    conn: &mut Conn,
    world: &str,
    ids: &[u32],
) -> Result<HashMap<u32, String>, HistoryError> {
    let mut out = HashMap::new();
    if ids.is_empty() || !crate::edits::has_column(conn, world, "conditions", "type")? {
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
    if ids.is_empty() || !crate::edits::has_column(conn, world, table, "id")? {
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
fn load_in(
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
    rows.extend(crate::history::read_rows(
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
fn load_gossip(
    conn: &mut Conn,
    world: &str,
    real: &str,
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
        next_text: crate::creatures::next_id(conn, world, real, NPC_TEXT, "ID")?,
        next_broadcast: crate::creatures::next_id(conn, world, real, BROADCAST, "entry")?,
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
    if !pois.is_empty() && crate::edits::has_column(conn, world, "points_of_interest", "entry")? {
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
    if kind.key == "reference" {
        let mut out = Vec::new();
        for k in LOOT_KINDS {
            if !crate::edits::has_column(conn, world, k.table, "mincountOrRef")? {
                continue;
            }
            let ids: Vec<u32> = conn.exec(
                format!(
                    "SELECT DISTINCT `entry` FROM {}.{} WHERE `mincountOrRef` = ? ORDER BY `entry`",
                    q(world),
                    q(k.table)
                ),
                (-(id as i64),),
            )?;
            out.extend(ids.into_iter().map(|e| User::List(k.key, e)));
        }
        return Ok(out);
    }
    if kind.key == GO_LOOT.key {
        // Chests (type 3), fishing bobbers (17) and pools (25) naming it in data1.
        return Ok(object_loot_users(conn, world, patch)?
            .remove(&id)
            .unwrap_or_default()
            .into_iter()
            .map(|(e, n)| User::Object(e, n))
            .collect());
    }
    if kind.for_items() {
        // Contents: the item with that entry; a disenchant table: items naming it.
        let column = if kind.key == ITEM_LOOT.key { "entry" } else { "disenchant_id" };
        return Ok(item_users(conn, world, patch, column)?
            .remove(&id)
            .unwrap_or_default()
            .into_iter()
            .map(|(e, n)| User::Item(e, n))
            .collect());
    }
    let column = kind.column.unwrap_or("entry");
    let mut out: Vec<User> = crate::creatures::users_of(conn, world, patch, column, id, 0)?
        .into_iter()
        .map(|(e, n)| User::Creature(e, n))
        .collect();
    if kind.layout == Layout::Gossip {
        // Gameobjects showing it: quest givers (type 2, data3) and goobers (type 10, data19).
        if crate::edits::has_column(conn, world, "gameobject_template", "data19")? {
            let rows: Vec<(u32, Option<String>)> = conn.exec(
                format!(
                    "SELECT `entry`, MAX(`name`) FROM {}.`gameobject_template` WHERE                      (`type` = 2 AND `data3` = ?) OR (`type` = 10 AND `data19` = ?)                      GROUP BY `entry` ORDER BY `entry`",
                    q(world)
                ),
                (id, id),
            )?;
            out.extend(rows.into_iter().map(|(e, n)| User::Object(e, n.unwrap_or_default())));
        }
        // Menus whose options open it.
        let menus: Vec<u32> = conn.exec(
            format!(
                "SELECT DISTINCT `menu_id` FROM {}.`gossip_menu_option` WHERE `option_id` = 1                  AND `action_menu_id` = ? AND `menu_id` <> ? ORDER BY `menu_id`",
                q(world)
            ),
            (id, id),
        )?;
        out.extend(menus.into_iter().map(|m| User::List(GOSSIP.key, m)));
    }
    Ok(out)
}

/// Items by a column's value (`entry` or `disenchant_id`; effective rows), as (entry, name).
fn item_users(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    column: &str,
) -> Result<HashMap<u32, Vec<(u32, String)>>, HistoryError> {
    let mut out: HashMap<u32, Vec<(u32, String)>> = HashMap::new();
    if !crate::edits::has_column(conn, world, "item_template", "disenchant_id")? {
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
fn object_loot_users(
    conn: &mut Conn,
    world: &str,
    patch: u32,
) -> Result<HashMap<u32, Vec<(u32, String)>>, HistoryError> {
    let mut out: HashMap<u32, Vec<(u32, String)>> = HashMap::new();
    if !crate::edits::has_column(conn, world, "gameobject_template", "data1")? {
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
        if d > 0 && crate::go_types::loot_column(t).is_some() {
            out.entry(d as u32).or_default().push((e, n));
        }
    }
    Ok(out)
}

/// The shared drop lists a loot list's rows point at, with their items.
fn references(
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
    if ids.is_empty() || !crate::edits::has_column(conn, world, REFERENCE.table, "entry")? {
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
    if !crate::edits::has_column(conn, world, kind.table, kind.id_column)? {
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
    if kind.layout == Layout::Spells && crate::edits::has_column(conn, world, kind.table, "name")? {
        let rows: Vec<(u32, String)> =
            conn.query(format!("SELECT `entry`, `name` FROM {}.{}", q(world), q(kind.table)))?;
        described.extend(rows);
    }
    // id → user names.
    let mut names: HashMap<u32, Vec<String>> = HashMap::new();
    if kind.key == "reference" {
        for k in LOOT_KINDS {
            if !crate::edits::has_column(conn, world, k.table, "mincountOrRef")? {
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

/// The id a new list of a kind gets: `prefer` when no row has it (in the sandbox or the real
/// world DB; VMaNGOS gives a creature's loot table its entry), else one past the highest.
pub fn next_id(
    conn: &mut Conn,
    world: &str,
    real: &str,
    kind: &ListKind,
    prefer: Option<u32>,
) -> Result<u32, HistoryError> {
    if let Some(p) = prefer.filter(|p| *p != 0) {
        let mut taken = false;
        for db in [world, real] {
            if !crate::edits::has_column(conn, db, kind.table, kind.id_column)? {
                continue;
            }
            let n: Option<u64> = conn.exec_first(
                format!(
                    "SELECT COUNT(*) FROM {}.{} WHERE {} = ?",
                    q(db),
                    q(kind.table),
                    q(kind.id_column)
                ),
                (p,),
            )?;
            taken |= n.unwrap_or(0) > 0;
        }
        if !taken {
            return Ok(p);
        }
    }
    let mut next = crate::creatures::next_id(conn, world, real, kind.table, kind.id_column)?;
    if kind.layout == Layout::Gossip {
        next = next.max(crate::creatures::next_id(conn, world, real, OPTIONS, "menu_id")?);
    }
    Ok(next)
}

/// The items that save `after` over `before` (a new list: every row inserted).
pub fn save_items(
    h: &mut History,
    conn: &mut Conn,
    before: &ListRecord,
    after: &Record,
) -> Result<Vec<Item>, HistoryError> {
    record::diff_record(h, conn, &before.record, after)
}

/// A list edited in place in another editor (a creature's drops and weapons, a chest's loot),
/// saved with its owner in the same history entry.
#[derive(Clone, Debug)]
pub struct AttachedSave {
    /// The list as read (id 0: it has none yet).
    pub before: ListRecord,
    /// Its rows as edited.
    pub after: Record,
    /// Its own copy: the rows go under a new id and only the owner points at it ("Just for
    /// <Name>", or a list it didn't have). Else the list is changed in place, for every user.
    pub own: bool,
    /// The owner's template row that names it.
    pub row: usize,
    /// The owner's column naming it (`loot_id`, a chest's `data1`).
    pub column: &'static str,
    pub owner: crate::list_editor::Owner,
    pub entry: u32,
    /// A list opened inside another (a menu an option opens, a shared drop list a loot row
    /// rolls): that list's (kind key, id). Its own copy is pointed at from there, not from the
    /// owner's row. Nested lists come before their parents in the slice.
    pub parent: Option<(&'static str, u32)>,
}

/// The column an own list "by entry" is named by (an item's contents: `item_loot_template`
/// rows under the item's own entry). Nothing points at it, so Save never repoints it.
pub const BY_ENTRY: &str = "entry";

/// The items that save the lists edited in place, pointing the owner's row (in `after`, table
/// `template`) at what they became: an own copy gets the next free id (the owner's entry when
/// free, as VMaNGOS does for loot); a list left with no rows that only the owner used is let go
/// (its id back to 0). The caller adds the owner's own items after these.
#[allow(clippy::too_many_arguments)]
pub fn save_attached(
    h: &mut History,
    conn: &mut Conn,
    world: &str,
    real: &str,
    _patch: u32,
    template: &str,
    after: &mut Record,
    lists: &[AttachedSave],
) -> Result<Vec<Item>, HistoryError> {
    let mut items = Vec::new();
    let mut lists: Vec<AttachedSave> = lists.to_vec();
    // Ids handed out in this save, by table: two copies never take the same one.
    let mut handed: HashMap<&'static str, u32> = HashMap::new();
    for n in 0..lists.len() {
        let a = lists[n].clone();
        let kind = a.before.kind;
        let empty = owned_parts(kind).iter().all(|(t, _)| a.after.rows(t).is_empty());
        let point = |after: &mut Record, id: u32| {
            if a.column == BY_ENTRY || a.parent.is_some() {
                return;
            }
            if let Some(r) = after.rows_mut(template).get_mut(a.row) {
                record::set_int(r, a.column, id as i64);
            }
        };
        if a.own {
            if empty {
                point(after, 0);
                continue;
            }
            // Loot takes the owner's entry when free, a spell list entry × 10 (VMaNGOS'
            // habits); the rest are numbered on their own.
            let prefer = match kind.layout {
                Layout::Loot if kind.key != DISENCHANT.key && a.parent.is_none() => Some(a.entry),
                Layout::Spells => a.entry.checked_mul(10),
                _ => None,
            };
            let mut id = next_id(conn, world, real, kind, prefer)?;
            if let Some(last) = handed.get(kind.table) {
                if id <= *last {
                    id = last + 1;
                }
            }
            handed.insert(kind.table, id);
            // Its rows under the new id; the texts a gossip menu shows (npc_text,
            // broadcast_text) stay where they are, saved as edited.
            let mut before = a.before.record.clone();
            let mut rec = a.after.clone();
            for (t, c) in owned_parts(kind) {
                before.rows_mut(t).clear();
                for r in rec.rows_mut(t) {
                    record::set_int(r, c, id as i64);
                }
            }
            items.extend(record::diff_record(h, conn, &before, &rec)?);
            point(after, id);
            if let Some(parent) = a.parent {
                // The list it's inside points at the copy now.
                if let Some(p) = lists[n + 1..]
                    .iter_mut()
                    .find(|p| p.before.kind.key == parent.0 && p.before.id == parent.1)
                {
                    repoint(&mut p.after, p.before.kind, kind, a.before.id, id);
                }
            }
        } else {
            if a.after.parts == a.before.record.parts {
                continue;
            }
            items.extend(save_items(h, conn, &a.before, &a.after)?);
            let alone = a.before.users.iter().all(|u| u.is(a.owner, a.entry));
            if empty && alone {
                point(after, 0);
            }
        }
    }
    Ok(items)
}

/// Points a list's rows (`rec`, of kind `parent`) that name list `old` of kind `child` at
/// `new`: a menu's options opening it, a loot table's rows rolling it.
pub fn repoint(rec: &mut Record, parent: &ListKind, child: &ListKind, old: u32, new: u32) {
    if child.layout == Layout::Gossip {
        for r in rec.rows_mut(OPTIONS) {
            if int(r, "action_menu_id") == old as i64 {
                record::set_int(r, "action_menu_id", new as i64);
            }
        }
    } else if child.key == REFERENCE.key {
        for r in rec.rows_mut(parent.table) {
            if int(r, "mincountOrRef") == -(old as i64) {
                record::set_int(r, "mincountOrRef", -(new as i64));
                record::set_int(r, "item", new as i64);
            }
        }
    }
}

/// "Same as" another creature's own vendor items or trainer spells: on Save its rows move into
/// a new shared list (`shared`, e.g. `npc_vendor_template`) and both creatures point at it, in
/// the same history entry (Jacob's choice).
#[derive(Clone, Debug)]
pub struct Promote {
    /// The kind of its own rows (`VENDOR`, `TRAINER`).
    pub own: &'static ListKind,
    /// The shared kind they become (`VENDOR_TEMPLATE`, `TRAINER_TEMPLATE`).
    pub shared: &'static ListKind,
    /// The creature whose own rows they are.
    pub from: u32,
    /// The saving creature's template row to point at the new list.
    pub row: usize,
}

/// The items for each [`Promote`]: the new shared list's rows, the other creature's own rows
/// gone, every one of its `creature_template` rows pointed at the new list, and the saving
/// creature's row (in `after`) too. Refused when the other creature already uses a shared list
/// of that kind (a creature names only one).
#[allow(clippy::too_many_arguments)]
pub fn save_promotes(
    h: &mut History,
    conn: &mut Conn,
    world: &str,
    real: &str,
    patch: u32,
    template: &str,
    after: &mut Record,
    promotes: &[Promote],
) -> Result<Vec<Item>, HistoryError> {
    let mut items = Vec::new();
    for p in promotes {
        let column = p.shared.column.expect("a shared list the template names");
        let theirs = record::load(conn, world, &[(template, "entry", Value::from(p.from))])?;
        let name = theirs
            .rows(template)
            .last()
            .map(|r| record::text(r, "name"))
            .unwrap_or_else(|| format!("creature {}", p.from));
        if theirs.rows(template).iter().any(|r| int(r, column) != 0) {
            return Err(HistoryError::Other(format!(
                "{name} already uses a shared {} as well as its own; pick that one instead",
                p.shared.noun
            )));
        }
        let own = load(conn, world, real, patch, p.own, p.from)?;
        if own.record.rows(p.own.table).is_empty() {
            return Err(HistoryError::Other(format!("{name} has no {} any more", p.own.title.to_lowercase())));
        }
        let id = next_id(conn, world, real, p.shared, None)?;
        let fresh = load(conn, world, real, patch, p.shared, id)?;
        let mut rec = fresh.record.clone();
        *rec.rows_mut(p.shared.table) = own
            .record
            .rows(p.own.table)
            .iter()
            .cloned()
            .map(|mut r| {
                record::set_int(&mut r, p.shared.id_column, id as i64);
                r
            })
            .collect();
        items.extend(save_items(h, conn, &fresh, &rec)?);
        let mut gone = own.record.clone();
        gone.rows_mut(p.own.table).clear();
        items.extend(save_items(h, conn, &own, &gone)?);
        let mut pointed = theirs.clone();
        for r in pointed.rows_mut(template) {
            record::set_int(r, column, id as i64);
        }
        items.extend(record::diff_record(h, conn, &theirs, &pointed)?);
        if let Some(r) = after.rows_mut(template).get_mut(p.row) {
            record::set_int(r, column, id as i64);
        }
    }
    Ok(items)
}

/// Why a list can't be saved yet: a row with nothing picked, or the same key twice.
pub fn blocker(kind: &ListKind, rows: &[crate::history::Row]) -> Option<String> {
    let i = |r: &crate::history::Row, c: &str| record::int(r, c);
    let (key, unique): (&str, &[&str]) = match kind.layout {
        Layout::Loot => ("item", &["item", "groupid", "patch_min", "patch_max"]),
        Layout::Vendor => ("item", &["item"]),
        Layout::Trainer => ("spell", &["spell", "build_max"]),
        Layout::Equipment => ("item1", &["item1", "item2", "item3"]),
        // The list editor checks these itself.
        Layout::Gossip | Layout::Spells | Layout::AiEvents => return None,
    };
    for r in rows {
        let empty = match kind.layout {
            Layout::Loot => i(r, "item") == 0 && i(r, "mincountOrRef") >= 0,
            Layout::Equipment => (1..=3).all(|n| i(r, &format!("item{n}")) == 0),
            _ => i(r, key) == 0,
        };
        if empty {
            return Some(format!(
                "Pick the {} in the empty row",
                if kind.layout == Layout::Trainer { "spell" } else { "item" }
            ));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for r in rows {
        let k: Vec<i64> = unique.iter().map(|c| i(r, c)).collect();
        if !seen.insert(k) {
            return Some(match kind.layout {
                Layout::Loot => "The same item is in one group twice".into(),
                Layout::Equipment => "The same weapons are in the set twice".into(),
                Layout::Trainer => "The same spell is in the list twice".into(),
                Layout::Vendor => "The same item is in the list twice".into(),
                Layout::Gossip | Layout::Spells | Layout::AiEvents => String::new(),
            });
        }
    }
    None
}

#[cfg(test)]
mod db_tests {
    use super::*;

    #[test]
    fn a_user_is_its_owner_only() {
        use crate::list_editor::Owner;
        let chest = User::Object(2843, "Battered Chest".into());
        assert!(chest.is(Owner::Object, 2843));
        assert!(!chest.is(Owner::Creature, 2843), "a creature with the same entry is another");
        assert!(!chest.is(Owner::Object, 2844));
        assert!(!User::List("reference", 2843).is(Owner::Object, 2843));
    }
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

    /// A loot table's users and index, an edit, a copy to a new table, and trainer rows matched
    /// by their unique key (the table has no primary key).
    #[test]
    fn lists_load_index_save_and_copy() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_liw_{n}");
        let real = format!("forge_test_lir_{n}");
        let meta = format!("forge_test_lim_{n}");
        let root = crate::store::tests::temp_dir("lists");
        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        for db in [&world, &real] {
            c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            let w = q(db);
            for sql in [
                format!(
                    "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                     DEFAULT '', `loot_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`creature_loot_template` (`entry` MEDIUMINT UNSIGNED NOT \
                     NULL DEFAULT 0, `item` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `ChanceOrQuestChance` FLOAT NOT NULL DEFAULT 100, `groupid` TINYINT UNSIGNED \
                     NOT NULL DEFAULT 0, `mincountOrRef` MEDIUMINT NOT NULL DEFAULT 1, `maxcount` \
                     TINYINT UNSIGNED NOT NULL DEFAULT 1, `patch_min` TINYINT UNSIGNED NOT NULL \
                     DEFAULT 0, `patch_max` TINYINT UNSIGNED NOT NULL DEFAULT 10, PRIMARY KEY \
                     (`entry`, `item`, `groupid`, `patch_min`, `patch_max`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`reference_loot_template` LIKE {w}.`creature_loot_template`"
                ),
                format!(
                    "CREATE TABLE {w}.`npc_trainer` (`entry` MEDIUMINT UNSIGNED NOT NULL DEFAULT \
                     0, `spell` SMALLINT UNSIGNED NOT NULL DEFAULT 0, `spellcost` INT UNSIGNED NOT \
                     NULL DEFAULT 0, `build_max` SMALLINT UNSIGNED NOT NULL DEFAULT 5875, UNIQUE \
                     KEY `entry_spell` (`entry`, `spell`, `build_max`)) ENGINE=MyISAM"
                ),
            ] {
                c.query_drop(sql).unwrap();
            }
        }
        let w = q(&world);
        for sql in [
            format!(
                "INSERT INTO {w}.`creature_template` (`entry`, `name`, `loot_id`) VALUES \
                 (448, 'Hogger', 448), (99, 'Gnoll', 448)"
            ),
            format!(
                "INSERT INTO {w}.`creature_loot_template` (`entry`, `item`, `mincountOrRef`) \
                 VALUES (448, 1, 1), (448, 24000, -24000)"
            ),
            format!("INSERT INTO {w}.`reference_loot_template` (`entry`, `item`) VALUES (24000, 5)"),
            format!("INSERT INTO {w}.`npc_trainer` VALUES (448, 10, 100, 5875)"),
        ] {
            c.query_drop(sql).unwrap();
        }
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();

        let loot = load(&mut c, &world, &real, 10, &LOOT, 448).unwrap();
        assert_eq!(loot.record.rows(LOOT.table).len(), 2);
        assert_eq!(
            loot.users,
            vec![User::Creature(99, "Gnoll".into()), User::Creature(448, "Hogger".into())]
        );
        assert_eq!(loot.references.get(&24000).map(Vec::len), Some(1));
        let idx = index(&mut c, &world, 10, &LOOT).unwrap();
        assert_eq!((idx[0].id, idx[0].rows, idx[0].users), (448, 2, 2));
        let refs = users(&mut c, &world, 10, &REFERENCE, 24000).unwrap();
        assert_eq!(refs, vec![User::List("loot", 448)]);

        // Edit: one more item, quest only.
        let mut after = loot.record.clone();
        let mut row = after.new_row(LOOT.table, &[("entry", 448), ("item", 7)]).unwrap();
        record::set_float(&mut row, "ChanceOrQuestChance", -25.0);
        after.rows_mut(LOOT.table).push(row);
        assert!(blocker(&LOOT, after.rows(LOOT.table)).is_none());
        let items = save_items(&mut h, &mut c, &loot, &after).unwrap();
        assert_eq!(items.len(), 1);
        h.record(&mut c, "Edit loot table 448", None, &items).unwrap();

        // Copy to a new table: every row under the next free id; 448 stays.
        assert_eq!(next_id(&mut c, &world, &real, &LOOT, Some(448)).unwrap(), 449);
        assert_eq!(next_id(&mut c, &world, &real, &LOOT, Some(99)).unwrap(), 99);
        let id = next_id(&mut c, &world, &real, &LOOT, None).unwrap();
        assert_eq!(id, 449);
        let saved = load(&mut c, &world, &real, 10, &LOOT, 448).unwrap();
        let mut empty = saved.clone();
        empty.id = id;
        empty.record.rows_mut(LOOT.table).clear();
        let mut copy = saved.record.clone();
        for r in copy.rows_mut(LOOT.table) {
            record::set_int(r, "entry", id as i64);
        }
        let items = save_items(&mut h, &mut c, &empty, &copy).unwrap();
        assert_eq!(items.len(), 3);
        h.record(&mut c, "Copy loot table 448 to 449", None, &items).unwrap();
        assert_eq!(load(&mut c, &world, &real, 10, &LOOT, 449).unwrap().record.rows(LOOT.table).len(), 3);
        assert_eq!(load(&mut c, &world, &real, 10, &LOOT, 448).unwrap().record.rows(LOOT.table).len(), 3);

        // Trainer: the cost changes in place, matched by the unique key.
        let tr = load(&mut c, &world, &real, 10, &TRAINER, 448).unwrap();
        let mut after = tr.record.clone();
        record::set_int(&mut after.rows_mut(TRAINER.table)[0], "spellcost", 250);
        let items = save_items(&mut h, &mut c, &tr, &after).unwrap();
        assert!(matches!(&items[..], [Item::Row { before: Some(_), after: Some(_), .. }]));
        h.record(&mut c, "Edit trainer spells of Hogger", None, &items).unwrap();
        let tr = load(&mut c, &world, &real, 10, &TRAINER, 448).unwrap();
        assert_eq!(record::int(&tr.record.rows(TRAINER.table)[0], "spellcost"), 250);

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    /// A gossip menu: its texts and options load with who else uses them; a new menu seeded
    /// with a greeting and an option saves as one entry and reads back.
    #[test]
    fn gossip_menus_load_and_new_ones_save() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_gow_{n}");
        let real = format!("forge_test_gor_{n}");
        let meta = format!("forge_test_gom_{n}");
        let root = crate::store::tests::temp_dir("gossip");
        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        for db in [&world, &real] {
            c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            let w = q(db);
            let slots: String = (0..8)
                .map(|k| {
                    format!(
                        ", `BroadcastTextID{k}` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                         `Probability{k}` FLOAT NOT NULL DEFAULT 0"
                    )
                })
                .collect();
            for sql in [
                format!(
                    "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                     DEFAULT '', `gossip_menu_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`gossip_menu` (`entry` SMALLINT UNSIGNED NOT NULL DEFAULT \
                     0, `text_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `script_id` MEDIUMINT \
                     UNSIGNED NOT NULL DEFAULT 0, `condition_id` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, PRIMARY KEY (`entry`, `text_id`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`gossip_menu_option` (`menu_id` SMALLINT UNSIGNED NOT NULL \
                     DEFAULT 0, `id` SMALLINT UNSIGNED NOT NULL DEFAULT 0, `option_icon` \
                     MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `option_text` TEXT, \
                     `option_broadcast_text` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `option_id` \
                     TINYINT UNSIGNED NOT NULL DEFAULT 0, `npc_option_npcflag` INT UNSIGNED NOT \
                     NULL DEFAULT 0, `action_menu_id` MEDIUMINT NOT NULL DEFAULT 0, \
                     `action_poi_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `action_script_id` \
                     MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `box_broadcast_text` MEDIUMINT \
                     UNSIGNED NOT NULL DEFAULT 0, `condition_id` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, PRIMARY KEY (`menu_id`, `id`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`npc_text` (`ID` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0\
                     {slots}, PRIMARY KEY (`ID`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`broadcast_text` (`entry` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `male_text` LONGTEXT, `female_text` LONGTEXT, PRIMARY KEY \
                     (`entry`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`gossip_scripts` (`id` INT UNSIGNED NOT NULL DEFAULT 0, \
                     `delay` INT UNSIGNED NOT NULL DEFAULT 0, `command` TINYINT UNSIGNED NOT NULL \
                     DEFAULT 0, `dataint` INT NOT NULL DEFAULT 0, `dataint2` INT NOT NULL DEFAULT \
                     0, `dataint3` INT NOT NULL DEFAULT 0, `dataint4` INT NOT NULL DEFAULT 0, \
                     `comments` VARCHAR(255) NOT NULL DEFAULT '') ENGINE=MyISAM"
                ),
            ] {
                c.query_drop(sql).unwrap();
            }
        }
        let w = q(&world);
        for sql in [
            format!(
                "INSERT INTO {w}.`creature_template` (`entry`, `name`, `gossip_menu_id`) VALUES \
                 (328, 'Zaldimar', 1)"
            ),
            format!("INSERT INTO {w}.`gossip_menu` (`entry`, `text_id`) VALUES (1, 538), (2, 538)"),
            format!(
                "INSERT INTO {w}.`gossip_menu_option` (`menu_id`, `id`, `option_broadcast_text`, \
                 `option_id`, `npc_option_npcflag`, `action_menu_id`) VALUES (1, 0, 101, 1, 1, 2)"
            ),
            format!(
                "INSERT INTO {w}.`npc_text` (`ID`, `BroadcastTextID0`, `Probability0`) VALUES \
                 (538, 100, 1)"
            ),
            format!(
                "INSERT INTO {w}.`broadcast_text` (`entry`, `male_text`) VALUES (100, 'Hello'), \
                 (101, 'Teach me')"
            ),
            format!("INSERT INTO {w}.`gossip_scripts` (`id`, `command`, `dataint`) VALUES (5, 0, 101)"),
        ] {
            c.query_drop(sql).unwrap();
        }
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();

        let menu = load(&mut c, &world, &real, 10, &GOSSIP, 1).unwrap();
        let g = menu.gossip.as_deref().unwrap();
        assert_eq!(menu.record.rows(OPTIONS).len(), 1);
        assert_eq!(menu.record.rows(NPC_TEXT).len(), 1);
        assert_eq!(menu.record.rows(BROADCAST).len(), 2);
        assert_eq!(g.text_others.get(&538), Some(&vec![2]));
        assert_eq!(g.broadcast_others.get(&101), Some(&1), "the script's line");
        assert_eq!(g.broadcast_others.get(&100), None);
        assert_eq!((g.next_text, g.next_broadcast), (539, 102));
        assert_eq!(menu.users, vec![User::Creature(328, "Zaldimar".into())]);
        let two = load(&mut c, &world, &real, 10, &GOSSIP, 2).unwrap();
        assert_eq!(two.users, vec![User::List("gossip", 1)]);

        // A new menu: one greeting (a new npc_text and broadcast text) and "Goodbye.".
        let id = next_id(&mut c, &world, &real, &GOSSIP, None).unwrap();
        assert_eq!(id, 3);
        let fresh = load(&mut c, &world, &real, 10, &GOSSIP, id).unwrap();
        let mut after = fresh.record.clone();
        let mut alloc = crate::list_gossip::Alloc::from(fresh.gossip.as_deref().unwrap());
        crate::list_gossip::seed(&mut after, id, &mut alloc);
        assert!(crate::list_gossip::blocker(&after).is_none());
        let items = save_items(&mut h, &mut c, &fresh, &after).unwrap();
        assert_eq!(items.len(), 4, "{items:?}");
        h.record(&mut c, "Add gossip menu 3", None, &items).unwrap();
        let saved = load(&mut c, &world, &real, 10, &GOSSIP, id).unwrap();
        assert_eq!(saved.record.rows(GOSSIP.table).len(), 1);
        assert_eq!(record::int(&saved.record.rows(GOSSIP.table)[0], "text_id"), 539);
        assert_eq!(record::text(&saved.record.rows(OPTIONS)[0], "option_text"), "Goodbye.");
        assert_eq!(record::text(&saved.record.rows(BROADCAST)[0], "male_text"), "Greetings, $N.");

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    /// A spell list: one row of 8 slots; it loads with its users and scripts, counts its spells,
    /// and a new list saves as one row.
    #[test]
    fn spell_lists_load_count_and_save() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_spw_{n}");
        let real = format!("forge_test_spr_{n}");
        let meta = format!("forge_test_spm_{n}");
        let root = crate::store::tests::temp_dir("spells");
        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        let slots: String = (1..=SPELL_SLOTS)
            .map(|k| {
                format!(
                    ", `spellId_{k}` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `probability_{k}` \
                     TINYINT UNSIGNED NOT NULL DEFAULT 100, `castTarget_{k}` TINYINT UNSIGNED \
                     NOT NULL DEFAULT 1, `targetParam1_{k}` INT UNSIGNED NOT NULL DEFAULT 0, \
                     `targetParam2_{k}` INT UNSIGNED NOT NULL DEFAULT 0, `castFlags_{k}` \
                     SMALLINT UNSIGNED NOT NULL DEFAULT 0, `delayInitialMin_{k}` SMALLINT \
                     UNSIGNED NOT NULL DEFAULT 0, `delayInitialMax_{k}` SMALLINT UNSIGNED NOT \
                     NULL DEFAULT 0, `delayRepeatMin_{k}` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                     `delayRepeatMax_{k}` SMALLINT UNSIGNED NOT NULL DEFAULT 0, `scriptId_{k}` \
                     INT UNSIGNED NOT NULL DEFAULT 0"
                )
            })
            .collect();
        for db in [&world, &real] {
            c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            let w = q(db);
            for sql in [
                format!(
                    "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                     DEFAULT '', `spell_list_id` INT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`creature_spells` (`entry` INT UNSIGNED NOT NULL, `name` \
                     VARCHAR(255) NOT NULL DEFAULT ''{slots}, PRIMARY KEY (`entry`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`creature_spells_scripts` (`id` INT UNSIGNED NOT NULL \
                     DEFAULT 0, `delay` INT UNSIGNED NOT NULL DEFAULT 0, `command` INT UNSIGNED \
                     NOT NULL DEFAULT 0, `comments` VARCHAR(255) NOT NULL DEFAULT '') \
                     ENGINE=MyISAM"
                ),
            ] {
                c.query_drop(sql).unwrap();
            }
        }
        let w = q(&world);
        for sql in [
            format!(
                "INSERT INTO {w}.`creature_template` (`entry`, `name`, `spell_list_id`) VALUES \
                 (448, 'Hogger', 4480), (99, 'Gnoll', 0)"
            ),
            // Two spells; the other slots empty as in the data (chance 0, target 0).
            format!(
                "INSERT INTO {w}.`creature_spells` (`entry`, `name`, `spellId_1`, `scriptId_1`, \
                 `spellId_2`, `delayRepeatMin_2`, `delayRepeatMax_2`{}) VALUES (4480, \
                 'Hogger', 6268, 7, 8040, 10, 15{})",
                (3..=SPELL_SLOTS)
                    .map(|k| format!(", `probability_{k}`, `castTarget_{k}`"))
                    .collect::<String>(),
                ", 0, 0".repeat(SPELL_SLOTS - 2)
            ),
            format!(
                "INSERT INTO {w}.`creature_spells_scripts` VALUES (7, 0, 0, 'Hogger yells')"
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();

        let l = load(&mut c, &world, &real, 10, &SPELLS, 4480).unwrap();
        assert_eq!(l.users, vec![User::Creature(448, "Hogger".into())]);
        assert_eq!(l.scripts.get(&7).map(Vec::len), Some(1));
        assert_eq!(index(&mut c, &world, 10, &SPELLS).unwrap().iter().find(|x| x.id == 4480).map_or(0, |x| x.rows), 2);
        let idx = index(&mut c, &world, 10, &SPELLS).unwrap();
        assert_eq!((idx[0].id, idx[0].rows), (4480, 2));
        assert!(crate::list_spells::blocker(&l.record).is_none());

        // A repeat timer backwards blocks; then the second spell's chance changes.
        let mut after = l.record.clone();
        record::set_int(&mut after.rows_mut(SPELLS.table)[0], "delayRepeatMin_2", 20);
        assert!(crate::list_spells::blocker(&after).is_some());
        let row = &mut after.rows_mut(SPELLS.table)[0];
        record::set_int(row, "delayRepeatMin_2", 10);
        record::set_int(row, "probability_2", 50);
        let items = save_items(&mut h, &mut c, &l, &after).unwrap();
        assert_eq!(items.len(), 1);
        h.record(&mut c, "Edit spell list 4480", None, &items).unwrap();
        let l = load(&mut c, &world, &real, 10, &SPELLS, 4480).unwrap();
        assert_eq!(record::int(&l.record.rows(SPELLS.table)[0], "probability_2"), 50);

        // A new list for the Gnoll takes entry × 10 and saves as one row.
        let id = next_id(&mut c, &world, &real, &SPELLS, Some(990)).unwrap();
        assert_eq!(id, 990);
        assert_eq!(next_id(&mut c, &world, &real, &SPELLS, Some(4480)).unwrap(), 4481);
        let empty = load(&mut c, &world, &real, 10, &SPELLS, id).unwrap();
        let mut new = empty.record.clone();
        let mut row = new.new_row(SPELLS.table, &[("entry", id as i64)]).unwrap();
        record::set_int(&mut row, "spellId_1", 133);
        new.rows_mut(SPELLS.table).push(row);
        let items = save_items(&mut h, &mut c, &empty, &new).unwrap();
        h.record(&mut c, "Add spell list 990", None, &items).unwrap();
        assert_eq!(index(&mut c, &world, 10, &SPELLS).unwrap().iter().find(|x| x.id == 990).map_or(0, |x| x.rows), 1);

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    /// AI events: a creature's rows by `creature_id` with their scripts and conditions; free
    /// event ids start at entry × 100; a new event saves as one row.
    #[test]
    fn ai_events_load_and_a_new_one_saves() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_aiw_{n}");
        let real = format!("forge_test_air_{n}");
        let meta = format!("forge_test_aim_{n}");
        let root = crate::store::tests::temp_dir("ai");
        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        for db in [&world, &real] {
            c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            let w = q(db);
            for sql in [
                format!(
                    "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                     DEFAULT '', PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`creature_ai_events` (`id` INT UNSIGNED NOT NULL \
                     AUTO_INCREMENT, `creature_id` INT UNSIGNED NOT NULL DEFAULT 0, \
                     `condition_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `event_type` TINYINT \
                     UNSIGNED NOT NULL DEFAULT 0, `event_inverse_phase_mask` INT NOT NULL \
                     DEFAULT 0, `event_chance` TINYINT UNSIGNED NOT NULL DEFAULT 100, \
                     `event_flags` INT UNSIGNED NOT NULL DEFAULT 0, `event_param1` INT NOT NULL \
                     DEFAULT 0, `event_param2` INT NOT NULL DEFAULT 0, `event_param3` INT NOT \
                     NULL DEFAULT 0, `event_param4` INT NOT NULL DEFAULT 0, `action1_script` INT \
                     UNSIGNED NOT NULL DEFAULT 0, `action2_script` INT UNSIGNED NOT NULL DEFAULT \
                     0, `action3_script` INT UNSIGNED NOT NULL DEFAULT 0, `comment` VARCHAR(255) \
                     NOT NULL DEFAULT '', PRIMARY KEY (`id`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`creature_ai_scripts` (`id` INT UNSIGNED NOT NULL DEFAULT \
                     0, `delay` INT UNSIGNED NOT NULL DEFAULT 0, `command` INT UNSIGNED NOT NULL \
                     DEFAULT 0, `comments` VARCHAR(255) NOT NULL DEFAULT '') ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`conditions` (`condition_entry` MEDIUMINT UNSIGNED NOT NULL, \
                     `type` TINYINT NOT NULL DEFAULT 0, `value1` INT NOT NULL DEFAULT 0, `value2` \
                     INT NOT NULL DEFAULT 0, `value3` INT NOT NULL DEFAULT 0, `value4` INT NOT \
                     NULL DEFAULT 0, PRIMARY KEY (`condition_entry`)) ENGINE=MyISAM"
                ),
            ] {
                c.query_drop(sql).unwrap();
            }
        }
        let w = q(&world);
        for sql in [
            format!("INSERT INTO {w}.`creature_template` (`entry`, `name`) VALUES (448, 'Hogger')"),
            format!(
                "INSERT INTO {w}.`creature_ai_events` (`id`, `creature_id`, `condition_id`, \
                 `event_type`, `event_flags`, `event_param1`, `action1_script`, `comment`) VALUES \
                 (44801, 448, 5, 2, 0, 30, 44801, 'Hogger - Yell at 30% HP'), \
                 (44802, 448, 0, 4, 0, 0, 44802, 'Hogger - Aggro')"
            ),
            format!("INSERT INTO {w}.`creature_ai_scripts` VALUES (44801, 0, 0, 'yell')"),
            format!("INSERT INTO {w}.`conditions` VALUES (5, 8, 123, 0, 0, 0)"),
        ] {
            c.query_drop(sql).unwrap();
        }
        // The real DB holds 44803 (a sandbox may lag): it isn't handed out.
        c.query_drop(format!(
            "INSERT INTO {}.`creature_ai_events` (`id`, `creature_id`) VALUES (44803, 448)",
            q(&real)
        ))
        .unwrap();
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();

        let l = load(&mut c, &world, &real, 10, &AI_EVENTS, 448).unwrap();
        assert_eq!(l.record.rows(AI_EVENTS.table).len(), 2);
        assert_eq!(l.users, vec![User::Creature(448, "Hogger".into())]);
        assert_eq!(l.scripts.get(&44801).map(Vec::len), Some(1));
        let ai = l.ai.as_ref().unwrap();
        assert!(ai.conditions.get(&5).is_some_and(|t| t.contains("123")));
        assert_eq!(&ai.free_ids[..2], &[44804, 44805]);
        assert_eq!(index(&mut c, &world, 10, &AI_EVENTS).unwrap().iter().find(|x| x.id == 448).map_or(0, |x| x.rows), 2);
        let idx = index(&mut c, &world, 10, &AI_EVENTS).unwrap();
        assert_eq!((idx[0].id, idx[0].rows), (448, 2));
        assert!(crate::list_ai::blocker(&l.record).is_none());

        // A new event: blocked until it has a script.
        let mut after = l.record.clone();
        let mut row = after
            .new_row(AI_EVENTS.table, &[("id", 44804), ("creature_id", 448), ("event_type", 6)])
            .unwrap();
        after.rows_mut(AI_EVENTS.table).push(row.clone());
        assert!(crate::list_ai::blocker(&after).is_some());
        record::set_int(&mut row, "action1_script", 44801);
        *after.rows_mut(AI_EVENTS.table).last_mut().unwrap() = row;
        assert!(crate::list_ai::blocker(&after).is_none());
        let items = save_items(&mut h, &mut c, &l, &after).unwrap();
        assert_eq!(items.len(), 1);
        h.record(&mut c, "Edit AI events of Hogger (448)", None, &items).unwrap();
        assert_eq!(index(&mut c, &world, 10, &AI_EVENTS).unwrap().iter().find(|x| x.id == 448).map_or(0, |x| x.rows), 3);

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    /// Object loot tables: their users are the chests (by type and data1, effective rows), the
    /// index names them, and a shared drop list they roll counts them as users.
    #[test]
    fn object_loot_tables_are_used_by_objects() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_olw_{n}");
        c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
        c.query_drop(format!("CREATE DATABASE {}", q(&world))).unwrap();
        let w = q(&world);
        for sql in [
            format!(
                "CREATE TABLE {w}.`gameobject_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `type` TINYINT UNSIGNED NOT NULL \
                 DEFAULT 0, `name` VARCHAR(100) NOT NULL DEFAULT '', `data1` INT NOT NULL DEFAULT \
                 0, PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ),
            format!(
                "CREATE TABLE {w}.`gameobject_loot_template` (`entry` MEDIUMINT UNSIGNED NOT \
                 NULL DEFAULT 0, `item` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                 `ChanceOrQuestChance` FLOAT NOT NULL DEFAULT 100, `groupid` TINYINT UNSIGNED \
                 NOT NULL DEFAULT 0, `mincountOrRef` MEDIUMINT NOT NULL DEFAULT 1, `maxcount` \
                 TINYINT UNSIGNED NOT NULL DEFAULT 1, `patch_min` TINYINT UNSIGNED NOT NULL \
                 DEFAULT 0, `patch_max` TINYINT UNSIGNED NOT NULL DEFAULT 10, PRIMARY KEY \
                 (`entry`, `item`, `groupid`, `patch_min`, `patch_max`)) ENGINE=MyISAM"
            ),
            format!("CREATE TABLE {w}.`reference_loot_template` LIKE {w}.`gameobject_loot_template`"),
            // Two chests share table 2264; a door's data1 (its lock) isn't a loot table; an
            // old patch row of 77 used 2264 but its effective row uses 9.
            format!(
                "INSERT INTO {w}.`gameobject_template` VALUES (75, 0, 3, 'Chest', 2264), \
                 (76, 0, 3, 'Crate', 2264), (80, 0, 0, 'Door', 2264), (77, 0, 3, 'Old', 2264), \
                 (77, 5, 3, 'Old', 9)"
            ),
            format!(
                "INSERT INTO {w}.`gameobject_loot_template` (`entry`, `item`, `mincountOrRef`) \
                 VALUES (2264, 1, 1), (2264, 24000, -24000)"
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
        let users = users(&mut c, &world, 10, &GO_LOOT, 2264).unwrap();
        assert_eq!(
            users,
            vec![User::Object(75, "Chest".into()), User::Object(76, "Crate".into())]
        );
        let idx = index(&mut c, &world, 10, &GO_LOOT).unwrap();
        assert_eq!((idx[0].id, idx[0].rows, idx[0].users), (2264, 2, 2));
        let refs = super::users(&mut c, &world, 10, &REFERENCE, 24000).unwrap();
        assert_eq!(refs, vec![User::List("go_loot", 2264)]);
        c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(&world))).unwrap();
    }
}

// ---------------------------------------------------------------------------------------------
// Names forge gives shared lists (`forge_meta.list_names`), by (kind key, id).

/// Every name, by (kind key, id).
pub fn list_names(conn: &mut Conn, meta: &str) -> Result<HashMap<(String, u32), String>, HistoryError> {
    crate::history::assert_forge_db(meta)?;
    let rows: Vec<(String, u32, String)> =
        conn.query(format!("SELECT `kind`, `id`, `name` FROM {}.`list_names`", q(meta)))?;
    Ok(rows.into_iter().map(|(k, id, n)| ((k, id), n)).collect())
}

/// Name a list (an empty name takes its name away).
pub fn set_list_name(
    conn: &mut Conn,
    meta: &str,
    kind: &str,
    id: u32,
    name: &str,
) -> Result<(), HistoryError> {
    crate::history::assert_forge_db(meta)?;
    let name = name.trim();
    if name.is_empty() {
        conn.exec_drop(
            format!("DELETE FROM {}.`list_names` WHERE `kind` = ? AND `id` = ?", q(meta)),
            (kind, id),
        )?;
    } else {
        let name: String = name.chars().take(255).collect();
        conn.exec_drop(
            format!(
                "INSERT INTO {}.`list_names` (`kind`, `id`, `name`) VALUES (?, ?, ?) \
                 ON DUPLICATE KEY UPDATE `name` = VALUES(`name`)",
                q(meta)
            ),
            (kind, id, name),
        )?;
    }
    Ok(())
}

/// What a list is called: its name, else "Shared drop list 4000".
pub fn list_title(names: &HashMap<(String, u32), String>, kind: &ListKind, id: u32) -> String {
    names
        .get(&(kind.key.to_string(), id))
        .cloned()
        .unwrap_or_else(|| format!("{} {id}", kind.title))
}
