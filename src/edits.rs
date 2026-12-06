//! The edits forge can make, each turned into history items ([`crate::history::Item`]) on the
//! database thread: deleting spawns, and moving or turning one.
//!
//! Deleting a spawn removes its row and every row in VMaNGOS' tables that hangs off that guid
//! (addon, waypoints, linking, formations, battleground and event membership, pools), all in one
//! history entry, so one undo puts all of it back. Scripts that name a guid inside their data
//! (`*_scripts`) are left alone; the entry's note says so.
//!
//! Moving a spawn rewrites its position (and facing; a gameobject's `rotation0..3` with it) as a
//! row update. A creature's own waypoints (`creature_movement`, by guid) can move by the same
//! offset, so its path keeps its shape around the new spot.

use std::collections::HashSet;

use mysql::prelude::Queryable;
use mysql::{Conn, Value};

use crate::db::SpawnKind;
use crate::history::{q, read_rows, HistoryError, Item};

/// The tables and guid columns that hang off a spawn, the spawn's own table first.
fn linked(kind: SpawnKind) -> &'static [(&'static str, &'static str)] {
    match kind {
        SpawnKind::Creature => &[
            ("creature", "guid"),
            ("creature_addon", "guid"),
            ("creature_movement", "id"),
            ("creature_linking", "guid"),
            ("creature_linking", "master_guid"),
            ("creature_groups", "member_guid"),
            ("creature_groups", "leader_guid"),
            ("creature_battleground", "guid"),
            ("game_event_creature", "guid"),
            ("game_event_creature_data", "guid"),
            ("pool_creature", "guid"),
        ],
        SpawnKind::GameObject => &[
            ("gameobject", "guid"),
            ("gameobject_battleground", "guid"),
            ("gameobject_requirement", "guid"),
            ("game_event_gameobject", "guid"),
            ("pool_gameobject", "guid"),
        ],
    }
}

/// The note every spawn delete carries.
pub const DELETE_NOTE: &str =
    "Scripts that refer to these guids inside their data (*_scripts tables) were left as they are.";

/// The history items that delete these spawns and everything hanging off them, read from `world`.
pub fn delete_spawns(
    conn: &mut Conn,
    world: &str,
    kind: SpawnKind,
    guids: &[u32],
) -> Result<Vec<Item>, HistoryError> {
    let mut items = Vec::new();
    // A row reached through two columns (a formation leader that is also a member) goes once.
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for &(table, column) in linked(kind) {
        if !has_column(conn, world, table, column)? {
            continue;
        }
        for chunk in guids.chunks(500) {
            let list = vec!["?"; chunk.len()].join(", ");
            let params: Vec<Value> = chunk.iter().map(|&g| Value::from(g)).collect();
            let rows = read_rows(
                conn,
                &format!(
                    "SELECT * FROM {}.{} WHERE {} IN ({list})",
                    q(world),
                    q(table),
                    q(column)
                ),
                params,
            )?;
            for row in rows {
                let id = crate::history::row_to_json(&row);
                if seen.insert((table.to_string(), id)) {
                    items.push(Item::Row {
                        table: table.to_string(),
                        before: Some(row),
                        after: None,
                    });
                }
            }
        }
    }
    Ok(items)
}

/// Where a spawn is to stand: WoW position, facing (radians), and a gameobject's rotation
/// quaternion (x, y, z, w; `None` leaves the columns alone).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub pos: [f32; 3],
    pub orientation: f32,
    pub rotation: Option<[f32; 4]>,
}

/// A waypoint orientation that means "keep facing as you are" (VMaNGOS' waypoint movement only
/// sets a facing when it isn't this).
const NO_FACING: f64 = 100.0;

/// The smallest turn from facing `from` to `to`, in radians (−π..π].
fn turn_angle(from: f64, to: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    let d = (to - from).rem_euclid(tau);
    if d > std::f64::consts::PI {
        d - tau
    } else {
        d
    }
}

