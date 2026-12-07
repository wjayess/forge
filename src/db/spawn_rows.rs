//! Spawns and templates as the world view needs them: the templates read at connect, a
//! map's spawns joined to them ([`Session::build_spawns`]), Find spawn, and the spawn edits
//! (add, move, delete) made through the history.

use super::*;

/// One row of `creature` or `gameobject`, joined to its template's display fields.
#[derive(Clone, Debug)]
pub struct Spawn {
    pub kind: SpawnKind,
    pub guid: u32,
    pub entry: u32,
    pub map: u32,
    /// WoW world coordinates.
    pub pos: [f32; 3],
    pub orientation: f32,
    pub name: String,
    /// Creature subname (`<Innkeeper>`); gameobjects have none.
    pub subname: String,
    /// Creature level range; gameobjects carry (0, 0).
    pub level: (u32, u32),
    /// `display_id1` for creatures, `displayId` for gameobjects.
    pub display_id: u32,
    /// Creature `rank` (0 normal … 3 boss) or gameobject `type`.
    pub type_or_rank: u32,
    /// The template's size: creature `display_scale1` (0 = the DBC's scale, as vmangos falls
    /// back), gameobject `size`.
    pub scale: f32,
    /// A gameobject's `rotation0..3` quaternion (x, y, z, w) in WoW space; creatures `None`.
    pub rotation: Option<[f32; 4]>,
    /// A creature's held items: main hand, off hand, ranged (`creature_equip_template`).
    pub equip: [EquipItem; 3],
    /// The `CreatureDisplayInfo` id a creature rides, 0 for none.
    pub mount_display: u32,
    /// `UNIT_STAND_STATE`: 0 stand, 1 sit, 3 sleep, 8 kneel, … (`creature_addon`).
    pub stand_state: u8,
    /// `SHEATH_STATE`: 0 unarmed (sheathed), 1 melee drawn, 2 ranged drawn. vmangos' default
    /// without an addon row is 1.
    pub sheath_state: u8,
    /// The template's `FactionTemplate.dbc` id, which colours its ring and name; 0 for none.
    pub faction: u32,
}

/// A template, as the Add spawn picker lists it.
#[derive(Clone, Debug)]
pub struct TemplateEntry {
    pub kind: SpawnKind,
    pub entry: u32,
    pub name: String,
    /// Creature subname, or empty.
    pub subname: String,
    /// "Level 10–12" or the gameobject's type number.
    pub level: (u32, u32),
    pub go_type: u32,
    /// A creature's `npc_flags` (as loaded at connect).
    pub npc_flags: u32,
    /// Lowercased name, for search.
    pub name_lc: String,
}

/// One held item: what it looks like and how it hangs.
#[derive(Clone, Copy, Debug, Default)]
pub struct EquipItem {
    /// `ItemDisplayInfo` id, 0 for an empty slot.
    pub display: u32,
    /// `item_template.inventory_type` (14 shield, 15 ranged, …).
    pub inv_type: u8,
    /// `item_template.sheath`: where it rests when not drawn.
    pub sheath: u8,
}

/// Where a dungeon or other instance map is entered: an `areatrigger_teleport` row's target, the
/// spot the server puts a player who walks through that entrance.
#[derive(Clone, Debug)]
pub struct Entrance {
    /// "Scarlet Monastery Armory - Entrance".
    pub name: String,
    pub map: u32,
    /// WoW coordinates.
    pub pos: [f32; 3],
}

/// Spawns per template (in this patch), for the editors' Go to buttons.
#[derive(Clone, Default)]
pub struct SpawnCounts {
    pub creatures: Arc<HashMap<u32, u32>>,
    pub objects: Arc<HashMap<u32, u32>>,
}

impl SpawnCounts {
    pub fn get(&self, kind: SpawnKind, entry: u32) -> u32 {
        let map = match kind {
            SpawnKind::Creature => &self.creatures,
            SpawnKind::GameObject => &self.objects,
        };
        map.get(&entry).copied().unwrap_or(0)
    }
}

