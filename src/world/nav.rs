//! Getting around the world: switching maps, jumping to coordinates, and the readouts the UI shows
//! (map, zone, tile, streaming progress).
//!
//! A jump is a [`Teleport`] message. The engine streams from the camera, so a jump is the camera
//! moving: write the map into the engine's `CurrentMap` (its streamer drops the old map and loads
//! the new one's WDT by itself), move the eye, and bump `ViewFocus`'s reload count so the streamer
//! treats it as a far load rather than a walk. A jump with no known height (a minimap click) waits
//! for the ground under it to stream in, then puts the eye a few yards above the top solid surface
//! there: terrain, or a building's roof or floor.

use bevy::prelude::*;

use benilla_assets::coords::wow_to_bevy;
use benilla_assets::{AssetSet, LockRecover, MapCatalogRes, WorldAssets};
use benilla_formats::AreaTableCatalog;
use benilla_world::terrain_stream::{TerrainStreamer, ViewFocus};
use benilla_world::world_map::CurrentMap;
use benilla_world::world_point::TerrainHeights;

use crate::world::camera::{rotation, yaw_pitch_towards, EditorCam};

/// A jump request, in WoW coordinates.
#[derive(Message, Clone, Copy, Debug)]
pub struct Teleport {
    pub map: u32,
    pub pos: [f32; 3],
    /// How to place the eye relative to `pos`.
    pub view: TeleportView,
}

#[derive(Clone, Copy, Debug)]
pub enum TeleportView {
    /// Put the eye at `pos` itself, keeping the current facing (`.go xyz` style).
    At,
    /// Stand off from `pos` and look at it, for framing a spawn.
    Frame,
    /// `pos`'s height is unknown: land just above the ground once it has streamed in.
    Ground,
}

/// The maps `Map.dbc` lists, `(id, name)` in id order, for the map picker.
#[derive(Resource, Default)]
pub struct MapList(pub Vec<(u32, String)>);

/// `AreaTable.dbc`, for the zone readout.
#[derive(Resource)]
pub struct Areas(pub AreaTableCatalog);

/// A jump waiting for its ground: the eye lands `height` yards over the ground at its column
/// once that is resident, or gives up after `deadline` (seconds of app time).
#[derive(Resource)]
pub struct PendingGround {
    height: f32,
    deadline: f32,
}

/// The camera's frame readouts, for the UI.
#[derive(Resource, Default)]
pub struct NavReadout {
    pub map: Option<u32>,
    pub pos: [f32; 3],
    pub facing: f32,
    pub tile: (u32, u32),
    pub zone: Option<String>,
    /// The zone's `AreaTable` id (the top zone of the area under the camera).
    pub zone_id: Option<u32>,
    pub tiles_resident: (usize, usize),
    pub load_fraction: f32,
}

/// A few well-known places to start from; the Z is a street-level spot in each.
pub const CITIES: &[(&str, u32, [f32; 3])] = &[
    ("Stormwind", 0, [-8833.38, 628.63, 94.01]),
    ("Ironforge", 0, [-4918.88, -940.41, 501.56]),
    ("Undercity", 0, [1584.07, 241.99, -52.15]),
    ("Orgrimmar", 1, [1629.36, -4373.39, 31.26]),
    ("Thunder Bluff", 1, [-1277.37, 124.80, 131.29]),
    ("GM Island", 1, [16222.1, 16252.1, 12.59]),
];

/// Parse `.go xyz x y z [map]`, or just `x y z [map]` / `x, y, z`.
pub fn parse_go(text: &str) -> Option<([f32; 3], Option<u32>)> {
    let nums: Vec<f32> = text
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter_map(|t| t.parse().ok())
        .collect();
    match nums.as_slice() {
        [x, y, z] => Some(([*x, *y, *z], None)),
        [x, y, z, m, ..] if *m >= 0.0 && m.fract() == 0.0 => Some(([*x, *y, *z], Some(*m as u32))),
        _ => None,
    }
}

pub struct NavPlugin;