/// A waypoint at `p` after its creature went from `old` to `to` turning by `yaw`: turned about
/// the old position, then carried along to the new one.
fn follow_xy(p: (f64, f64), old: [f64; 3], to: [f32; 3], yaw: f64) -> (f64, f64) {
    let (sin, cos) = yaw.sin_cos();
    let (rx, ry) = (p.0 - old[0], p.1 - old[1]);
    (
        to[0] as f64 + rx * cos - ry * sin,
        to[1] as f64 + rx * sin + ry * cos,
    )
}

/// The history items that put this spawn at `to`, read from `world`; with `with_path`, a
/// creature's waypoints follow: turned about its old position by the same angle, then moved by
/// the same offset (a waypoint's own facing turns too, unless it is 100, "none"). Empty when
/// nothing would change.
pub fn move_spawn(
    conn: &mut Conn,
    world: &str,
    kind: SpawnKind,
    guid: u32,
    to: &Placement,
    with_path: bool,
) -> Result<Vec<Item>, HistoryError> {
    let table = match kind {
        SpawnKind::Creature => "creature",
        SpawnKind::GameObject => "gameobject",
    };
    let Some(before) = read_rows(
        conn,
        &format!("SELECT * FROM {}.{} WHERE `guid` = ?", q(world), q(table)),
        vec![Value::from(guid)],
    )?
    .into_iter()
    .next() else {
        return Err(HistoryError::Other(format!(
            "{table} guid {guid} isn't in the sandbox any more"
        )));
    };
    let old = [
        column_num(&before, "position_x").unwrap_or(0.0),
        column_num(&before, "position_y").unwrap_or(0.0),
        column_num(&before, "position_z").unwrap_or(0.0),
    ];
    let old_facing = column_num(&before, "orientation").unwrap_or(0.0);
    let mut after = before.clone();
    for (c, v) in [
        ("position_x", to.pos[0]),
        ("position_y", to.pos[1]),
        ("position_z", to.pos[2]),
        ("orientation", wrap_facing(to.orientation)),
    ] {
        set_num(&mut after, c, v as f64);
    }
    if let (SpawnKind::GameObject, Some(r)) = (kind, to.rotation) {
        for (i, v) in r.iter().enumerate() {
            set_num(&mut after, &format!("rotation{i}"), *v as f64);
        }
    }
    let mut items = Vec::new();
    if after != before {
        items.push(Item::Row {
            table: table.into(),
            before: Some(before),
            after: Some(after),
        });
    }
    // The offset as the columns will hold it (FLOAT), so a path moves exactly as far.
    let delta: Vec<f64> = (0..3)
        .map(|i| to.pos[i] as f64 - old[i])
        .collect();
    let moved = delta.iter().any(|d| d.abs() > 1e-4);
    let yaw = turn_angle(old_facing, wrap_facing(to.orientation) as f64);
    let turned = yaw.abs() > 1e-5;
    if kind == SpawnKind::Creature
        && with_path
        && (moved || turned)
        && has_column(conn, world, "creature_movement", "id")?
    {
        let points = read_rows(
            conn,
            &format!(
                "SELECT * FROM {}.`creature_movement` WHERE `id` = ?",
                q(world)
            ),
            vec![Value::from(guid)],
        )?;
        for p in points {
            let mut moved = p.clone();
            if let (Some(x), Some(y)) = (column_num(&p, "position_x"), column_num(&p, "position_y")) {
                let (nx, ny) = follow_xy((x, y), old, to.pos, yaw);
                set_num(&mut moved, "position_x", nx);
                set_num(&mut moved, "position_y", ny);
            }
            if let Some(z) = column_num(&p, "position_z") {
                set_num(&mut moved, "position_z", z + delta[2]);
            }
            if turned {
                if let Some(o) = column_num(&p, "orientation") {
                    if (o - NO_FACING).abs() > 1e-3 {
                        set_num(&mut moved, "orientation", wrap_facing((o + yaw) as f32) as f64);
                    }
                }
            }
            if moved != p {
                items.push(Item::Row {
                    table: "creature_movement".into(),
                    before: Some(p),
                    after: Some(moved),
                });
            }
        }
    }
    Ok(items)
}

