//! The populated world: every creature and gameobject spawn on the current map, from the VMaNGOS
//! database. Spawns near the camera are drawn with their real models ([`crate::models`]); a spawn
//! whose display has no model, or whose model is still loading, shows a marker instead (amber
//! capsule for creatures, teal cube for gameobjects). A left click picks the nearest spawn under
//! the cursor; the selection gets the game's selection ring at its feet ([`crate::ring`]).
//!
//! The map's whole spawn list is kept as plain data (search needs it), but only spawns near the
//! camera have anything in the engine: models and markers come and go with range, and a coarse
//! grid ([`SpawnStore::near`]) keeps the per-frame passes from walking every spawn.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use benilla_assets::coords::{bevy_to_wow, wow_to_bevy};
use benilla_world::view::WorldCamera;
use benilla_world::world_map::CurrentMap;

use crate::camera::{Looking, UiCapture};
use crate::db::{Db, DbConnected, Spawn, SpawnKind, SpawnsEdited, SpawnsLoaded};

/// The current map's spawns and what the editor is doing with them.
#[derive(Resource, Default)]
pub struct SpawnStore {
    /// The map these spawns belong to.
    pub map: Option<u32>,
    pub spawns: Vec<Spawn>,
    /// Index-parallel with `spawns`: the spawn's marker, only while it is in range without a model.
    pub markers: Vec<Option<Entity>>,
    /// Spawns that have a model or a marker right now, so the streamer can drop them by range.
    pub active: HashSet<usize>,
    /// Spawn indices by [`GRID_CELL`]-yard cell of their WoW (x, y).
    grid: HashMap<(i32, i32), Vec<usize>>,
    /// Index-parallel: the spawn's model instance, while it has one ([`crate::models`]).
    pub models: Vec<Option<Entity>>,
    /// Index-parallel: the spawn's height and footprint radius in yards, its model's once one has
    /// been placed, else the marker's. Picking, labels and the selection ring read them.
    pub heights: Vec<f32>,
    pub radii: Vec<f32>,
    /// Index-parallel: the selection ring's radius in yards and where the overhead name hangs,
    /// from the model once placed ([`crate::models`]).
    pub rings: Vec<f32>,
    pub overheads: Vec<Overhead>,
    /// Index into `spawns`.
    pub selected: Option<usize>,
    /// The request in flight, to drop answers for a map already left.
    pub generation: u64,
    /// A map's spawns have been requested and not yet answered.
    pub loading: Option<u32>,
    pub creature_count: usize,
    pub gameobject_count: usize,
    /// Model roots of deleted spawns, for the model streamer to despawn with their extras.
    pub doomed: Vec<Entity>,
}

impl SpawnStore {
    pub fn selected_spawn(&self) -> Option<&Spawn> {
        self.selected.and_then(|i| self.spawns.get(i))
    }

    /// The spawns whose horizontal distance from `at` (Bevy space) is within `radius` yards.
    pub fn near(&self, at: Vec3, radius: f32) -> Vec<usize> {
        let [x, y, _] = bevy_to_wow(at);
        let cell = |v: f32| (v / GRID_CELL).floor() as i32;
        let (x0, x1, y0, y1) = (
            cell(x - radius),
            cell(x + radius),
            cell(y - radius),
            cell(y + radius),
        );
        let r2 = radius * radius;
        let mut out = Vec::new();
        for cx in x0..=x1 {
            for cy in y0..=y1 {
                let Some(list) = self.grid.get(&(cx, cy)) else {
                    continue;
                };
                out.extend(list.iter().copied().filter(|&i| {
                    let p = self.spawns[i].pos;
                    (p[0] - x).powi(2) + (p[1] - y).powi(2) <= r2
                }));
            }
        }
        out
    }

