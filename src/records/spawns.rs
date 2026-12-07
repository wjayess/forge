//! A spawn's rows: adding one, moving or turning one, and deleting some, each returned as
//! the rows to change ([`crate::changes::history::Item`]) for the database thread to record.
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

use mysql::{Conn, Value};

use crate::changes::history::{q, read_rows, HistoryError, Item};
use crate::records::sql::{default_row, has_column, next_id};

/// What a spawn is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpawnKind {
    Creature,
    GameObject,
}

impl SpawnKind {
    /// What one is called in a change's name: "creature", "gameobject".
    pub fn word(self) -> &'static str {
        match self {
            SpawnKind::Creature => "creature",
            SpawnKind::GameObject => "gameobject",
        }
    }

    /// The table its spawns are rows of (named as it is called).
    pub fn table(self) -> &'static str {
        self.word()
    }

    /// The kind whose spawns are rows of `table`.
    pub fn of_table(table: &str) -> Option<Self> {
        [SpawnKind::Creature, SpawnKind::GameObject].into_iter().find(|kind| kind.table() == table)
    }
}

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
                let id = crate::changes::history::row_to_json(&row);
                if seen.insert((table.to_string(), id)) {
                    items.push(Item {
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
    let table = kind.table();
    let Some(before) = read_rows(
        conn,
        &format!("SELECT * FROM {}.{} WHERE `guid` = ?", q(world), q(table)),
        vec![Value::from(guid)],
    )?
    .into_iter()
    .next() else {
        return Err(HistoryError::Other(format!(
            "{table} guid {guid} isn't there any more"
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
        items.push(Item {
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
                items.push(Item {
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

/// The guid a new spawn gets: one past the highest.
pub fn next_guid(conn: &mut Conn, world: &str, kind: SpawnKind) -> Result<u32, HistoryError> {
    next_id(conn, world, kind.table(), "guid")
}

/// The history item that adds this spawn as `guid` to `world`: the table's defaults, then the
/// values forge sets.
pub fn add_spawn(
    conn: &mut Conn,
    world: &str,
    guid: u32,
    new: &NewSpawn,
) -> Result<Vec<Item>, HistoryError> {
    let table = new.kind.table();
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
    Ok(vec![Item {
        table: table.into(),
        before: None,
        after: Some(row),
    }])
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
#[path = "spawns_db_tests.rs"]
mod db_tests;