/// A spawn to add: which template, where, and the values `.npc add` / `.gobject add` would
/// choose that forge can't read from the table's defaults.
#[derive(Clone, Copy, Debug)]
pub struct NewSpawn {
    pub kind: SpawnKind,
    pub entry: u32,
    pub map: u32,
    pub at: Placement,
    /// A creature template's `movement_type` (1 = random: wanders 5 yd, else 0 yd).
    pub movement_type: u8,
}

/// A new creature's respawn time, in seconds (`.npc add` writes 25, a test-only value).
pub const CREATURE_RESPAWN: u32 = 300;

/// The guid a new spawn gets: one past the highest in the sandbox and the real world database,
/// so publishing it can't land on a real spawn made since the sandbox was built.
pub fn next_guid(
    conn: &mut Conn,
    world: &str,
    real: &str,
    kind: SpawnKind,
) -> Result<u32, HistoryError> {
    let table = spawn_table(kind);
    let mut top = 0u64;
    for db in [world, real] {
        let m: Option<Option<u64>> =
            conn.query_first(format!("SELECT MAX(`guid`) FROM {}.{}", q(db), q(table)))?;
        top = top.max(m.flatten().unwrap_or(0));
    }
    u32::try_from(top + 1).map_err(|_| HistoryError::Other(format!("{table} has no guids left")))
}

/// The history item that adds this spawn as `guid` to `world`: the table's defaults, then the
/// values forge sets.
pub fn add_spawn(
    conn: &mut Conn,
    world: &str,
    guid: u32,
    new: &NewSpawn,
) -> Result<Vec<Item>, HistoryError> {
    let table = spawn_table(new.kind);
    let mut row = default_row(conn, world, table)?;
    let o = wrap_facing(new.at.orientation);
    let mut set = |c: &str, v: f64| set_num(&mut row, c, v);
    set("guid", guid as f64);
    set("id", new.entry as f64);
    set("map", new.map as f64);
    set("position_x", new.at.pos[0] as f64);
    set("position_y", new.at.pos[1] as f64);
    set("position_z", new.at.pos[2] as f64);
    set("orientation", o as f64);
    set("patch_min", 0.0);
    set("patch_max", 10.0);
    match new.kind {
        SpawnKind::Creature => {
            set("spawntimesecsmin", CREATURE_RESPAWN as f64);
            set("spawntimesecsmax", CREATURE_RESPAWN as f64);
            // `.npc add`: random movement wanders 5 yd, anything else stands.
            let random = new.movement_type == 1;
            set("movement_type", if random { 1.0 } else { new.movement_type as f64 });
            set("wander_distance", if random { 5.0 } else { 0.0 });
            set("health_percent", 100.0);
            set("mana_percent", 100.0);
        }
        SpawnKind::GameObject => {
            // What the server derives from the facing (`UpdateRotationFields`), as
            // `.gobject add` writes it.
            let r = new.at.rotation.unwrap_or([0.0, 0.0, (o / 2.0).sin(), (o / 2.0).cos()]);
            for (i, v) in r.iter().enumerate() {
                set(&format!("rotation{i}"), *v as f64);
            }
            set("animprogress", 100.0);
            set("state", 1.0);
        }
    }
    Ok(vec![Item::Row {
        table: table.into(),
        before: None,
        after: Some(row),
    }])
}

fn spawn_table(kind: SpawnKind) -> &'static str {
    match kind {
        SpawnKind::Creature => "creature",
        SpawnKind::GameObject => "gameobject",
    }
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