    /// Take these spawns out (they were deleted): their markers go now, their models through
    /// [`Self::doomed`], and every index-parallel list closes up.
    pub fn remove(&mut self, commands: &mut Commands, gone: &HashSet<(SpawnKind, u32)>) {
        let len = self.spawns.len();
        let keep: Vec<bool> = self
            .spawns
            .iter()
            .map(|s| !gone.contains(&(s.kind, s.guid)))
            .collect();
        if keep.iter().all(|k| *k) {
            return;
        }
        let mut remap: Vec<Option<usize>> = vec![None; len];
        let mut n = 0;
        for i in 0..len {
            if keep[i] {
                remap[i] = Some(n);
                n += 1;
            } else {
                if let Some(m) = self.markers[i] {
                    commands.entity(m).despawn();
                }
                if let Some(root) = self.models[i] {
                    self.doomed.push(root);
                }
            }
        }
        fn retain<T>(v: &mut Vec<T>, keep: &[bool]) {
            let mut i = 0;
            v.retain(|_| {
                let k = keep[i];
                i += 1;
                k
            });
        }
        retain(&mut self.spawns, &keep);
        retain(&mut self.markers, &keep);
        retain(&mut self.models, &keep);
        retain(&mut self.heights, &keep);
        retain(&mut self.radii, &keep);
        retain(&mut self.rings, &keep);
        retain(&mut self.overheads, &keep);
        self.active = self.active.iter().filter_map(|&i| remap[i]).collect();
        self.selected = self.selected.and_then(|i| remap[i]);
        self.grid = build_grid(&self.spawns);
        self.creature_count = self
            .spawns
            .iter()
            .filter(|s| s.kind == SpawnKind::Creature)
            .count();
        self.gameobject_count = self.spawns.len() - self.creature_count;
    }

    /// The spawn's index, by kind and guid.
    pub fn index_of(&self, kind: SpawnKind, guid: u32) -> Option<usize> {
        self.spawns
            .iter()
            .position(|s| s.kind == kind && s.guid == guid)
    }

    /// Move spawn `i` to `pos` (WoW), keeping the grid current.
    pub fn relocate(&mut self, i: usize, pos: [f32; 3]) {
        let Some(s) = self.spawns.get_mut(i) else { return };
        let cell = |p: [f32; 3]| {
            (
                (p[0] / GRID_CELL).floor() as i32,
                (p[1] / GRID_CELL).floor() as i32,
            )
        };
        let (old, new) = (cell(s.pos), cell(pos));
        s.pos = pos;
        if old != new {
            if let Some(list) = self.grid.get_mut(&old) {
                list.retain(|&j| j != i);
            }
            self.grid.entry(new).or_default().push(i);
        }
    }

    /// Put spawn `i`'s model (or marker) where its data says, without placing it again.
    pub fn pose(&self, i: usize, xf: &mut Query<&mut Transform, PoseTargets>) {
        let Some(s) = self.spawns.get(i) else { return };
        if let Some(root) = self.models[i] {
            if let Ok(mut t) = xf.get_mut(root) {
                t.translation = wow_to_bevy(s.pos);
                t.rotation = crate::models::spawn_rotation(s);
            }
        }
        if let Some(m) = self.markers[i] {
            if let Ok(mut t) = xf.get_mut(m) {
                t.translation = marker_center(s);
            }
        }
    }

    /// Take these spawns as they are now: one already here is updated (moved in place, or
    /// placed again when its look changed), a new one is added.
    pub fn upsert(
        &mut self,
        commands: &mut Commands,
        list: Vec<Spawn>,
        xf: &mut Query<&mut Transform, PoseTargets>,
    ) {
        if list.is_empty() {
            return;
        }
        let index: HashMap<(SpawnKind, u32), usize> = self
            .spawns
            .iter()
            .enumerate()
            .map(|(i, s)| ((s.kind, s.guid), i))
            .collect();
        for s in list {
            match index.get(&(s.kind, s.guid)) {
                Some(&i) => {
                    let same = looks_same(&self.spawns[i], &s);
                    self.spawns[i] = s;
                    if same {
                        self.pose(i, xf);
                    } else {
                        // The model streamer places it again next frame.
                        if let Some(root) = self.models[i].take() {
                            self.doomed.push(root);
                        }
                        if let Some(m) = self.markers[i].take() {
                            commands.entity(m).despawn();
                        }
                        self.active.remove(&i);
                    }
                }
                None => {
                    let (h, r) = marker_size(s.kind);
                    self.heights.push(h);
                    self.radii.push(r);
                    self.rings.push(default_ring(s.kind));
                    self.overheads.push(Overhead {
                        point: None,
                        fallback: h,
                    });
                    self.models.push(None);
                    self.markers.push(None);
                    match s.kind {
                        SpawnKind::Creature => self.creature_count += 1,
                        SpawnKind::GameObject => self.gameobject_count += 1,
                    }
                    self.spawns.push(s);
                }
            }
        }
        self.grid = build_grid(&self.spawns);
    }

