//! Real models for spawns: every creature and gameobject near the camera is drawn with its own M2
//! or WMO through benilla's engine, the way the client draws it, with what it carries:
//!
//! - [`display`]: resolving and building displays (creatures, gameobjects, held and worn items,
//!   item glow effects), each built once and shared by every spawn that uses it. Humanoid NPCs
//!   show the geosets their hair, beard and armour pick and wear their baked (or composited) body.
//! - [`composite`]: body textures assembled from skin, face and armour pieces for humanoid NPCs
//!   whose display has no baked texture.
//! - [`mod@place`]: one spawn's instance: the body (rigged and animated where it has a skeleton, posed
//!   by its stand state), its mount with the rider in the saddle, weapons and shields where the
//!   sheath state hangs them, helms and shoulders, item glows, and every model's particles,
//!   ribbons, lights and glow cards.
//! - [`preview`]: the editors' live preview, one model drawn into a picture of its own.
//! - [`dressed`]: a player race's body wearing one item, for the item editor's preview.
//!
//! Only spawns within `[viewer] view_distance` of the camera get a model; the rest show nothing.
//! A display that names no model keeps its marker, so it can still be found.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use bevy::prelude::*;

use benilla_assets::{AssetSet, LockRecover, WorldAssets};
use benilla_formats::{
    Chain, CharSections, CharacterGeosets, ChrRaces, CreatureCatalog, GameObjectCatalog,
    ItemDisplayCatalog, ItemVisualCatalog,
};
use benilla_world::rig_palette::RigPalettes;
use benilla_world::view::WorldCamera;

use crate::records::displays::LookRanges;
use crate::startup::config::ForgeConfig;
use crate::world::spawns::{spawn_marker, MarkerAssets, SpawnFilter, SpawnStore};

mod composite;
pub mod dressed;
mod display;
mod place;
mod preview;

pub use display::DisplayCache;
pub use preview::{ModelPreview, PreviewModel, Status as PreviewStatus, Want as PreviewWant};
pub use place::{spawn_rotation, SpawnModel};
use place::{gather, place, Extras, Gather};

pub struct ModelsPlugin;

impl Plugin for ModelsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DisplayCache>()
            .init_resource::<ModelsSettled>()
            .init_resource::<composite::Composites>()
            .init_resource::<ModelPreview>()
            .add_systems(Startup, load_tables.after(AssetSet::Open))
            .add_systems(
                Update,
                (
                    follow_displays,
                    composite::land_composites,
                    display::build_displays,
                    stream_models,
                    preview::drive_preview,
                    preview::keep_on_layer,
                )
                    .chain()
                    .in_set(ModelsSet)
                    .after(crate::world::spawns::SpawnsSet),
            );
    }
}

/// Whether the spawns around the eye have all been placed (nothing in range still loading or
/// waiting for the placement budget); the loading screen waits on it.
#[derive(Resource, Default)]
pub struct ModelsSettled(pub bool);

/// The model systems' set: building displays, then placing and dropping instances.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ModelsSet;

/// The client tables a display resolves through. Only the two display catalogs are required;
/// each other table costs only what it serves when missing (no item table: no weapons or armour
/// shapes; no `ChrRaces`: no helms; no `ItemVisuals`: no item glows).
#[derive(Resource)]
pub struct DisplayTables {
    pub creatures: CreatureCatalog,
    pub gameobjects: GameObjectCatalog,
    pub items: Option<ItemDisplayCatalog>,
    pub item_visuals: Option<ItemVisualCatalog>,
    pub races: Option<ChrRaces>,
    pub geosets: Option<CharacterGeosets>,
    pub sections: Option<CharSections>,
    /// How many skins, faces and hair styles each race and sex has, for a look picked among
    /// them ([`dressed`]).
    pub looks: HashMap<(u8, u8), LookRanges>,
    /// The open patch chain, which body composites read textures from off the main thread.
    pub chain: Arc<Mutex<Chain>>,
    /// The editors' preview: its generation and the model shown
    /// ([`display::DisplayKey::Preview`]).
    pub preview: Option<(u32, PreviewModel)>,
    /// Bumped when the creature displays are read again (the client's tables changed), so
    /// whoever names them builds their names again.
    pub gen: u64,
}

