//! Creature templates for the creature editor ([`crate::creature_editor`]): the list, one
//! template with the rows that belong to it, saving the edits, and new creatures.
//!
//! A creature's record is every `creature_template` patch row of its entry, its translations
//! (`locales_creature`) and reputation on kill (`creature_onkill_reputation`). The lists it names
//! (loot, equipment, vendor and trainer lists) are edited on their own, in the list editor
//! ([`crate::lists`]): the creature only holds their ids.
//!
//! The quests it starts and ends are read alongside, read only: the quest editor owns those rows.

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::history::{q, History, HistoryError, Item, Row};
use crate::record::{self, Record};

pub(crate) const TEMPLATE: &str = "creature_template";

/// The tables a creature's record reads by its entry, and the column holding it.
pub const CREATURE_PARTS: &[(&str, &str)] = &[
    ("creature_template", "entry"),
    ("locales_creature", "entry"),
    ("creature_onkill_reputation", "creature_id"),
];

/// A creature as the list shows it (its effective row).
#[derive(Clone, Debug)]
pub struct CreatureSummary {
    pub entry: u32,
    pub name: String,
    pub subname: String,
    pub level_min: i64,
    pub level_max: i64,
    pub display: u32,
    pub rank: i64,
    pub kind: i64,
}

/// One creature, loaded.
#[derive(Clone, Debug)]
pub struct CreatureRecord {
    pub entry: u32,
    pub record: Record,
    /// Quests it starts and ends (ids).
    pub starts: Vec<u32>,
    pub ends: Vec<u32>,
    /// The server's patch (`WowPatch`): which `creature_template` row it uses.
    pub patch: u32,
}

impl CreatureRecord {
    /// The index of the `creature_template` row the server uses.
    pub fn effective(&self) -> Option<usize> {
        crate::quests::effective_index(self.record.rows("creature_template"), self.patch)
    }
}

/// entry, patch, name, subname, level_min, level_max, display_id1, rank, type.
type SummaryRow = (u32, u32, Option<String>, Option<String>, i64, i64, i64, i64, i64);

/// Every creature's effective row, by entry.
pub fn list(conn: &mut Conn, world: &str, patch: u32) -> Result<Vec<CreatureSummary>, HistoryError> {
    let rows: Vec<SummaryRow> = conn.exec(
        format!(
            "SELECT `entry`, `patch`, `name`, `subname`, `level_min`, `level_max`, \
                    `display_id1`, `rank`, `type` \
             FROM {}.`creature_template` WHERE `patch` <= ? ORDER BY `entry`, `patch`",
            q(world)
        ),
        (patch,),
    )?;
    let mut out: Vec<CreatureSummary> = Vec::new();
    for (entry, _, name, subname, level_min, level_max, display, rank, kind) in rows {
        let name = name.unwrap_or_default();
        let subname = subname.unwrap_or_default();
        let s = CreatureSummary {
            entry,
            name,
            subname,
            level_min,
            level_max,
            display: display.max(0) as u32,
            rank,
            kind,
        };
        // Rows come by entry then patch: a later one replaces the earlier.
        match out.last_mut() {
            Some(last) if last.entry == entry => *last = s,
            _ => out.push(s),
        }
    }
    Ok(out)
}

/// One creature with its rows and its quests.
pub fn load(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    entry: u32,
) -> Result<CreatureRecord, HistoryError> {
    let specs: Vec<(&str, &str, Value)> = CREATURE_PARTS
        .iter()
        .map(|(t, c)| (*t, *c, Value::from(entry)))
        .collect();
    let rec = record::load(conn, world, &specs)?;
    if rec.rows("creature_template").is_empty() {
        return Err(HistoryError::Other(format!("there is no creature {entry}")));
    }
    let quests = |conn: &mut Conn, table: &str| -> Result<Vec<u32>, HistoryError> {
        if !crate::edits::has_column(conn, world, table, "id")? {
            return Ok(Vec::new());
        }
        Ok(conn.exec(
            format!(
                "SELECT DISTINCT `quest` FROM {}.{} WHERE `id` = ? ORDER BY `quest`",
                q(world),
                q(table)
            ),
            (entry,),
        )?)
    };
    let starts = quests(conn, "creature_questrelation")?;
    let ends = quests(conn, "creature_involvedrelation")?;
    Ok(CreatureRecord {
        entry,
        record: rec,
        starts,
        ends,
        patch,
    })
}