    /// Drop every marker and model, for a map change or a fresh answer.
    fn clear(&mut self, commands: &mut Commands) {
        for e in self.markers.drain(..).flatten() {
            commands.entity(e).despawn();
        }
        for e in self.models.drain(..).flatten() {
            commands.entity(e).despawn();
        }
        self.spawns.clear();
        self.active.clear();
        self.grid.clear();
        self.heights.clear();
        self.radii.clear();
        self.rings.clear();
        self.overheads.clear();
        self.selected = None;
        self.map = None;
        self.creature_count = 0;
        self.gameobject_count = 0;
    }
}

/// Where a spawn's overhead name hangs: the posed PlayerName point of its model, else a height
/// above its feet (the client's fallback for a model without one).
#[derive(Clone, Copy, Debug)]
pub struct Overhead {
    /// The attachment's bone and bind-space offset, posed by the model root's `RigPose`.
    pub point: Option<(u16, Vec3)>,
    /// Yards above the feet when there is no posed point.
    pub fallback: f32,
}

/// What the view shows.
#[derive(Resource)]
pub struct SpawnFilter {
    pub creatures: bool,
    pub gameobjects: bool,
    /// Creature names.
    pub labels: bool,
    /// Gameobject names: off by default, as the client never names them.
    pub object_labels: bool,
}

impl Default for SpawnFilter {
    fn default() -> Self {
        Self {
            creatures: true,
            gameobjects: true,
            labels: true,
            object_labels: false,
        }
    }
}

impl SpawnFilter {
    pub fn shows(&self, kind: SpawnKind) -> bool {
        match kind {
            SpawnKind::Creature => self.creatures,
            SpawnKind::GameObject => self.gameobjects,
        }
    }
}

/// Ask for a spawn to become the selection, by index into [`SpawnStore::spawns`].
#[derive(Message, Clone, Copy)]
pub struct Select(pub Option<usize>);

/// A spawn's fallback marker.
#[derive(Component)]
pub struct SpawnMarker;

/// What [`SpawnStore::pose`] moves: model roots and markers.
pub type PoseTargets = Or<(With<crate::models::SpawnModel>, With<SpawnMarker>)>;

/// Whether two versions of a spawn look the same (so a move needs no new model).
fn looks_same(a: &Spawn, b: &Spawn) -> bool {
    a.entry == b.entry
        && a.display_id == b.display_id
        && a.scale == b.scale
        && a.mount_display == b.mount_display
        && a.stand_state == b.stand_state
        && a.sheath_state == b.sheath_state
        && a.equip.iter().map(|e| e.display).eq(b.equip.iter().map(|e| e.display))
}

/// The selection ring's size until a model measures it: the client's for a unit without a
/// model, and a fixed one for a gameobject marker.
fn default_ring(kind: SpawnKind) -> f32 {
    match kind {
        SpawnKind::Creature => benilla_formats::DEGENERATE_RING_FOOTPRINT,
        SpawnKind::GameObject => OBJECT_SIZE * 0.75,
    }
}

/// The spawn systems' set, which the model streamer runs after.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SpawnsSet;

/// The size of a [`SpawnStore::near`] grid cell, in yards.
const GRID_CELL: f32 = 64.0;