/// A facing in [0, 2π), as the server keeps it.
pub fn wrap_facing(o: f32) -> f32 {
    let w = o.rem_euclid(std::f32::consts::TAU);
    // rem_euclid can round up to exactly 2π.
    if w >= std::f32::consts::TAU {
        0.0
    } else {
        w
    }
}

/// A numeric column's value.
fn column_num(row: &[(String, Value)], column: &str) -> Option<f64> {
    let v = row.iter().find(|(c, _)| c == column).map(|(_, v)| v)?;
    match v {
        Value::Float(f) => Some(*f as f64),
        Value::Double(d) => Some(*d),
        Value::Int(i) => Some(*i as f64),
        Value::UInt(u) => Some(*u as f64),
        Value::Bytes(b) => std::str::from_utf8(b).ok()?.trim().parse().ok(),
        _ => None,
    }
}

/// Set a numeric column, keeping the value's MySQL type; a missing column is left out.
fn set_num(row: &mut [(String, Value)], column: &str, x: f64) {
    if let Some((_, v)) = row.iter_mut().find(|(c, _)| c == column) {
        *v = match v {
            Value::Float(_) => Value::Float(x as f32),
            Value::Int(_) => Value::Int(x.round() as i64),
            Value::UInt(_) => Value::UInt(x.round().max(0.0) as u64),
            Value::Bytes(_) => Value::Bytes(x.to_string().into_bytes()),
            _ => Value::Double(x),
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waypoints_turn_about_the_old_spot_then_move() {
        // A quarter turn left at the origin, then 10 yd east: (1, 0) goes to (10, 1).
        let (x, y) = follow_xy((1.0, 0.0), [0.0; 3], [10.0, 0.0, 0.0], std::f64::consts::FRAC_PI_2);
        assert!((x - 10.0).abs() < 1e-9 && (y - 1.0).abs() < 1e-9);
        // The short way round across 0.
        assert!((turn_angle(6.2, 0.1) - (0.1 + std::f64::consts::TAU - 6.2)).abs() < 1e-9);
        assert!((turn_angle(0.1, 6.2) + (0.1 + std::f64::consts::TAU - 6.2)).abs() < 1e-9);
    }
}

#[cfg(test)]
mod db_tests {
    use super::*;
    use crate::history::db_tests::connect;
    use crate::history::History;

    fn num(conn: &mut Conn, sql: &str) -> Vec<f64> {
        let row = read_rows(conn, sql, vec![]).unwrap().remove(0);
        row.iter().map(|(_, v)| match v {
            Value::Float(f) => *f as f64,
            Value::Double(d) => *d,
            Value::Int(i) => *i as f64,
            Value::UInt(u) => *u as f64,
            _ => f64::NAN,
        })
        .collect()
    }

    #[test]
    fn a_move_takes_the_path_and_undoes() {
        let Some(mut conn) = connect() else { return };
        let (world, meta) = ("forge_test_move_w", "forge_test_move_m");
        for db in [world, meta] {
            conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        conn.query_drop(format!("CREATE DATABASE {}", q(world))).unwrap();
        for sql in [
            "CREATE TABLE {w}.`creature` (`guid` INT UNSIGNED NOT NULL PRIMARY KEY, \
             `position_x` FLOAT NOT NULL, `position_y` FLOAT NOT NULL, \
             `position_z` FLOAT NOT NULL, `orientation` FLOAT NOT NULL) ENGINE=MyISAM",
            "CREATE TABLE {w}.`creature_movement` (`id` INT UNSIGNED NOT NULL, \
             `point` MEDIUMINT UNSIGNED NOT NULL, `position_x` FLOAT NOT NULL, \
             `position_y` FLOAT NOT NULL, `position_z` FLOAT NOT NULL, \
             `orientation` FLOAT NOT NULL DEFAULT 100, PRIMARY KEY (`id`, `point`)) ENGINE=MyISAM",
            "CREATE TABLE {w}.`gameobject` (`guid` INT UNSIGNED NOT NULL PRIMARY KEY, \
             `position_x` FLOAT NOT NULL, `position_y` FLOAT NOT NULL, \
             `position_z` FLOAT NOT NULL, `orientation` FLOAT NOT NULL, \
             `rotation0` FLOAT NOT NULL, `rotation1` FLOAT NOT NULL, \
             `rotation2` FLOAT NOT NULL, `rotation3` FLOAT NOT NULL) ENGINE=MyISAM",
            "INSERT INTO {w}.`creature` VALUES (7, 100, 200, 10, 1), (8, 0, 0, 0, 0)",
            "INSERT INTO {w}.`creature_movement` VALUES (7, 1, 110, 200, 10, 100), \
             (7, 2, 110, 210, 11, 100), (8, 1, 5, 5, 5, 100)",
            "INSERT INTO {w}.`gameobject` VALUES (9, 1, 2, 3, 0, 0, 0, 0, 1)",
        ] {
            conn.query_drop(sql.replace("{w}", &q(world))).unwrap();
        }
        History::ensure_schema(&mut conn, meta).unwrap();
        let root = crate::store::tests::temp_dir("move");
        let mut h = History::new(meta, world, &root).unwrap();

        // Moved without turning (facing 1 as before), so the path only shifts; a turn's effect
        // on it is `waypoints_turn_about_the_old_spot_then_move`'s.
        let to = Placement {
            pos: [103.0, 196.0, 12.0],
            orientation: 1.0,
            rotation: None,
        };
        let items = move_spawn(&mut conn, world, SpawnKind::Creature, 7, &to, true).unwrap();
        // The spawn and its two waypoints; guid 8's path stays.
        assert_eq!(items.len(), 3);
        let id = h.record(&mut conn, "Move", None, &items).unwrap();
        let w = q(world);
        assert_eq!(
            num(&mut conn, &format!("SELECT * FROM {w}.`creature` WHERE `guid` = 7")),
            vec![7.0, 103.0, 196.0, 12.0, 1.0]
        );
        assert_eq!(
            num(
                &mut conn,
                &format!("SELECT * FROM {w}.`creature_movement` WHERE `id` = 7 AND `point` = 2")
            ),
            vec![7.0, 2.0, 113.0, 206.0, 13.0, 100.0]
        );
        assert_eq!(
            num(&mut conn, &format!("SELECT * FROM {w}.`creature_movement` WHERE `id` = 8")),
            vec![8.0, 1.0, 5.0, 5.0, 5.0, 100.0]
        );
        // Without the path, only the spawn moves; the same spot again is no change.
        let items = move_spawn(&mut conn, world, SpawnKind::Creature, 7, &to, false).unwrap();
        assert!(items.is_empty());

        h.undo(&mut conn, id).unwrap();
        assert_eq!(
            num(&mut conn, &format!("SELECT * FROM {w}.`creature` WHERE `guid` = 7")),
            vec![7.0, 100.0, 200.0, 10.0, 1.0]
        );
        assert_eq!(
            num(
                &mut conn,
                &format!("SELECT * FROM {w}.`creature_movement` WHERE `id` = 7 AND `point` = 2")
            ),
            vec![7.0, 2.0, 110.0, 210.0, 11.0, 100.0]
        );
        assert_eq!(h.entry_rows(&mut conn, id).unwrap()[0].0, "creature");

        // A gameobject's rotation is written with its facing; a wrapped facing is stored in range.
        let half = std::f32::consts::FRAC_PI_4;
        let to = Placement {
            pos: [1.0, 2.0, 3.0],
            orientation: std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU,
            rotation: Some([0.0, 0.0, half.sin(), half.cos()]),
        };
        let items = move_spawn(&mut conn, world, SpawnKind::GameObject, 9, &to, true).unwrap();
        h.record(&mut conn, "Turn", None, &items).unwrap();
        let got = num(&mut conn, &format!("SELECT * FROM {w}.`gameobject` WHERE `guid` = 9"));
        assert!((got[4] - std::f64::consts::FRAC_PI_2).abs() < 1e-5, "{got:?}");
        assert!((got[7] - half.sin() as f64).abs() < 1e-6);
        assert!((got[8] - half.cos() as f64).abs() < 1e-6);

        for db in [world, meta] {
            conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        let _ = std::fs::remove_dir_all(root);
    }
    /// VMaNGOS' own `creature` and `gameobject` columns, so the typed defaults are checked
    /// against the real shapes.
    const CREATURE_DDL: &str = "CREATE TABLE {w}.`creature` (\
        `guid` int(10) unsigned NOT NULL AUTO_INCREMENT, `id` mediumint(8) unsigned NOT NULL DEFAULT 0, \
        `id2` mediumint(8) unsigned NOT NULL DEFAULT 0, `id3` mediumint(8) unsigned NOT NULL DEFAULT 0, \
        `id4` mediumint(8) unsigned NOT NULL DEFAULT 0, `id5` mediumint(8) unsigned NOT NULL DEFAULT 0, \
        `map` smallint(5) unsigned NOT NULL DEFAULT 0, `position_x` float NOT NULL DEFAULT 0, \
        `position_y` float NOT NULL DEFAULT 0, `position_z` float NOT NULL DEFAULT 0, \
        `orientation` float NOT NULL DEFAULT 0, `spawntimesecsmin` int(10) unsigned NOT NULL DEFAULT 120, \
        `spawntimesecsmax` int(10) unsigned NOT NULL DEFAULT 120, `wander_distance` float NOT NULL DEFAULT 5, \
        `health_percent` float NOT NULL DEFAULT 100, `mana_percent` float unsigned NOT NULL DEFAULT 100, \
        `movement_type` tinyint(3) unsigned NOT NULL DEFAULT 0, `spawn_flags` int(10) unsigned NOT NULL DEFAULT 0, \
        `visibility_mod` float NOT NULL DEFAULT 0, `patch_min` tinyint(3) unsigned NOT NULL DEFAULT 0, \
        `patch_max` tinyint(3) unsigned NOT NULL DEFAULT 10, PRIMARY KEY (`guid`)) ENGINE=MyISAM";
    const GAMEOBJECT_DDL: &str = "CREATE TABLE {w}.`gameobject` (\
        `guid` int(10) unsigned NOT NULL AUTO_INCREMENT, `id` mediumint(8) unsigned NOT NULL DEFAULT 0, \
        `map` smallint(5) unsigned NOT NULL DEFAULT 0, `position_x` float NOT NULL DEFAULT 0, \
        `position_y` float NOT NULL DEFAULT 0, `position_z` float NOT NULL DEFAULT 0, \
        `orientation` float NOT NULL DEFAULT 0, `rotation0` float NOT NULL DEFAULT 0, \
        `rotation1` float NOT NULL DEFAULT 0, `rotation2` float NOT NULL DEFAULT 0, \
        `rotation3` float NOT NULL DEFAULT 0, `spawntimesecsmin` int(11) NOT NULL DEFAULT 0, \
        `spawntimesecsmax` int(11) NOT NULL DEFAULT 0, `animprogress` tinyint(3) unsigned NOT NULL DEFAULT 0, \
        `state` tinyint(3) unsigned NOT NULL DEFAULT 0, `spawn_flags` int(10) unsigned NOT NULL DEFAULT 0, \
        `visibility_mod` float NOT NULL DEFAULT 0, `patch_min` tinyint(3) unsigned NOT NULL DEFAULT 0, \
        `patch_max` tinyint(3) unsigned NOT NULL DEFAULT 10, PRIMARY KEY (`guid`)) ENGINE=MyISAM";

    #[test]
    fn an_added_spawn_takes_the_next_guid_and_undoes() {
        let Some(mut conn) = connect() else { return };
        let (world, real, meta) = ("forge_test_add_w", "forge_test_add_r", "forge_test_add_m");
        for db in [world, real, meta] {
            conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        for db in [world, real] {
            conn.query_drop(format!("CREATE DATABASE {}", q(db))).unwrap();
            for ddl in [CREATURE_DDL, GAMEOBJECT_DDL] {
                conn.query_drop(ddl.replace("{w}", &q(db))).unwrap();
            }
        }
        conn.query_drop(format!("INSERT INTO {}.`creature` (`guid`, `id`) VALUES (40, 1)", q(world)))
            .unwrap();
        conn.query_drop(format!("INSERT INTO {}.`creature` (`guid`, `id`) VALUES (41, 1)", q(real)))
            .unwrap();
        History::ensure_schema(&mut conn, meta).unwrap();
        let root = crate::store::tests::temp_dir("add");
        let mut h = History::new(meta, world, &root).unwrap();

        // Creature: guid past both databases; random movement wanders 5 yd.
        let guid = next_guid(&mut conn, world, real, SpawnKind::Creature).unwrap();
        assert_eq!(guid, 42);
        let new = NewSpawn {
            kind: SpawnKind::Creature,
            entry: 448,
            map: 1,
            at: Placement {
                pos: [10.5, -20.25, 3.0],
                orientation: -1.0,
                rotation: None,
            },
            movement_type: 1,
        };
        let items = add_spawn(&mut conn, world, guid, &new).unwrap();
        let id = h.record(&mut conn, "Add", None, &items).unwrap();
        let w = q(world);
        let got = num(&mut conn, &format!("SELECT * FROM {w}.`creature` WHERE `guid` = 42"));
        let facing = (std::f32::consts::TAU - 1.0) as f64;
        let want = [
            42.0, 448.0, 0.0, 0.0, 0.0, 0.0, 1.0, 10.5, -20.25, 3.0, facing, 300.0, 300.0, 5.0,
            100.0, 100.0, 1.0, 0.0, 0.0, 0.0, 10.0,
        ];
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-5, "{got:?}");
        }
        // The stored row is exactly what the history wrote: undo and redo go through.
        h.undo(&mut conn, id).unwrap();
        assert!(read_rows(&mut conn, &format!("SELECT * FROM {w}.`creature` WHERE `guid` = 42"), vec![])
            .unwrap()
            .is_empty());
        h.redo(&mut conn, id).unwrap();

        // Gameobject: the rotation the server derives from the facing.
        let guid = next_guid(&mut conn, world, real, SpawnKind::GameObject).unwrap();
        assert_eq!(guid, 1);
        let new = NewSpawn {
            kind: SpawnKind::GameObject,
            entry: 1731,
            map: 0,
            at: Placement {
                pos: [1.0, 2.0, 3.0],
                orientation: std::f32::consts::FRAC_PI_2,
                rotation: None,
            },
            movement_type: 0,
        };
        let items = add_spawn(&mut conn, world, guid, &new).unwrap();
        let id = h.record(&mut conn, "Add", None, &items).unwrap();
        let got = num(&mut conn, &format!("SELECT * FROM {w}.`gameobject` WHERE `guid` = 1"));
        let half = std::f64::consts::FRAC_PI_4;
        assert!((got[9] - half.sin()).abs() < 1e-6 && (got[10] - half.cos()).abs() < 1e-6);
        assert_eq!(&got[11..15], &[0.0, 0.0, 100.0, 1.0]);
        h.undo(&mut conn, id).unwrap();

        for db in [world, real, meta] {
            conn.query_drop(format!("DROP DATABASE IF EXISTS {}", q(db))).unwrap();
        }
        let _ = std::fs::remove_dir_all(root);
    }
}