impl Plugin for NavPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Teleport>()
            .init_resource::<MapList>()
            .init_resource::<NavReadout>()
            .add_systems(Startup, load_areas.after(AssetSet::Open))
            .add_systems(Update, build_map_list)
            .add_systems(
                Update,
                (apply_teleports, settle_on_ground)
                    .chain()
                    .in_set(benilla_world::schedule::WorldStage::Input)
                    .after(crate::world::camera::FlySet),
            )
            .add_systems(Update, update_readout);
    }
}

/// Distance and height the [`TeleportView::Frame`] eye stands off a target, in yards.
const FRAME_BACK: f32 = 14.0;
const FRAME_UP: f32 = 7.0;
/// How high a [`TeleportView::At`] jump puts the eye over the given point.
const EYE_HEIGHT: f32 = 2.0;
/// How high a [`TeleportView::Ground`] jump lands above the ground.
const GROUND_HOVER: f32 = 3.0;
/// Where a [`TeleportView::Ground`] jump waits while its ground streams in: this high over the
/// terrain's height if known, else over the given point.
const GROUND_WAIT: f32 = 60.0;
/// A jump farther than this (yards) leaves the loaded ground, so it gets the loading screen.
const FAR_JUMP: f32 = 300.0;
/// How far above the terrain the downward trace for the landing starts, to find roofs too.
const GROUND_PROBE: f32 = 400.0;

fn apply_teleports(
    mut requests: MessageReader<Teleport>,
    mut commands: Commands,
    time: Res<Time>,
    current: Option<ResMut<CurrentMap>>,
    mut focus: ResMut<ViewFocus>,
    mut loading: ResMut<crate::world::loading::Loading>,
    mut cam: Query<(&mut Transform, &mut EditorCam)>,
) {
    let Some(req) = requests.read().last().copied() else {
        return;
    };
    let Ok((mut xf, mut eye)) = cam.single_mut() else {
        return;
    };

    let from = xf.translation;
    let map_changed = current.as_ref().is_none_or(|c| c.0 != req.map);
    match current {
        Some(mut current) => {
            if current.0 != req.map {
                info!("forge: switching to map {}", req.map);
                current.0 = req.map;
            }
        }
        None => commands.insert_resource(CurrentMap(req.map)),
    }

    let target = wow_to_bevy(req.pos);
    match req.view {
        TeleportView::At => {
            // Eye height over the given point, so a floor coordinate is not inside the floor.
            xf.translation = target + Vec3::Y * EYE_HEIGHT;
        }
        TeleportView::Frame => {
            // Stand off behind the current facing, so the jump feels continuous.
            let back = Quat::from_rotation_y(eye.yaw) * Vec3::Z;
            let at = target + Vec3::Y * 1.0;
            let from = at + back * FRAME_BACK + Vec3::Y * FRAME_UP;
            let (yaw, pitch) = yaw_pitch_towards(from, at);
            eye.yaw = yaw;
            eye.pitch = pitch;
            xf.translation = from;
        }
        TeleportView::Ground => {
            xf.translation = target + Vec3::Y * GROUND_WAIT;
            commands.insert_resource(PendingGround {
                height: GROUND_HOVER,
                deadline: time.elapsed_secs() + 20.0,
            });
        }
    }
    xf.rotation = rotation(eye.yaw, eye.pitch);

    // The loading screen covers a map change, a landing and any jump past the loaded ground.
    let far = from.distance(xf.translation) > FAR_JUMP;
    if map_changed || far || matches!(req.view, TeleportView::Ground) {
        loading.raise();
    }

    // A new far load: the streamer re-arms as it does for the client's own teleports.
    let reloads = focus.reload() + 1;
    *focus = ViewFocus::camera().with_reload(reloads);
}