/// The world shows the creature displays as the game has them now: when the display tables
/// change (a display editor save, an undo, the changes folder read again), the creature catalog is
/// read again from the client (forge's patch included), the cached creature displays are
/// dropped, and the map re-places (the worker sends that).
fn follow_displays(
    db: Res<crate::db::Db>,
    folder: Option<Res<crate::changes::folder::ChangesFolder>>,
    tables: Option<ResMut<DisplayTables>>,
    mut cache: ResMut<DisplayCache>,
    mut seen: Local<u64>,
) {
    let (Some(folder), Some(mut tables)) = (folder, tables) else { return };
    if *seen == db.displays_gen {
        return;
    }
    *seen = db.displays_gen;
    let read = folder.client().chain().and_then(|mut c| benilla_formats::load_creature_catalog(&mut c));
    match read {
        Ok(c) => {
            tables.creatures = c;
            tables.gen += 1;
            cache.forget(|k| matches!(k, display::DisplayKey::Creature(_)));
            info!("forge: creature displays read again from the client");
        }
        Err(e) => warn!("forge: reading the creature displays: {e:#}"),
    }
}

fn load_tables(mut commands: Commands, world_assets: Option<Res<WorldAssets>>) {
    let Some(world_assets) = world_assets else {
        return;
    };
    let mut chain = world_assets.chain.lock_recover();
    let creatures = match benilla_formats::load_creature_catalog(&mut chain) {
        Ok(c) => c,
        Err(e) => {
            error!("forge: CreatureDisplayInfo unavailable, no models ({e:#})");
            return;
        }
    };
    let gameobjects = match benilla_formats::load_gameobject_catalog(&mut chain) {
        Ok(c) => c,
        Err(e) => {
            error!("forge: GameObjectDisplayInfo unavailable, no models ({e:#})");
            return;
        }
    };
    fn optional<T>(what: &str, r: anyhow::Result<T>) -> Option<T> {
        r.map_err(|e| warn!("forge: {what} unavailable ({e:#}); models will show less"))
            .ok()
    }
    let items = optional(
        "ItemDisplayInfo",
        benilla_formats::load_item_display_catalog(&mut chain),
    );
    let item_visuals = optional(
        "ItemVisuals",
        benilla_formats::load_item_visual_catalog(&mut chain),
    );
    let races = optional("ChrRaces", benilla_formats::load_chr_races(&mut chain));
    let geosets = optional(
        "character geoset tables",
        CharacterGeosets::load(&mut chain),
    );
    let sections = optional("CharSections", CharSections::load(&mut chain));
    let looks = crate::records::displays::look_ranges(&mut chain);
    drop(chain);
    commands.insert_resource(DisplayTables {
        creatures,
        gameobjects,
        items,
        item_visuals,
        races,
        geosets,
        sections,
        looks,
        chain: world_assets.chain.clone(),
        preview: None,
        gen: 0,
    });
}

/// How many model instances one frame may place, so walking into a city doesn't hitch.
const PLACE_BUDGET: usize = 48;
/// A model is dropped only past this multiple of the model distance, so it doesn't flicker at the
/// edge.
const KEEP_FACTOR: f32 = 1.15;