/// The shared marker meshes and materials.
#[derive(Resource)]
pub struct MarkerAssets {
    creature_mesh: Handle<Mesh>,
    object_mesh: Handle<Mesh>,
    creature: Handle<StandardMaterial>,
    object: Handle<StandardMaterial>,
    selected: Handle<StandardMaterial>,
}

pub struct SpawnsPlugin;

impl Plugin for SpawnsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SpawnStore>()
            .init_resource::<SpawnFilter>()
            .add_message::<Select>()
            .add_systems(Startup, make_marker_assets)
            .add_systems(
                Update,
                (
                    request_on_map_change,
                    receive_spawns,
                    apply_edits,
                    crate::spawn_edit::input,
                    pick,
                    tab_target,
                    apply_selection,
                )
                    .chain()
                    .in_set(SpawnsSet),
            );
    }
}

/// Marker sizes in yards. A creature marker stands on its spawn point like a body would.
const CREATURE_RADIUS: f32 = 0.45;
pub(crate) const CREATURE_HEIGHT: f32 = 2.0;
const OBJECT_SIZE: f32 = 0.9;

fn make_marker_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Unlit, so markers read at night and inside dungeons alike.
    let mat = |c: Color| StandardMaterial {
        base_color: c,
        unlit: true,
        ..default()
    };
    let assets = MarkerAssets {
        creature_mesh: meshes.add(Capsule3d::new(
            CREATURE_RADIUS,
            CREATURE_HEIGHT - 2.0 * CREATURE_RADIUS,
        )),
        object_mesh: meshes.add(Cuboid::new(OBJECT_SIZE, OBJECT_SIZE, OBJECT_SIZE)),
        creature: materials.add(mat(Color::srgb(1.0, 0.72, 0.15))),
        object: materials.add(mat(Color::srgb(0.2, 0.85, 0.85))),
        selected: materials.add(mat(Color::srgb(1.0, 1.0, 1.0))),
    };
    commands.insert_resource(assets);
}

/// Spawn a spawn's marker (shown), in the selection's colour if it is selected.
pub fn spawn_marker(
    commands: &mut Commands,
    assets: &MarkerAssets,
    s: &Spawn,
    selected: bool,
) -> Entity {
    let (mesh, mat) = match s.kind {
        SpawnKind::Creature => (assets.creature_mesh.clone(), assets.creature.clone()),
        SpawnKind::GameObject => (assets.object_mesh.clone(), assets.object.clone()),
    };
    let mat = if selected {
        assets.selected.clone()
    } else {
        mat
    };
    commands
        .spawn((
            Mesh3d(mesh),
            MeshMaterial3d(mat),
            Transform::from_translation(marker_center(s)),
            SpawnMarker,
            Name::new(format!("spawn {} {}", s.guid, s.name)),
        ))
        .id()
}

/// The marker's centre in Bevy space: creatures stand on the point, objects sit on it.
pub(crate) fn marker_center(s: &Spawn) -> Vec3 {
    let base = wow_to_bevy(s.pos);
    match s.kind {
        SpawnKind::Creature => base + Vec3::Y * (CREATURE_HEIGHT * 0.5),
        SpawnKind::GameObject => base + Vec3::Y * (OBJECT_SIZE * 0.5),
    }
}

fn marker_size(kind: SpawnKind) -> (f32, f32) {
    match kind {
        SpawnKind::Creature => (CREATURE_HEIGHT, CREATURE_RADIUS),
        SpawnKind::GameObject => (OBJECT_SIZE, OBJECT_SIZE * 0.5),
    }
}

/// Request the map's spawns whenever the map changes or the database (re)connects.
fn request_on_map_change(
    mut commands: Commands,
    current: Option<Res<CurrentMap>>,
    db: Res<Db>,
    mut store: ResMut<SpawnStore>,
    mut connected: MessageReader<DbConnected>,
    mut last: Local<Option<u32>>,
) {
    let Some(current) = current else { return };
    let reconnected = connected.read().count() > 0;
    let map_changed = *last != Some(current.0);
    if !map_changed && !reconnected {
        return;
    }
    *last = Some(current.0);
    // Leaving a map: its markers and models go now, not when the next map's answer arrives.
    if store.map.is_some_and(|m| m != current.0) {
        store.clear(&mut commands);
    }
    if !db.is_connected() {
        return;
    }
    store.generation += 1;
    store.loading = Some(current.0);
    db.load_spawns(current.0, store.generation);
}