/// A spawn Find spawn found ([`Db::search_spawns`]).
#[derive(Clone, Debug)]
pub struct SpawnHit {
    pub kind: SpawnKind,
    pub entry: u32,
    pub guid: u32,
    pub map: u32,
    pub pos: [f32; 3],
    /// The explore flag of the area it stands in, from the server's map files (`None`: not
    /// found): [`crate::world::server_areas::area_of_flag`] names it.
    pub area_flag: Option<u32>,
}

/// A spawn to go to ([`Db::find_spawn`]).
#[derive(Clone, Debug)]
pub struct FoundSpawn {
    pub kind: SpawnKind,
    pub entry: u32,
    pub map: u32,
    pub pos: [f32; 3],
}

/// Every entry's newest row at or below `patch`: rows come in patch order, so the last one read
/// for an entry wins.
pub(super) type CreatureTemplateRow = (i64, String, String, i64, i64, i64, i64, f64, i64, i64, i64, i64);

pub(super) fn load_creature_templates(
    conn: &mut Conn,
    patch: u32,
) -> mysql::Result<HashMap<u32, CreatureTemplate>> {
    let rows: Vec<CreatureTemplateRow> = conn.exec(
        "SELECT `entry`, COALESCE(`name`, ''), COALESCE(`subname`, ''), `level_min`, `level_max`, \
                `display_id1`, `rank`, `display_scale1`, `equipment_id`, `mount_display_id`, \
                `faction`, `movement_type` \
         FROM `creature_template` WHERE `patch` <= ? ORDER BY `entry`, `patch`",
        (patch,),
    )?;
    let mut out = HashMap::with_capacity(rows.len());
    for (
        entry,
        name,
        subname,
        level_min,
        level_max,
        display_id,
        rank,
        display_scale,
        equip,
        mount,
        faction,
        movement,
    ) in rows
    {
        out.insert(
            entry as u32,
            CreatureTemplate {
                name,
                subname,
                level_min: level_min as u32,
                level_max: level_max as u32,
                display_id: display_id as u32,
                rank: rank as u32,
                display_scale: display_scale as f32,
                equipment_id: equip.max(0) as u32,
                mount_display: mount.max(0) as u32,
                faction: faction.max(0) as u32,
                movement_type: movement.clamp(0, 255) as u8,
                npc_flags: 0,
            },
        );
    }
    // A row reads 12 columns at most: the flags come apart, newest row at or below `patch`.
    let flags: Vec<(i64, i64)> = conn.exec(
        "SELECT `entry`, `npc_flags` FROM `creature_template` WHERE `patch` <= ? \
         ORDER BY `entry`, `patch`",
        (patch,),
    )?;
    for (entry, f) in flags {
        if let Some(t) = out.get_mut(&(entry as u32)) {
            t.npc_flags = f.max(0) as u32;
        }
    }
    Ok(out)
}

pub(super) fn load_gameobject_templates(
    conn: &mut Conn,
    patch: u32,
) -> mysql::Result<HashMap<u32, GameObjectTemplate>> {
    let rows: Vec<(i64, i64, i64, String, f64)> = conn.exec(
        "SELECT `entry`, `type`, `displayId`, COALESCE(`name`, ''), `size` \
         FROM `gameobject_template` WHERE `patch` <= ? ORDER BY `entry`, `patch`",
        (patch,),
    )?;
    let mut out = HashMap::with_capacity(rows.len());
    for (entry, kind, display_id, name, size) in rows {
        out.insert(
            entry as u32,
            GameObjectTemplate {
                name,
                kind: kind as u32,
                display_id: display_id as u32,
                size: size as f32,
            },
        );
    }
    Ok(out)
}