/// Land a [`TeleportView::Ground`] jump once the scene around it is in (terrain and building
/// colliders both): just above the top solid surface under the eye, else the terrain.
fn settle_on_ground(
    mut commands: Commands,
    time: Res<Time>,
    pending: Option<Res<PendingGround>>,
    heights: TerrainHeights,
    progress: Option<Res<benilla_world::terrain_stream::WorldLoadProgress>>,
    trace: crate::world::occlusion::WorldTrace,
    mut cam: Query<&mut Transform, With<EditorCam>>,
) {
    let Some(pending) = pending else { return };
    let Ok(mut xf) = cam.single_mut() else { return };
    let ready = progress.is_some_and(|p| p.presentable());
    // The heightfield answers in WoW z, which is Bevy y.
    let terrain = heights.under(xf.translation);
    if ready {
        let probe_from = terrain.unwrap_or(xf.translation.y);
        let probe = Vec3::new(xf.translation.x, probe_from, xf.translation.z);
        if let Some(ground) = trace.ground_below(probe, GROUND_PROBE).or(terrain) {
            xf.translation.y = ground + pending.height;
            commands.remove_resource::<PendingGround>();
            return;
        }
    }
    if time.elapsed_secs() > pending.deadline {
        if let Some(ground) = terrain {
            xf.translation.y = ground + pending.height;
        }
        commands.remove_resource::<PendingGround>();
    }
}

/// `AreaTable.dbc` off the patch chain, once it is open.
fn load_areas(mut commands: Commands, world_assets: Option<Res<WorldAssets>>) {
    let Some(world_assets) = world_assets else {
        return;
    };
    let mut chain = world_assets.chain.lock_recover();
    match benilla_formats::load_area_table_catalog(&mut chain) {
        Ok(c) => commands.insert_resource(Areas(c)),
        Err(e) => warn!("forge: AreaTable.dbc unavailable, no zone names ({e:#})"),
    }
}

/// The map picker's list, built once `Map.dbc` has loaded. `MapCatalog` answers by id only, so
/// walk the id range 1.12's `Map.dbc` uses.
fn build_map_list(catalog: Option<Res<MapCatalogRes>>, mut list: ResMut<MapList>) {
    let Some(catalog) = catalog else { return };
    if !list.0.is_empty() && !catalog.is_changed() {
        return;
    }
    list.0 = (0..2000u32)
        .filter(|&id| catalog.0.has_row(id))
        .map(|id| {
            let name = catalog
                .0
                .name(id)
                .filter(|n| !n.is_empty())
                .or_else(|| catalog.0.directory(id))
                .unwrap_or("?")
                .to_string();
            (id, name)
        })
        .collect();
}

fn update_readout(
    mut readout: ResMut<NavReadout>,
    current: Option<Res<CurrentMap>>,
    streamer: Option<Res<TerrainStreamer>>,
    adt_tiles: Option<Res<Assets<benilla_assets::AdtTile>>>,
    progress: Option<Res<benilla_world::terrain_stream::WorldLoadProgress>>,
    areas: Option<Res<Areas>>,
    cam: Query<(&Transform, &EditorCam)>,
) {
    let Ok((xf, eye)) = cam.single() else { return };
    let pos = crate::world::camera::wow_position(xf);
    readout.map = current.map(|m| m.0);
    readout.pos = pos;
    readout.facing = crate::world::camera::wow_facing(eye.yaw);
    readout.tile = benilla_formats::world_to_tile(pos[0], pos[1]);
    readout.load_fraction = progress.map(|p| p.fraction()).unwrap_or(0.0);
    readout.tiles_resident = streamer.as_ref().map(|s| s.residency()).unwrap_or((0, 0));

    let area = match (streamer.as_deref(), adt_tiles.as_deref()) {
        (Some(s), Some(t)) => benilla_world::terrain_stream::area_id_under(s, t, xf.translation),
        _ => None,
    };
    readout.zone_id = match (area, areas.as_deref()) {
        (Some(id), Some(a)) => Some(a.0.top_zone(id).unwrap_or(id)),
        _ => None,
    };
    readout.zone = match (area, areas.as_deref()) {
        (Some(id), Some(a)) => {
            let leaf = a.0.name(id);
            let zone = a.0.top_zone(id).and_then(|z| a.0.name(z));
            match (zone, leaf) {
                (Some(z), Some(l)) if z != l => Some(format!("{z} — {l}")),
                (_, Some(l)) => Some(l.to_string()),
                _ => Some(format!("area {id}")),
            }
        }
        _ => None,
    };
}