fn receive_spawns(
    mut commands: Commands,
    mut loaded: MessageReader<SpawnsLoaded>,
    mut store: ResMut<SpawnStore>,
) {
    // Only the newest answer matters.
    let Some(batch) = loaded
        .read()
        .filter(|b| b.generation == store.generation)
        .last()
    else {
        return;
    };

    store.clear(&mut commands);
    let spawns = batch.spawns.clone();
    let grid = build_grid(&spawns);
    store.creature_count = spawns
        .iter()
        .filter(|s| s.kind == SpawnKind::Creature)
        .count();
    store.gameobject_count = spawns.len() - store.creature_count;
    info!(
        "forge: map {}: {} creatures, {} gameobjects",
        batch.map, store.creature_count, store.gameobject_count
    );
    store.heights = spawns.iter().map(|s| marker_size(s.kind).0).collect();
    store.radii = spawns.iter().map(|s| marker_size(s.kind).1).collect();
    // Until a model measures them: the client's ring for a unit without a model, and a name over
    // the marker.
    store.rings = spawns.iter().map(|s| default_ring(s.kind)).collect();
    store.overheads = spawns
        .iter()
        .map(|s| Overhead {
            point: None,
            fallback: marker_size(s.kind).0,
        })
        .collect();
    store.models = vec![None; spawns.len()];
    store.markers = vec![None; spawns.len()];
    store.grid = grid;
    store.map = Some(batch.map);
    store.spawns = spawns;
    store.loading = None;
}

/// Spawn indices by grid cell.
fn build_grid(spawns: &[Spawn]) -> HashMap<(i32, i32), Vec<usize>> {
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, s) in spawns.iter().enumerate() {
        let cell = (
            (s.pos[0] / GRID_CELL).floor() as i32,
            (s.pos[1] / GRID_CELL).floor() as i32,
        );
        grid.entry(cell).or_default().push(i);
    }
    grid
}

/// Edits from the sandbox: deleted spawns leave the store, changed ones are updated in place
/// (one that moved to another map leaves); a big undo or redo reads the map again.
fn apply_edits(
    mut commands: Commands,
    mut edits: MessageReader<SpawnsEdited>,
    mut store: ResMut<SpawnStore>,
    db: Res<Db>,
    current: Option<Res<CurrentMap>>,
    mut xf: Query<&mut Transform, PoseTargets>,
) {
    let mut gone: HashSet<(SpawnKind, u32)> = HashSet::new();
    let mut updated: Vec<Spawn> = Vec::new();
    let mut reload = false;
    for e in edits.read() {
        reload |= e.reload;
        gone.extend(e.removed.iter().copied());
        updated.extend(e.updated.iter().cloned());
    }
    // A later answer about the same spawn wins.
    updated.reverse();
    let mut seen = HashSet::new();
    updated.retain(|s| seen.insert((s.kind, s.guid)));
    if !reload {
        // Only the viewed map's spawns stay; the rest of this answer is for another map.
        let Some(map) = store.map else { return };
        updated.retain(|s| {
            if s.map == map {
                gone.remove(&(s.kind, s.guid));
                true
            } else {
                gone.insert((s.kind, s.guid));
                false
            }
        });
        if !gone.is_empty() {
            store.remove(&mut commands, &gone);
        }
        store.upsert(&mut commands, updated, &mut xf);
        return;
    }
    if let Some(current) = current {
        if db.is_connected() {
            store.generation += 1;
            store.loading = Some(current.0);
            db.load_spawns(current.0, store.generation);
        }
    }
}