/// Keep models on the spawns near the camera and markers on the in-range spawns without one.
#[allow(clippy::too_many_arguments)]
fn stream_models(
    mut commands: Commands,
    mut store: ResMut<SpawnStore>,
    filter: Res<SpawnFilter>,
    cfg: Res<ForgeConfig>,
    mut cache: ResMut<DisplayCache>,
    tables: Option<Res<DisplayTables>>,
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
    mut composites: ResMut<composite::Composites>,
    mut palettes: ResMut<RigPalettes>,
    cam: Query<&GlobalTransform, With<WorldCamera>>,
    extras: Query<&Extras>,
    marker_assets: Option<Res<MarkerAssets>>,
    mut settled: ResMut<ModelsSettled>,
) {
    let Some(marker_assets) = marker_assets else {
        return;
    };
    let Some(tables) = tables else {
        // No display tables: there will be no models to wait for.
        settled.0 = true;
        return;
    };
    let Ok(cam) = cam.single() else { return };
    let eye = cam.translation();
    let near = cfg.config.viewer.view_distance.max(10.0);
    let (near2, keep2) = (near * near, (near * KEEP_FACTOR).powi(2));
    let mut ctx = display::Resolve {
        tables: &tables,
        server: &server,
        images: &images,
        composites: &mut composites,
    };

    let store = &mut *store;
    // Deleted spawns' models, with everything they spawned outside their hierarchy.
    for root in store.doomed.drain(..) {
        if let Ok(Extras(list)) = extras.get(root) {
            for &e in list {
                commands.entity(e).try_despawn();
            }
        }
        commands.entity(root).try_despawn();
    }
    // Only what is near, plus whatever still has a model or marker to drop; nearest first, so
    // the placement budget goes to what's closest.
    let mut todo: Vec<(usize, f32)> = store
        .near(eye, near * KEEP_FACTOR)
        .into_iter()
        .chain(store.active.iter().copied())
        .map(|i| {
            let d2 = benilla_assets::coords::wow_to_bevy(store.spawns[i].pos).distance_squared(eye);
            (i, d2)
        })
        .collect();
    todo.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    todo.dedup_by_key(|t| t.0);
    let mut placed = 0;
    let mut waiting = 0;
    for (i, d2) in todo {
        let s = &store.spawns[i];
        let shown = filter.shows(s.kind) || store.selected == Some(i);

        // Drop a model that left the range or was filtered out, with everything it spawned
        // outside its own hierarchy (glow cards, particle clouds, ribbons).
        if let Some(root) = store.models[i] {
            if !shown || d2 > keep2 {
                if let Ok(Extras(list)) = extras.get(root) {
                    for &e in list {
                        commands.entity(e).try_despawn();
                    }
                }
                commands.entity(root).despawn();
                store.models[i] = None;
            }
        }

        let in_range = shown && d2 <= near2;
        if in_range && store.models[i].is_none() {
            // `NoModel` keeps the marker; `Wait` keeps it until the model is in.
            let state = gather(s, &mut cache, &mut ctx);
            if matches!(state, Gather::Wait) {
                waiting += 1;
            }
            if let Gather::Ready = state {
                if placed >= PLACE_BUDGET {
                    waiting += 1;
                }
                if placed < PLACE_BUDGET {
                    let p = place(&mut commands, &mut palettes, s, &cache, &tables);
                    store.models[i] = Some(p.root);
                    store.boxes[i] = p.bounds;
                    store.rings[i] = p.ring;
                    store.overheads[i] = p.overhead;
                    placed += 1;
                }
            }
        }

        // A marker exists for an in-range spawn without a model: still loading, or none at all.
        let want_marker = in_range && store.models[i].is_none();
        match (want_marker, store.markers[i]) {
            (true, None) => {
                let selected = store.selected == Some(i);
                store.markers[i] = Some(spawn_marker(&mut commands, &marker_assets, s, selected));
            }
            (false, Some(m)) => {
                commands.entity(m).despawn();
                store.markers[i] = None;
            }
            _ => {}
        }
        if store.models[i].is_some() || store.markers[i].is_some() {
            store.active.insert(i);
        } else {
            store.active.remove(&i);
        }
    }
    settled.0 = placed == 0 && waiting == 0;
}