/// Other creatures (not `except`) whose template rows have `column` = `id`: (entry, name of
/// the effective row).
pub fn users_of(
    conn: &mut Conn,
    world: &str,
    patch: u32,
    column: &str,
    id: u32,
    except: u32,
) -> Result<Vec<(u32, String)>, HistoryError> {
    let rows: Vec<(u32, Option<String>)> = conn.exec(
        format!(
            "SELECT t.`entry`, (SELECT n.`name` FROM {w}.`creature_template` n \
                WHERE n.`entry` = t.`entry` AND n.`patch` <= ? ORDER BY n.`patch` DESC LIMIT 1) \
             FROM {w}.`creature_template` t WHERE t.{c} = ? AND t.`entry` <> ? \
             GROUP BY t.`entry` ORDER BY t.`entry`",
            w = q(world),
            c = q(column)
        ),
        (patch, id, except),
    )?;
    Ok(rows
        .into_iter()
        .map(|(e, n)| (e, n.unwrap_or_default()))
        .collect())
}

/// One past the highest of `column` in `table`, over the sandbox and the real world DB.
pub(crate) fn next_id(conn: &mut Conn, world: &str, real: &str, table: &str, column: &str) -> Result<u32, HistoryError> {
    let mut top = 0u64;
    for db in [world, real] {
        let m: Option<Option<u64>> =
            conn.query_first(format!("SELECT MAX({}) FROM {}.{}", q(column), q(db), q(table)))?;
        top = top.max(m.flatten().unwrap_or(0));
    }
    u32::try_from(top + 1).map_err(|_| HistoryError::Other(format!("{table} has no ids left")))
}

/// The next free creature entry (sandbox and real world DB).
pub fn next_creature_entry(conn: &mut Conn, world: &str, real: &str) -> Result<u32, HistoryError> {
    next_id(conn, world, real, "creature_template", "entry")
}

/// The items that save `after` over `before` (empty when nothing changed).
pub fn save_items(
    h: &mut History,
    conn: &mut Conn,
    before: &CreatureRecord,
    after: &Record,
) -> Result<Vec<Item>, HistoryError> {
    record::diff_record(h, conn, &before.record, after)
}

pub use crate::lists::AttachedSave;

/// The items that save a creature and the lists edited with it
/// ([`crate::lists::save_attached`]).
#[allow(clippy::too_many_arguments)]
pub fn save_all(
    h: &mut History,
    conn: &mut Conn,
    world: &str,
    real: &str,
    patch: u32,
    before: &CreatureRecord,
    after: &Record,
    lists: &[AttachedSave],
    promotes: &[crate::lists::Promote],
) -> Result<Vec<Item>, HistoryError> {
    let mut after = after.clone();
    let mut items =
        crate::lists::save_attached(h, conn, world, real, patch, TEMPLATE, &mut after, lists)?;
    items.extend(crate::lists::save_promotes(h, conn, world, real, patch, TEMPLATE, &mut after, promotes)?);
    items.extend(save_items(h, conn, before, &after)?);
    Ok(items)
}

/// A new creature, as the New creature wizard describes it.
#[derive(Clone, Debug, Default)]
pub struct NewCreature {
    pub entry: u32,
    pub name: String,
    pub subname: String,
    pub level_min: i64,
    pub level_max: i64,
    /// `FactionTemplate` id.
    pub faction: i64,
    pub display: i64,
    /// Equipment set to use (0 = none): copied from the creature whose look was taken.
    pub equipment: i64,
    pub rank: i64,
    pub kind: i64,
    /// `unit_class`: 1, 2, 4 or 8 (mangosd won't start with another).
    pub class: i64,
    pub npc_flags: i64,
}