/// Left click: select the nearest spawn the cursor's ray passes through, or clear the selection.
/// Each spawn is a sphere around its model's (or marker's) middle. Only spawns within the model
/// distance can be clicked (what's farther isn't drawn), and, as in game, a spawn behind terrain,
/// a building or a solid doodad can't be clicked ([`crate::occlusion`]): the click goes to nothing
/// instead.
#[allow(clippy::too_many_arguments)]
fn pick(
    buttons: Res<ButtonInput<MouseButton>>,
    esc: Res<crate::esc::Esc>,
    capture: Res<UiCapture>,
    looking: Res<Looking>,
    store: Res<SpawnStore>,
    filter: Res<SpawnFilter>,
    cfg: Res<crate::config::ForgeConfig>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    cams: Query<(&Camera, &GlobalTransform), With<WorldCamera>>,
    trace: crate::occlusion::WorldTrace,
    edit: Res<crate::spawn_edit::SpawnEdit>,
    mut select: MessageWriter<Select>,
) {
    // A grab or turn has the mouse and Esc.
    if edit.owns_input() {
        return;
    }
    // Esc clears the selection only when no window, text box or menu takes it ([`crate::esc`]).
    if esc.world {
        select.write(Select(None));
        return;
    }
    if !buttons.just_pressed(MouseButton::Left) || capture.pointer || looking.0 {
        return;
    }
    let Ok(window) = windows.single() else { return };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok((camera, cam_xf)) = cams.single() else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(cam_xf, cursor) else {
        return;
    };
    // The world hit: nothing past it can be clicked.
    let wall = trace.nearest(ray).unwrap_or(f32::INFINITY);

    let range = cfg.config.viewer.view_distance.max(10.0);
    let mut best: Option<(usize, f32)> = None;
    for i in store.near(ray.origin, range) {
        if !filter.shows(store.spawns[i].kind) {
            continue;
        }
        let Some(t) = ray_hits(&store, i, ray, range, wall) else {
            continue;
        };
        if best.is_none_or(|(_, bt)| t < bt) {
            best = Some((i, t));
        }
    }
    select.write(Select(best.map(|(i, _)| i)));
}

/// How long a Tab pick is skipped by the next presses (benilla's `HISTORY_SECS`).
const TAB_HISTORY_SECS: f64 = 4.0;
/// The screen fraction left out at each edge (benilla's frustum pull-in).
const TAB_EDGE: f32 = 0.10;