/// Every `areatrigger_teleport` row's target, the newest row at or below `patch` per trigger,
/// sorted by map then name.
pub(super) fn load_entrances(conn: &mut Conn, patch: u32) -> mysql::Result<Vec<Entrance>> {
    let rows: Vec<(i64, String, i64, f64, f64, f64)> = conn.exec(
        "SELECT `id`, COALESCE(`name`, ''), `target_map`, `target_position_x`, \
                `target_position_y`, `target_position_z` \
         FROM `areatrigger_teleport` WHERE `patch` <= ? ORDER BY `id`, `patch`",
        (patch,),
    )?;
    let mut by_id: HashMap<i64, Entrance> = HashMap::new();
    for (id, name, map, x, y, z) in rows {
        by_id.insert(
            id,
            Entrance {
                name,
                map: map.max(0) as u32,
                pos: [x as f32, y as f32, z as f32],
            },
        );
    }
    let mut out: Vec<Entrance> = by_id.into_values().collect();
    out.sort_by(|a, b| a.map.cmp(&b.map).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

/// Equipment id → its first row's items (vmangos picks among rows by probability; the viewer
/// shows the likeliest).
pub(super) fn load_equipment(conn: &mut Conn, patch: u32) -> mysql::Result<HashMap<u32, [u32; 3]>> {
    let rows: Vec<(i64, i64, i64, i64)> = conn.exec(
        "SELECT `entry`, `item1`, `item2`, `item3` FROM `creature_equip_template` \
         WHERE ? BETWEEN `patch_min` AND `patch_max` ORDER BY `entry`, `probability` DESC",
        (patch,),
    )?;
    let mut out = HashMap::with_capacity(rows.len());
    for (entry, a, b, c) in rows {
        out.entry(entry as u32)
            .or_insert([a.max(0) as u32, b.max(0) as u32, c.max(0) as u32]);
    }
    Ok(out)
}

/// Item entry → (display id, inventory type, sheath), the newest row at or below `patch`.
pub(super) fn load_items(conn: &mut Conn, patch: u32) -> mysql::Result<HashMap<u32, (u32, u8, u8)>> {
    let rows: Vec<(i64, i64, i64, i64)> = conn.exec(
        "SELECT `entry`, `display_id`, `inventory_type`, `sheath` FROM `item_template` \
         WHERE `patch` <= ? ORDER BY `entry`, `patch`",
        (patch,),
    )?;
    let mut out = HashMap::with_capacity(rows.len());
    for (entry, display, inv, sheath) in rows {
        out.insert(
            entry as u32,
            (display.max(0) as u32, inv.max(0) as u8, sheath.max(0) as u8),
        );
    }
    Ok(out)
}

/// The map's `creature_addon` rows by guid; none if the table differs from what forge expects.
pub(super) fn load_addons(conn: &mut Conn, map: u32) -> HashMap<u32, Addon> {
    read_addons(
        conn,
        "JOIN `creature` c ON c.`guid` = a.`guid` WHERE c.`map` = ?",
        vec![map.into()],
    )
}

/// `creature_addon` rows (`a`) picked by `filter`.
pub(super) fn read_addons(conn: &mut Conn, filter: &str, params: Vec<mysql::Value>) -> HashMap<u32, Addon> {
    let rows: mysql::Result<Vec<AddonRow>> = conn.exec(
        format!(
            "SELECT a.`guid`, a.`display_id`, a.`mount_display_id`, a.`equipment_id`, \
                    a.`stand_state`, a.`sheath_state` FROM `creature_addon` a {filter}"
        ),
        params,
    );
    match rows {
        Ok(rows) => rows
            .into_iter()
            .map(|(guid, display, mount, equip, stand, sheath)| {
                (
                    guid as u32,
                    Addon {
                        display_id: display.max(0) as u32,
                        mount_display: mount,
                        equipment_id: equip,
                        stand_state: stand.clamp(0, 255) as u8,
                        sheath_state: sheath.clamp(0, 255) as u8,
                    },
                )
            })
            .collect(),
        Err(e) => {
            bevy::log::warn!("forge: reading creature_addon: {e}; spawns use template defaults");
            HashMap::new()
        }
    }
}

/// A `creature_addon` row: guid, display, mount display, equipment, stand state, sheath state.
pub(super) type AddonRow = (i64, i64, i64, i64, i64, i64);

/// A `creature` row as [`CREATURE_SELECT`] reads it: guid, entry, map, x, y, z, facing.
pub(super) type CreatureRow = (i64, i64, i64, f64, f64, f64, f64);

/// A `gameobject` row as [`GAMEOBJECT_SELECT`] reads it: guid, entry, map, x, y, z, facing,
/// then its `rotation0..3` quaternion.
pub(super) type GameObjectRow = (i64, i64, i64, f64, f64, f64, f64, f64, f64, f64, f64);

pub(super) const CREATURE_SELECT: &str = "SELECT `guid`, `id`, `map`, `position_x`, `position_y`, \
     `position_z`, `orientation` FROM `creature`";

pub(super) const GAMEOBJECT_SELECT: &str = "SELECT `guid`, `id`, `map`, `position_x`, `position_y`, \
     `position_z`, `orientation`, `rotation0`, `rotation1`, `rotation2`, `rotation3` \
     FROM `gameobject`";

/// What the app asks about spawns.
impl Session {
    /// Delete spawns (and everything hanging off them) as one change called `label`.
    pub(super) fn delete_spawns(&mut self, kind: SpawnKind, guids: &[u32], label: &str) {
        match self.write_delete(kind, guids, label) {
            Ok(n) => self.send(DbEvent::Changed {
                removed: guids.iter().map(|&g| (kind, g)).collect(),
                updated: Vec::new(),
                reload: false,
                message: format!("{label} ({n} rows). Ctrl+Z undoes it."),
            }),
            Err(e) => self.notice(format!("{label}: not done. {e}")),
        }
        self.send_history();
    }

    /// Move or turn a spawn (with `with_path`, a creature's waypoints too) as one change
    /// called `label`.
    pub(super) fn move_spawn(&mut self, kind: SpawnKind, guid: u32, to: &spawns::Placement, with_path: bool, label: &str) {
        let message = match self.write_move(kind, guid, to, with_path, label) {
            Ok(0) => format!("{label}: it's already there."),
            Ok(1) => format!("{label}. Ctrl+Z undoes it."),
            Ok(n) => format!("{label}, with {} waypoint(s). Ctrl+Z undoes it.", n - 1),
            Err(e) => format!("{label}: not done. {e}"),
        };
        // The spawn as the game has it now, so the view matches (and a failed move goes back).
        let updated = self.load_spawn(kind, guid);
        let removed = if updated.is_empty() { vec![(kind, guid)] } else { Vec::new() };
        self.send(DbEvent::Changed { removed, updated, reload: false, message });
        self.send_history();
    }

    /// A not-yet-saved spawn of this template (guid 0), to show while it is placed.
    pub(super) fn draft_spawn(&self, kind: SpawnKind, entry: u32) {
        self.send(DbEvent::Draft(self.build_draft(kind, entry)));
    }

    /// Add a spawn of this template as one change.
    pub(super) fn add_spawn(&mut self, kind: SpawnKind, entry: u32, map: u32, at: &spawns::Placement) {
        match self.write_add(kind, entry, map, at) {
            Ok(guid) => {
                let updated = self.load_spawn(kind, guid);
                let name = updated.first().map_or(String::new(), |sp| sp.name.clone());
                self.send(DbEvent::Changed { removed: Vec::new(), updated, reload: false, message: format!("Added {name} (guid {guid}). Ctrl+Z undoes it.") });
            }
            Err(e) => self.notice(format!("Add spawn: not done. {e}")),
        }
        self.send_history();
    }

    /// How many spawns each creature and gameobject template has (the editors' Go to).
    pub(super) fn spawn_counts(&mut self) {
        match self.count_spawns() {
            Ok(counts) => self.send(DbEvent::SpawnCounts(counts)),
            Err(e) => self.notice(format!("Counting spawns: {e}")),
        }
    }

    /// The spawn of this template to go to: the nearest to `pos` on `map`, else the first.
    pub(super) fn find_spawn(&mut self, kind: SpawnKind, entry: u32, map: u32, pos: [f32; 3]) {
        let found = self.nearest_spawn(kind, entry, map, pos).map_err(|e| e.to_string()).and_then(|f| f.ok_or_else(|| "it has no spawns".to_string()));
        self.send(DbEvent::FoundSpawn(found));
    }

    /// Every spawn on every map of these templates, or with this guid or entry (Find spawn);
    /// `seq` numbers the answer.
    pub(super) fn search_spawns(&mut self, seq: u64, creatures: &[u32], objects: &[u32], number: Option<u32>) {
        let found = self.matching_spawns(creatures, objects, number).map_err(|e| e.to_string());
        self.send(DbEvent::SpawnsFound(seq, found));
    }

    /// One spawn as the game has it now (empty: it is gone).
    fn load_spawn(&mut self, kind: SpawnKind, guid: u32) -> Vec<Spawn> {
        let read = match kind {
            SpawnKind::Creature => self.load_spawns_by_guid(&[guid], &[]),
            SpawnKind::GameObject => self.load_spawns_by_guid(&[], &[guid]),
        };
        read.unwrap_or_default()
    }
}

/// Reading and writing spawn rows.
impl Session {
    /// Delete spawns through the history; returns the number of rows removed.
    fn write_delete(&mut self, kind: SpawnKind, guids: &[u32], label: &str) -> Result<usize, String> {
        let items = spawns::delete_spawns(&mut self.conn, &self.world, kind, guids).map_err(|e| e.to_string())?;
        if items.is_empty() {
            return Err("those spawns are already gone".into());
        }
        self.history.record(&mut self.conn, label, &items).map_err(|e| e.to_string())?;
        Ok(items.len())
    }

    /// Move a spawn through the history; returns the number of rows changed (0: nothing to do).
    fn write_move(&mut self, kind: SpawnKind, guid: u32, to: &spawns::Placement, with_path: bool, label: &str) -> Result<usize, String> {
        let items = spawns::move_spawn(&mut self.conn, &self.world, kind, guid, to, with_path).map_err(|e| e.to_string())?;
        if !items.is_empty() {
            self.history.record(&mut self.conn, label, &items).map_err(|e| e.to_string())?;
        }
        Ok(items.len())
    }

    /// Every template for the picker, by name then entry.
    pub(super) fn template_list(&self) -> Vec<TemplateEntry> {
        let mut out: Vec<TemplateEntry> = self
            .creatures
            .iter()
            .map(|(&entry, t)| TemplateEntry {
                kind: SpawnKind::Creature,
                entry,
                name: t.name.clone(),
                subname: t.subname.clone(),
                level: (t.level_min, t.level_max),
                go_type: 0,
                npc_flags: t.npc_flags,
                name_lc: t.name.to_lowercase(),
            })
            .chain(self.gameobjects.iter().map(|(&entry, t)| TemplateEntry {
                kind: SpawnKind::GameObject,
                entry,
                name: t.name.clone(),
                subname: String::new(),
                level: (0, 0),
                go_type: t.kind,
                npc_flags: 0,
                name_lc: t.name.to_lowercase(),
            }))
            .collect();
        out.sort_by(|a, b| a.name_lc.cmp(&b.name_lc).then(a.entry.cmp(&b.entry)));
        out
    }

    /// A spawn of this template as it would look placed (guid 0, at the origin), from the same rules
    /// as loaded spawns.
    fn build_draft(&self, kind: SpawnKind, entry: u32) -> Result<Spawn, String> {
        let (c, g): (Vec<CreatureRow>, Vec<GameObjectRow>) = match kind {
            SpawnKind::Creature => {
                if !self.creatures.contains_key(&entry) {
                    return Err(format!("no creature template {entry}"));
                }
                (vec![(0, entry as i64, 0, 0.0, 0.0, 0.0, 0.0)], vec![])
            }
            SpawnKind::GameObject => {
                if !self.gameobjects.contains_key(&entry) {
                    return Err(format!("no gameobject template {entry}"));
                }
                (
                    vec![],
                    vec![(0, entry as i64, 0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)],
                )
            }
        };
        self.build_spawns(c, g, &HashMap::new())
            .into_iter()
            .next()
            .ok_or_else(|| "nothing to draft".to_string())
    }

    /// Add a spawn through the history; returns its guid.
    fn write_add(&mut self, kind: SpawnKind, entry: u32, map: u32, at: &spawns::Placement) -> Result<u32, String> {
        let movement_type = match kind {
            SpawnKind::Creature => self.creatures.get(&entry).ok_or_else(|| format!("no creature template {entry}"))?.movement_type,
            SpawnKind::GameObject => 0,
        };
        let guid = spawns::next_guid(&mut self.conn, &self.world, kind).map_err(|e| e.to_string())?;
        let new = spawns::NewSpawn { kind, entry, map, at: *at, movement_type };
        let items = spawns::add_spawn(&mut self.conn, &self.world, guid, &new).map_err(|e| e.to_string())?;
        let name = match kind {
            SpawnKind::Creature => self.creatures.get(&entry).map(|t| t.name.clone()),
            SpawnKind::GameObject => self.gameobjects.get(&entry).map(|t| t.name.clone()),
        }
        .unwrap_or_else(|| format!("entry {entry}"));
        let label = format!("Add {} {name} (guid {guid})", kind.word());
        self.history.record(&mut self.conn, &label, &items).map_err(|e| e.to_string())?;
        Ok(guid)
    }

    /// A creature's held items from an equipment id.
    fn equip_items(&self, equipment_id: u32) -> [EquipItem; 3] {
        let mut out = [EquipItem::default(); 3];
        let Some(entries) = self.equipment.get(&equipment_id) else {
            return out;
        };
        for (slot, &entry) in entries.iter().enumerate() {
            if let Some(&(display, inv_type, sheath)) = self.items.get(&entry) {
                out[slot] = EquipItem { display, inv_type, sheath };
            }
        }
        out
    }

    /// Every spawn in the server's patch, on any map, of these creature or gameobject templates, or
    /// with `number` as its guid or entry.
    fn matching_spawns(&mut self, creatures: &[u32], objects: &[u32], number: Option<u32>) -> mysql::Result<Vec<SpawnHit>> {
        let world = q(&self.world);
        let patch = self.patch;
        let mut out = Vec::new();
        for (kind, table, entries) in [(SpawnKind::Creature, "`creature`", creatures), (SpawnKind::GameObject, "`gameobject`", objects)] {
            let mut which: Vec<String> = Vec::new();
            if !entries.is_empty() {
                let list: Vec<String> = entries.iter().map(u32::to_string).collect();
                which.push(format!("`id` IN ({})", list.join(",")));
            }
            if let Some(n) = number {
                which.push(format!("`guid` = {n} OR `id` = {n}"));
            }
            if which.is_empty() {
                continue;
            }
            let rows: Vec<(u32, u32, u32, f32, f32, f32)> = self.conn.exec(
                format!(
                    "SELECT `guid`, `id`, `map`, `position_x`, `position_y`, `position_z` FROM {world}.{table} \
                     WHERE `patch_min` <= ? AND `patch_max` >= ? AND ({})",
                    which.join(" OR ")
                ),
                (patch, patch),
            )?;
            out.extend(rows.into_iter().map(|(guid, entry, map, x, y, z)| SpawnHit { kind, entry, guid, map, pos: [x, y, z], area_flag: None }));
        }
        if let Some(data) = &self.folder.server_data {
            for h in &mut out {
                h.area_flag = self.areas.flag(data, h.map, h.pos[0], h.pos[1]);
            }
        }
        Ok(out)
    }

    fn count_spawns(&mut self) -> mysql::Result<SpawnCounts> {
        let world = q(&self.world);
        let patch = self.patch;
        let mut count = |table: &str| -> mysql::Result<Arc<HashMap<u32, u32>>> {
            let rows: Vec<(u32, u32)> = self.conn.exec(
                format!(
                    "SELECT `id`, COUNT(*) FROM {world}.{table} \
                     WHERE `patch_min` <= ? AND `patch_max` >= ? GROUP BY `id`"
                ),
                (patch, patch),
            )?;
            Ok(Arc::new(rows.into_iter().collect()))
        };
        Ok(SpawnCounts {
            creatures: count("`creature`")?,
            objects: count("`gameobject`")?,
        })
    }

    /// The spawn of `entry` nearest to `pos` on `map`; with none there, the lowest guid anywhere.
    fn nearest_spawn(
        &mut self,
        kind: SpawnKind,
        entry: u32,
        map: u32,
        pos: [f32; 3],
    ) -> mysql::Result<Option<FoundSpawn>> {
        let world = q(&self.world);
        let table = q(kind.table());
        let [x, y, z] = pos.map(f64::from);
        let row: Option<(u32, f32, f32, f32)> = self.conn.exec_first(
            format!(
                "SELECT `map`, `position_x`, `position_y`, `position_z` FROM {world}.{table} \
                 WHERE `id` = ? AND `patch_min` <= ? AND `patch_max` >= ? \
                 ORDER BY `map` <> ?, \
                 POW(`position_x` - ?, 2) + POW(`position_y` - ?, 2) + POW(`position_z` - ?, 2), \
                 `guid` LIMIT 1"
            ),
            (entry, self.patch, self.patch, map, x, y, z),
        )?;
        Ok(row.map(|(map, px, py, pz)| FoundSpawn {
            kind,
            entry,
            map,
            pos: [px, py, pz],
        }))
    }

    pub(super) fn load_spawns(&mut self, map: u32) -> mysql::Result<Vec<Spawn>> {
        let patch = self.patch;
        let creatures: Vec<CreatureRow> = self.conn.exec(
            format!("{CREATURE_SELECT} WHERE `map` = ? AND `patch_min` <= ? AND `patch_max` >= ?"),
            (map, patch, patch),
        )?;
        let gameobjects: Vec<GameObjectRow> = self.conn.exec(
            format!("{GAMEOBJECT_SELECT} WHERE `map` = ? AND `patch_min` <= ? AND `patch_max` >= ?"),
            (map, patch, patch),
        )?;
        let addons = load_addons(&mut self.conn, map);
        Ok(self.build_spawns(creatures, gameobjects, &addons))
    }

    /// These spawns as they are now (any map); a guid that is gone, or outside the patch, is left
    /// out.
    pub(super) fn load_spawns_by_guid(
        &mut self,
        creatures: &[u32],
        gameobjects: &[u32],
    ) -> mysql::Result<Vec<Spawn>> {
        let patch = self.patch;
        let mut crows: Vec<CreatureRow> = Vec::new();
        let mut grows: Vec<GameObjectRow> = Vec::new();
        let mut addons = HashMap::new();
        for chunk in creatures.chunks(500) {
            let list = vec!["?"; chunk.len()].join(", ");
            let mut params: Vec<mysql::Value> = chunk.iter().map(|&g| g.into()).collect();
            params.push(patch.into());
            params.push(patch.into());
            crows.extend(self.conn.exec::<CreatureRow, _, _>(
                format!(
                    "{CREATURE_SELECT} WHERE `guid` IN ({list}) \
                     AND `patch_min` <= ? AND `patch_max` >= ?"
                ),
                params,
            )?);
            addons.extend(read_addons(
                &mut self.conn,
                &format!("WHERE a.`guid` IN ({list})"),
                chunk.iter().map(|&g| g.into()).collect(),
            ));
        }
        for chunk in gameobjects.chunks(500) {
            let list = vec!["?"; chunk.len()].join(", ");
            let mut params: Vec<mysql::Value> = chunk.iter().map(|&g| g.into()).collect();
            params.push(patch.into());
            params.push(patch.into());
            grows.extend(self.conn.exec::<GameObjectRow, _, _>(
                format!(
                    "{GAMEOBJECT_SELECT} WHERE `guid` IN ({list}) \
                     AND `patch_min` <= ? AND `patch_max` >= ?"
                ),
                params,
            )?);
        }
        Ok(self.build_spawns(crows, grows, &addons))
    }

    /// Spawn rows joined to their templates and addons.
    fn build_spawns(
        &self,
        creatures: Vec<CreatureRow>,
        gameobjects: Vec<GameObjectRow>,
        addons: &HashMap<u32, Addon>,
    ) -> Vec<Spawn> {
        let mut out = Vec::with_capacity(creatures.len() + gameobjects.len());
        for (guid, entry, map, x, y, z, o) in creatures {
            let (guid, entry) = (guid as u32, entry as u32);
            let t = self.creatures.get(&entry);
            let addon = addons.get(&guid);
            // The server's precedence (`Creature.cpp`): the addon's display, mount and equipment
            // when it sets them (a negative mount or equipment defers to the template).
            let display_id = addon
                .map(|a| a.display_id)
                .filter(|&d| d != 0)
                .or_else(|| t.map(|t| t.display_id))
                .unwrap_or(0);
            let mount_display = match addon {
                Some(a) if a.mount_display >= 0 => a.mount_display as u32,
                _ => t.map_or(0, |t| t.mount_display),
            };
            let equipment_id = match addon {
                Some(a) if a.equipment_id >= 0 => a.equipment_id as u32,
                _ => t.map_or(0, |t| t.equipment_id),
            };
            let name = t
                .map(|t| t.name.clone())
                .unwrap_or_else(|| format!("<missing template {entry}>"));
            out.push(Spawn {
                kind: SpawnKind::Creature,
                guid,
                entry,
                map: map as u32,
                pos: [x as f32, y as f32, z as f32],
                orientation: o as f32,
                name,
                subname: t.map(|t| t.subname.clone()).unwrap_or_default(),
                level: t.map(|t| (t.level_min, t.level_max)).unwrap_or((0, 0)),
                display_id,
                type_or_rank: t.map(|t| t.rank).unwrap_or(0),
                scale: t.map(|t| t.display_scale).unwrap_or(0.0),
                rotation: None,
                equip: if equipment_id != 0 {
                    self.equip_items(equipment_id)
                } else {
                    [EquipItem::default(); 3]
                },
                mount_display,
                stand_state: addon.map_or(0, |a| a.stand_state),
                sheath_state: addon.map_or(1, |a| a.sheath_state),
                faction: t.map_or(0, |t| t.faction),
            });
        }
        for (guid, entry, map, x, y, z, o, r0, r1, r2, r3) in gameobjects {
            let (guid, entry) = (guid as u32, entry as u32);
            let t = self.gameobjects.get(&entry);
            let name = t
                .map(|t| t.name.clone())
                .unwrap_or_else(|| format!("<missing template {entry}>"));
            out.push(Spawn {
                kind: SpawnKind::GameObject,
                guid,
                entry,
                map: map as u32,
                pos: [x as f32, y as f32, z as f32],
                orientation: o as f32,
                name,
                subname: String::new(),
                level: (0, 0),
                display_id: t.map(|t| t.display_id).unwrap_or(0),
                type_or_rank: t.map(|t| t.kind).unwrap_or(0),
                scale: t.map(|t| t.size).unwrap_or(1.0),
                rotation: Some([r0 as f32, r1 as f32, r2 as f32, r3 as f32]),
                equip: [EquipItem::default(); 3],
                mount_display: 0,
                stand_state: 0,
                sheath_state: 0,
                faction: 0,
            });
        }
        out
    }
}