/// The history items that add `nc` to `world`: one `creature_template` row (patch 0, the
/// table's defaults, then the wizard's values). Refused when the id is taken in the sandbox or
/// the real world DB.
pub fn new_creature(
    conn: &mut Conn,
    world: &str,
    real: &str,
    nc: &NewCreature,
) -> Result<Vec<Item>, HistoryError> {
    for db in [world, real] {
        let n: Option<u64> = conn.exec_first(
            format!("SELECT COUNT(*) FROM {}.`creature_template` WHERE `entry` = ?", q(db)),
            (nc.entry,),
        )?;
        if n.unwrap_or(0) > 0 {
            return Err(HistoryError::Other(format!(
                "creature {} already exists in {db}",
                nc.entry
            )));
        }
    }
    if nc.entry == 0 || nc.name.trim().is_empty() {
        return Err(HistoryError::Other("a creature needs an id and a name".into()));
    }
    if nc.display <= 0 {
        return Err(HistoryError::Other("a creature needs a display (its look)".into()));
    }
    Ok(vec![Item::Row {
        table: "creature_template".into(),
        before: None,
        after: Some(new_row(conn, world, nc)?),
    }])
}

fn new_row(conn: &mut Conn, world: &str, nc: &NewCreature) -> Result<Row, HistoryError> {
    let mut row = crate::edits::default_row(conn, world, "creature_template")?;
    let mut int = |c: &str, v: i64| record::set_int(&mut row, c, v);
    int("entry", nc.entry as i64);
    int("patch", 0);
    int("level_min", nc.level_min);
    int("level_max", nc.level_max.max(nc.level_min));
    int("faction", nc.faction);
    int("display_id1", nc.display);
    // One look, always picked.
    int("display_probability1", 1);
    int("display_total_probability", 1);
    int("equipment_id", nc.equipment);
    int("rank", nc.rank);
    int("type", nc.kind);
    int("unit_class", nc.class);
    int("npc_flags", nc.npc_flags);
    record::set_text(&mut row, "name", nc.name.trim());
    record::set_text(&mut row, "subname", nc.subname.trim());
    Ok(row)
}

/// The classes `creature_classlevelstats` has: mangosd won't start with a creature of any
/// other (0 included: it exits at "Missing creature CLS data").
pub(crate) const CLASSES: &[(i64, &str)] = &[
    (1, "Warrior"),
    (2, "Paladin"),
    (4, "Rogue"),
    (8, "Mage"),
];