/// Tab: select the spawn nearest the middle of the screen, as benilla's Tab ranks units
/// (Classic Era's on-screen priority, `target/scan.rs`): score = off-centre (0 at the middle,
/// about 1 at a corner) + distance over the view distance, lowest wins. Only what a click could
/// pick counts: within the view distance, a kind View shows, on screen (less a 10% margin), not
/// behind terrain, a building or a solid doodad. Pressing again skips what Tab picked in the last
/// 4 s; with nothing left the selection stays. Any spawn kind, friend or foe (it's an editor).
#[allow(clippy::too_many_arguments)]
fn tab_target(
    keys: Res<ButtonInput<KeyCode>>,
    capture: Res<UiCapture>,
    time: Res<Time<Real>>,
    store: Res<SpawnStore>,
    filter: Res<SpawnFilter>,
    cfg: Res<crate::config::ForgeConfig>,
    cams: Query<(&Camera, &GlobalTransform), With<WorldCamera>>,
    trace: crate::occlusion::WorldTrace,
    edit: Res<crate::spawn_edit::SpawnEdit>,
    mut recent: Local<Vec<((SpawnKind, u32), f64)>>,
    mut select: MessageWriter<Select>,
) {
    if !keys.just_pressed(KeyCode::Tab) || capture.keyboard || edit.owns_input() {
        return;
    }
    let Ok((camera, cam_xf)) = cams.single() else {
        return;
    };
    let Some(view) = camera.logical_viewport_size() else {
        return;
    };
    let now = time.elapsed_secs_f64();
    recent.retain(|(_, at)| now - at < TAB_HISTORY_SECS);
    let eye = cam_xf.translation();
    let range = cfg.config.viewer.view_distance.max(10.0);
    let half = view * 0.5;
    let mut best: Option<(usize, f32)> = None;
    for i in store.near(eye, range) {
        let s = &store.spawns[i];
        if !filter.shows(s.kind) || recent.iter().any(|(k, _)| *k == (s.kind, s.guid)) {
            continue;
        }
        let h = store.heights.get(i).copied().unwrap_or(CREATURE_HEIGHT);
        let r = store.radii.get(i).copied().unwrap_or(CREATURE_RADIUS);
        let middle = wow_to_bevy(s.pos) + Vec3::Y * (h * 0.5);
        let dist = eye.distance(middle);
        if dist > range {
            continue;
        }
        let Ok(at) = camera.world_to_viewport(cam_xf, middle) else {
            continue;
        };
        // -1..1 across the screen, 0 in the middle.
        let off = (at - half) / half;
        if off.x.abs() > 1.0 - 2.0 * TAB_EDGE || off.y.abs() > 1.0 - 2.0 * TAB_EDGE {
            continue;
        }
        let score = off.length() / std::f32::consts::SQRT_2 + dist / range;
        if best.is_some_and(|(_, b)| score >= b) {
            continue;
        }
        // The ground or floor it stands in doesn't hide it.
        if trace.blocked(eye, middle, (h * 0.5).max(r)) {
            continue;
        }
        best = Some((i, score));
    }
    if let Some((i, _)) = best {
        let s = &store.spawns[i];
        recent.push(((s.kind, s.guid), now));
        select.write(Select(Some(i)));
    }
}

/// Where along `ray` it passes through spawn `i` (a sphere around its model's or marker's
/// middle), if it does within `range` and before the world hit `wall`.
pub(crate) fn ray_hits(store: &SpawnStore, i: usize, ray: Ray3d, range: f32, wall: f32) -> Option<f32> {
    let s = store.spawns.get(i)?;
    let dir = *ray.direction;
    let h = store.heights.get(i).copied().unwrap_or(CREATURE_HEIGHT);
    let r = store.radii.get(i).copied().unwrap_or(CREATURE_RADIUS);
    let c = wow_to_bevy(s.pos) + Vec3::Y * (h * 0.5);
    let to = c - ray.origin;
    let t = to.dot(dir);
    if !(0.0..=range).contains(&t) {
        return None;
    }
    let miss = (to - dir * t).length();
    // The bigger of half-height and footprint, a little generous at range.
    let reach = (h * 0.5).max(r) + t * 0.004;
    if miss > reach {
        return None;
    }
    // Where the ray enters the spawn's sphere; the world hit must be beyond it.
    let entry = t - (reach * reach - miss * miss).max(0.0).sqrt();
    (wall > entry).then_some(t)
}

/// Swap the old and new selection's marker materials.
fn apply_selection(
    mut requests: MessageReader<Select>,
    mut store: ResMut<SpawnStore>,
    assets: Option<Res<MarkerAssets>>,
    mut mats: Query<&mut MeshMaterial3d<StandardMaterial>>,
) {
    let Some(Select(next)) = requests.read().last().copied() else {
        return;
    };
    let Some(assets) = assets else { return };
    let next = next.filter(|&i| i < store.spawns.len());
    if next == store.selected {
        return;
    }
    if let Some(prev) = store.selected {
        if let (Some(&Some(e)), Some(s)) = (store.markers.get(prev), store.spawns.get(prev)) {
            if let Ok(mut m) = mats.get_mut(e) {
                m.0 = match s.kind {
                    SpawnKind::Creature => assets.creature.clone(),
                    SpawnKind::GameObject => assets.object.clone(),
                };
            }
        }
    }
    if let Some(i) = next {
        if let Some(&Some(e)) = store.markers.get(i) {
            if let Ok(mut m) = mats.get_mut(e) {
                m.0 = assets.selected.clone();
            }
        }
    }
    store.selected = next;
}