/// `npc_flags` (`UNIT_NPC_FLAG_*`, 1.12).
pub(crate) const NPC_FLAGS: &[(i64, &str)] = &[
    (0x1, "Gossip"),
    (0x2, "Quest giver"),
    (0x4, "Vendor"),
    (0x8, "Flight master"),
    (0x10, "Trainer"),
    (0x20, "Spirit healer"),
    (0x40, "Spirit guide"),
    (0x80, "Innkeeper"),
    (0x100, "Banker"),
    (0x200, "Petitioner"),
    (0x400, "Tabard designer"),
    (0x800, "Battlemaster"),
    (0x1000, "Auctioneer"),
    (0x2000, "Stable master"),
    (0x4000, "Repairs"),
];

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

    /// Edit a creature, then add a new one; each saves as one entry.
    #[test]
    fn a_creature_saves_and_a_new_one_adds() {
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_crw_{n}");
        let real = format!("forge_test_crr_{n}");
        let meta = format!("forge_test_crm_{n}");
        let root = crate::store::tests::temp_dir("creature");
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
                     DEFAULT '', `subname` CHAR(100) DEFAULT NULL, `level_min` TINYINT UNSIGNED \
                     NOT NULL DEFAULT 1, `level_max` TINYINT UNSIGNED NOT NULL DEFAULT 1, \
                     `faction` SMALLINT UNSIGNED NOT NULL DEFAULT 0, `npc_flags` INT UNSIGNED \
                     NOT NULL DEFAULT 0, `display_id1` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `display_probability1` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                     `display_total_probability` SMALLINT UNSIGNED NOT NULL DEFAULT 0, \
                     `rank` TINYINT UNSIGNED NOT NULL DEFAULT 0, `type` TINYINT UNSIGNED NOT \
                     NULL DEFAULT 0, `equipment_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
                ),
                format!(
                    "CREATE TABLE {w}.`creature_equip_template` (`entry` MEDIUMINT UNSIGNED \
                     NOT NULL, `probability` MEDIUMINT UNSIGNED NOT NULL DEFAULT 100, `item1` \
                     MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `item2` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `item3` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, PRIMARY KEY \
                     (`entry`, `item1`, `item2`, `item3`)) ENGINE=MyISAM"
                ),
            ] {
                c.query_drop(sql).unwrap();
            }
        }
        let w = q(&world);
        for sql in [
            format!(
                "INSERT INTO {w}.`creature_template` (`entry`, `patch`, `name`, `display_id1`, \
                 `equipment_id`) VALUES (448, 0, 'Hogger', 384, 448), (99, 0, 'Morgaine', 1, 448)"
            ),
            format!("INSERT INTO {w}.`creature_equip_template` VALUES (448, 100, 1905, 0, 0)"),
            format!(
                "INSERT INTO {}.`creature_equip_template` VALUES (900, 100, 1, 0, 0)",
                q(&real)
            ),
        ] {
            c.query_drop(sql).unwrap();
        }
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();

        let before = load(&mut c, &world, 10, 448).unwrap();
        let mut after = before.record.clone();
        record::set_text(&mut after.rows_mut("creature_template")[0], "name", "Hogger the Great");
        let items = save_items(&mut h, &mut c, &before, &after).unwrap();
        assert_eq!(items.len(), 1, "{items:?}");
        h.record(&mut c, "Edit creature Hogger (448)", None, &items).unwrap();
        let saved = load(&mut c, &world, 10, 448).unwrap();
        assert_eq!(
            record::text(&saved.record.rows("creature_template")[0], "name"),
            "Hogger the Great"
        );

        // A new creature.
        let entry = next_creature_entry(&mut c, &world, &real).unwrap();
        assert_eq!(entry, 449);
        let nc = NewCreature {
            entry,
            name: "Gnoll Pup".into(),
            level_min: 3,
            level_max: 2,
            display: 384,
            ..Default::default()
        };
        let items = new_creature(&mut c, &world, &real, &nc).unwrap();
        h.record(&mut c, "Add creature Gnoll Pup (449)", None, &items).unwrap();
        let pup = load(&mut c, &world, 10, 449).unwrap();
        let row = &pup.record.rows("creature_template")[0];
        assert_eq!(record::int(row, "level_max"), 3);
        assert_eq!(record::int(row, "display_total_probability"), 1);
        assert!(new_creature(&mut c, &world, &real, &nc).is_err());

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    /// Drops and weapons edited in the creature editor: a change to a shared table for all
    /// (one entry with the creature, undone as one), "just this one" (a copy under a new id,
    /// only this creature repointed), a set it didn't have, and Same as / Nothing (the id only).
    #[test]
    fn inline_lists_save_with_the_creature() {
        use crate::lists::{self, LOOT, EQUIPMENT};
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_ciw_{n}");
        let real = format!("forge_test_cir_{n}");
        let meta = format!("forge_test_cim_{n}");
        let root = crate::store::tests::temp_dir("creature_inline");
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
                     `equipment_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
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
                    "CREATE TABLE {w}.`creature_equip_template` (`entry` MEDIUMINT UNSIGNED \
                     NOT NULL, `probability` MEDIUMINT UNSIGNED NOT NULL DEFAULT 100, `item1` \
                     MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, `item2` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `item3` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, PRIMARY KEY \
                     (`entry`, `item1`, `item2`, `item3`)) ENGINE=MyISAM"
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
            format!("INSERT INTO {w}.`creature_loot_template` (`entry`, `item`) VALUES (448, 1)"),
            format!("INSERT INTO {}.`creature_equip_template` VALUES (700, 100, 1, 0, 0)", q(&real)),
        ] {
            c.query_drop(sql).unwrap();
        }
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();
        let loot_rows = |c: &mut Conn, id: u32| -> Vec<u32> {
            c.exec(
                format!("SELECT `item` FROM {w}.`creature_loot_template` WHERE `entry` = ? ORDER BY `item`"),
                (id,),
            )
            .unwrap()
        };
        let column = |c: &mut Conn, entry: u32, col: &str| -> u32 {
            c.exec_first(
                format!("SELECT `{col}` FROM {w}.`creature_template` WHERE `entry` = ?"),
                (entry,),
            )
            .unwrap()
            .unwrap()
        };
        let with_item = |l: &lists::ListRecord, item: i64| {
            let mut e = l.record.clone();
            let mut row = e.new_row(LOOT.table, &[("entry", l.id as i64)]).unwrap();
            record::set_int(&mut row, "item", item);
            e.rows_mut(LOOT.table).push(row);
            e
        };

        // For all: the shared table changes in place, with the creature, in one entry.
        let hog = load(&mut c, &world, 10, 448).unwrap();
        let mut after = hog.record.clone();
        record::set_text(&mut after.rows_mut(TEMPLATE)[0], "name", "Hogger the Great");
        let table = lists::load(&mut c, &world, &real, 10, &LOOT, 448).unwrap();
        assert_eq!(table.users.len(), 2);
        let save = AttachedSave { after: with_item(&table, 2), before: table, own: false, row: 0, column: "loot_id", owner: crate::lists::Owner::Creature, entry: 448, parent: None };
        let items = save_all(&mut h, &mut c, &world, &real, 10, &hog, &after, &[save], &[]).unwrap();
        let id = h.record(&mut c, "Edit creature Hogger (448)", None, &items).unwrap();
        assert_eq!(loot_rows(&mut c, 448), vec![1, 2]);
        assert_eq!(h.list(&mut c, 50).unwrap().len(), 1, "one history entry");
        h.undo(&mut c, id).unwrap();
        assert_eq!(loot_rows(&mut c, 448), vec![1]);
        let hog = load(&mut c, &world, 10, 448).unwrap();
        assert_eq!(record::text(&hog.record.rows(TEMPLATE)[0], "name"), "Hogger");

        // Just for Hogger: a copy under a new id (448 is taken: one past the highest), only
        // Hogger points at it, the shared table stays.
        let table = lists::load(&mut c, &world, &real, 10, &LOOT, 448).unwrap();
        let save = AttachedSave { after: with_item(&table, 3), before: table, own: true, row: 0, column: "loot_id", owner: crate::lists::Owner::Creature, entry: 448, parent: None };
        let items =
            save_all(&mut h, &mut c, &world, &real, 10, &hog, &hog.record.clone(), &[save], &[]).unwrap();
        h.record(&mut c, "Edit creature Hogger (448)", None, &items).unwrap();
        assert_eq!(column(&mut c, 448, "loot_id"), 449);
        assert_eq!(column(&mut c, 99, "loot_id"), 448);
        assert_eq!(loot_rows(&mut c, 448), vec![1]);
        assert_eq!(loot_rows(&mut c, 449), vec![1, 3]);

        // Weapons it didn't have: a set of its own (past the real DB's highest too).
        let gnoll = load(&mut c, &world, 10, 99).unwrap();
        let empty = lists::load(&mut c, &world, &real, 10, &EQUIPMENT, 0).unwrap();
        assert!(empty.users.is_empty());
        let mut set = empty.record.clone();
        let mut row = set.new_row(EQUIPMENT.table, &[]).unwrap();
        record::set_int(&mut row, "item1", 1905);
        set.rows_mut(EQUIPMENT.table).push(row);
        let save = AttachedSave {
            before: empty,
            after: set,
            own: true,
            row: 0,
            column: "equipment_id",
            owner: crate::lists::Owner::Creature,
            entry: 99,
            parent: None,
        };
        let items =
            save_all(&mut h, &mut c, &world, &real, 10, &gnoll, &gnoll.record.clone(), &[save], &[]).unwrap();
        h.record(&mut c, "Edit creature Gnoll (99)", None, &items).unwrap();
        assert_eq!(column(&mut c, 99, "equipment_id"), 701);
        let held: Option<u32> = c
            .exec_first(format!("SELECT `item1` FROM {w}.`creature_equip_template` WHERE `entry` = 701"), ())
            .unwrap();
        assert_eq!(held, Some(1905));

        // Same as / Nothing: only the id changes.
        let gnoll = load(&mut c, &world, 10, 99).unwrap();
        let mut after = gnoll.record.clone();
        record::set_int(&mut after.rows_mut(TEMPLATE)[0], "loot_id", 449);
        record::set_int(&mut after.rows_mut(TEMPLATE)[0], "equipment_id", 0);
        let items = save_all(&mut h, &mut c, &world, &real, 10, &gnoll, &after, &[], &[]).unwrap();
        assert_eq!(items.len(), 1, "{items:?}");
        h.record(&mut c, "Edit creature Gnoll (99)", None, &items).unwrap();
        assert_eq!(column(&mut c, 99, "loot_id"), 449);
        assert_eq!(loot_rows(&mut c, 449), vec![1, 3]);

        // Names of shared lists live in forge_meta.
        lists::set_list_name(&mut c, &meta, "reference", 24000, " Gnoll drops ").unwrap();
        let names = lists::list_names(&mut c, &meta).unwrap();
        assert_eq!(names.get(&("reference".to_string(), 24000)).map(String::as_str), Some("Gnoll drops"));
        assert_eq!(lists::list_title(&names, &lists::REFERENCE, 24000), "Gnoll drops");
        assert_eq!(lists::list_title(&names, &lists::REFERENCE, 5), "Shared drop list 5");
        lists::set_list_name(&mut c, &meta, "reference", 24000, "").unwrap();
        assert!(lists::list_names(&mut c, &meta).unwrap().is_empty());

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    /// "Same as" another vendor's own items: on Save they move into a new shared list
    /// (`npc_vendor_template`) and both vendors point at it, in one entry that undoes as one; a
    /// vendor already using a shared list is refused.
    #[test]
    fn own_vendor_items_become_a_shared_list() {
        use crate::lists::{self, Promote, VENDOR, VENDOR_TEMPLATE};
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_cvw_{n}");
        let real = format!("forge_test_cvr_{n}");
        let meta = format!("forge_test_cvm_{n}");
        let root = crate::store::tests::temp_dir("creature_vendor");
        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        for db in [&world, &real] {
            c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            let w = q(db);
            c.query_drop(format!(
                "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                 DEFAULT '', `vendor_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                 PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ))
            .unwrap();
            for t in ["npc_vendor", "npc_vendor_template"] {
                c.query_drop(format!(
                    "CREATE TABLE {w}.`{t}` (`entry` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `slot` SMALLINT NOT NULL DEFAULT 0, `item` MEDIUMINT UNSIGNED NOT NULL \
                     DEFAULT 0, `maxcount` TINYINT UNSIGNED NOT NULL DEFAULT 0, `incrtime` INT \
                     UNSIGNED NOT NULL DEFAULT 0, `itemflags` INT UNSIGNED NOT NULL DEFAULT 0, \
                     `condition_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, PRIMARY KEY \
                     (`entry`, `item`)) ENGINE=MyISAM"
                ))
                .unwrap();
            }
        }
        let w = q(&world);
        for sql in [
            format!(
                "INSERT INTO {w}.`creature_template` (`entry`, `patch`, `name`, `vendor_id`) VALUES \
                 (100, 0, 'Brew', 0), (100, 5, 'Brew', 0), (200, 0, 'Ale', 0), (300, 0, 'Both', 7)"
            ),
            format!("INSERT INTO {w}.`npc_vendor` (`entry`, `slot`, `item`) VALUES (100, 0, 159), (100, 1, 1179), (300, 0, 5)"),
            format!("INSERT INTO {}.`npc_vendor_template` (`entry`, `item`) VALUES (20, 1)", q(&real)),
        ] {
            c.query_drop(sql).unwrap();
        }
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();
        let ids = |c: &mut Conn, table: &str, entry: u32| -> Vec<u32> {
            c.exec(format!("SELECT `item` FROM {w}.`{table}` WHERE `entry` = ? ORDER BY `item`"), (entry,))
                .unwrap()
        };
        let vendor_ids = |c: &mut Conn, entry: u32| -> Vec<u32> {
            c.exec(format!("SELECT `vendor_id` FROM {w}.`creature_template` WHERE `entry` = ? ORDER BY `patch`"), (entry,))
                .unwrap()
        };

        // Ale picks Brew's own items: a new shared list past the real DB's highest (21).
        let ale = load(&mut c, &world, 10, 200).unwrap();
        let p = Promote { own: &VENDOR, shared: &VENDOR_TEMPLATE, from: 100, row: 0 };
        let items = save_all(&mut h, &mut c, &world, &real, 10, &ale, &ale.record.clone(), &[], &[p.clone()]).unwrap();
        let id = h.record(&mut c, "Edit creature Ale (200)", None, &items).unwrap();
        assert_eq!(ids(&mut c, "npc_vendor_template", 21), vec![159, 1179]);
        assert!(ids(&mut c, "npc_vendor", 100).is_empty(), "Brew's own rows moved");
        assert_eq!(vendor_ids(&mut c, 100), vec![21, 21], "every patch row of Brew");
        assert_eq!(vendor_ids(&mut c, 200), vec![21]);
        let shared = lists::load(&mut c, &world, &real, 10, &VENDOR_TEMPLATE, 21).unwrap();
        assert_eq!(shared.users.len(), 2);
        h.undo(&mut c, id).unwrap();
        assert_eq!(ids(&mut c, "npc_vendor", 100), vec![159, 1179]);
        assert!(ids(&mut c, "npc_vendor_template", 21).is_empty());
        assert_eq!(vendor_ids(&mut c, 100), vec![0, 0]);
        assert_eq!(vendor_ids(&mut c, 200), vec![0]);

        // One that already names a shared list can't give its own rows too.
        let p = Promote { from: 300, ..p };
        assert!(save_all(&mut h, &mut c, &world, &real, 10, &ale, &ale.record.clone(), &[], &[p]).is_err());

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }

    /// A shared drop list opened under a loot box and changed "just for" this creature: a copy
    /// under the next id, and the loot row now rolls the copy; the original stays.
    #[test]
    fn a_nested_copy_is_pointed_at_by_its_parent() {
        use crate::lists::{self, LOOT, REFERENCE, BY_ENTRY};
        let Some(mut c) = conn() else { return };
        let n = std::process::id();
        let world = format!("forge_test_cnw_{n}");
        let real = format!("forge_test_cnr_{n}");
        let meta = format!("forge_test_cnm_{n}");
        let root = crate::store::tests::temp_dir("creature_nested");
        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        for db in [&world, &real] {
            c.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            let w = q(db);
            c.query_drop(format!(
                "CREATE TABLE {w}.`creature_template` (`entry` MEDIUMINT UNSIGNED NOT NULL, \
                 `patch` TINYINT UNSIGNED NOT NULL DEFAULT 0, `name` CHAR(100) NOT NULL \
                 DEFAULT '', `loot_id` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                 PRIMARY KEY (`entry`, `patch`)) ENGINE=MyISAM"
            ))
            .unwrap();
            for t in ["creature_loot_template", "reference_loot_template"] {
                c.query_drop(format!(
                    "CREATE TABLE {w}.`{t}` (`entry` MEDIUMINT UNSIGNED NOT \
                     NULL DEFAULT 0, `item` MEDIUMINT UNSIGNED NOT NULL DEFAULT 0, \
                     `ChanceOrQuestChance` FLOAT NOT NULL DEFAULT 100, `groupid` TINYINT UNSIGNED \
                     NOT NULL DEFAULT 0, `mincountOrRef` MEDIUMINT NOT NULL DEFAULT 1, `maxcount` \
                     TINYINT UNSIGNED NOT NULL DEFAULT 1, `patch_min` TINYINT UNSIGNED NOT NULL \
                     DEFAULT 0, `patch_max` TINYINT UNSIGNED NOT NULL DEFAULT 10, PRIMARY KEY \
                     (`entry`, `item`, `groupid`, `patch_min`, `patch_max`)) ENGINE=MyISAM"
                ))
                .unwrap();
            }
        }
        let w = q(&world);
        for sql in [
            format!("INSERT INTO {w}.`creature_template` (`entry`, `name`, `loot_id`) VALUES (448, 'Hogger', 448), (99, 'Gnoll', 99)"),
            format!(
                "INSERT INTO {w}.`creature_loot_template` (`entry`, `item`, `mincountOrRef`) VALUES \
                 (448, 1, 1), (448, 24000, -24000), (99, 24000, -24000)"
            ),
            format!("INSERT INTO {w}.`reference_loot_template` (`entry`, `item`) VALUES (24000, 5)"),
        ] {
            c.query_drop(sql).unwrap();
        }
        crate::history::History::ensure_schema(&mut c, &meta).unwrap();
        let mut h = History::new(&meta, &world, &root).unwrap();
        let items_of = |c: &mut Conn, table: &str, id: u32| -> Vec<u32> {
            c.exec(format!("SELECT `item` FROM {w}.`{table}` WHERE `entry` = ? ORDER BY `item`"), (id,))
                .unwrap()
        };
        let hog = load(&mut c, &world, 10, 448).unwrap();
        let table = lists::load(&mut c, &world, &real, 10, &LOOT, 448).unwrap();
        let shared = lists::load(&mut c, &world, &real, 10, &REFERENCE, 24000).unwrap();
        assert_eq!(shared.users.len(), 2, "both loot tables roll it");
        let mut more = shared.record.clone();
        let mut row = more.new_row(REFERENCE.table, &[("entry", 24000)]).unwrap();
        record::set_int(&mut row, "item", 6);
        more.rows_mut(REFERENCE.table).push(row);
        let nested = AttachedSave {
            before: shared,
            after: more,
            own: true,
            row: 0,
            column: BY_ENTRY,
            owner: crate::lists::Owner::Creature,
            entry: 448,
            parent: Some((LOOT.key, 448)),
        };
        let parent = AttachedSave {
            after: table.record.clone(),
            before: table,
            own: false,
            row: 0,
            column: "loot_id",
            owner: crate::lists::Owner::Creature,
            entry: 448,
            parent: None,
        };
        let items = save_all(&mut h, &mut c, &world, &real, 10, &hog, &hog.record.clone(), &[nested, parent], &[]).unwrap();
        let id = h.record(&mut c, "Edit creature Hogger (448)", None, &items).unwrap();
        assert_eq!(items_of(&mut c, "reference_loot_template", 24001), vec![5, 6], "the copy");
        assert_eq!(items_of(&mut c, "reference_loot_template", 24000), vec![5], "the original stays");
        assert_eq!(items_of(&mut c, "creature_loot_template", 448), vec![1, 24001], "Hogger rolls the copy");
        assert_eq!(items_of(&mut c, "creature_loot_template", 99), vec![24000], "the Gnoll doesn't");
        let refs: Vec<i32> = c
            .exec(format!("SELECT `mincountOrRef` FROM {w}.`creature_loot_template` WHERE `entry` = 448 ORDER BY `item`"), ())
            .unwrap();
        assert_eq!(refs, vec![1, -24001]);
        h.undo(&mut c, id).unwrap();
        assert_eq!(items_of(&mut c, "creature_loot_template", 448), vec![1, 24000]);
        assert!(items_of(&mut c, "reference_loot_template", 24001).is_empty());

        for db in [&world, &real, &meta] {
            c.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
    }
}
