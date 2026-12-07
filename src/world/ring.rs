//! The selection ring, drawn the way the client draws it (benilla's `target/ring.rs`): the game's
//! own `UnitSelectTexture.blp`, projected straight down onto the terrain and WMO floors around the
//! selection's feet (never doodads or gameobjects) through benilla's decal projector, so it lies
//! on slopes and steps instead of cutting through them. It is additive and full brightness, its
//! bright arc turned toward the camera, and tinted like the client's selector ([`crate::world::reaction`]).
//!
//! The client never rings a gameobject; forge rings a selected one in white, so the selection is
//! always visible.

use bevy::prelude::*;

use benilla_assets::coords::wow_to_bevy;
use benilla_world::decal::{DecalFrame, WorldDecal};
use benilla_world::particles::buffer::{begin_effect_frame, EffectVertex, WorldEffectDraw};
use benilla_world::sky_order::Rung;
use benilla_world::view::WorldCamera;

use crate::world::reaction::{self, Factions};
use crate::world::spawns::SpawnStore;

pub struct RingPlugin;

impl Plugin for RingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RingState>()
            .add_systems(Startup, load_ring_texture)
            .add_systems(Update, update_ring.after(crate::world::models::ModelsSet))
            // The effect stream is cleared each frame; the ring is pushed after that.
            .add_systems(PostUpdate, push_ring.after(begin_effect_frame));
    }
}

/// The client's selection-circle texture: a white ring, tinted per vertex.
const RING_TEXTURE: &str = "mpq://textures/unitselecttexture.blp";

#[derive(Resource)]
struct RingTexture(Handle<Image>);

/// The projected ring: `verts` is rebuilt when the [`RingKey`] changes, `color` every frame.
#[derive(Resource, Default)]
struct RingState {
    verts: Vec<EffectVertex>,
    key: RingKey,
    color: Color,
    shown: bool,
}

/// The projection's inputs; while they hold still, the cached projection is reused.
#[derive(Default, PartialEq, Clone, Copy)]
struct RingKey {
    feet: Vec3,
    radius: f32,
    fade_angle: f32,
    surfaces: usize,
}

fn load_ring_texture(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(RingTexture(server.load::<Image>(RING_TEXTURE)));
}

/// Place, size and colour the ring under the selection, or hide it.
fn update_ring(
    store: Res<SpawnStore>,
    factions: Option<Res<Factions>>,
    camera: Query<&GlobalTransform, With<WorldCamera>>,
    decals: WorldDecal,
    mut state: ResMut<RingState>,
    // Kept so a camera looking straight down holds the last fade angle.
    mut fade_angle: Local<f32>,
) {
    let state = &mut *state;
    let Some((i, s)) = store
        .selected
        .and_then(|i| store.spawns.get(i).map(|s| (i, s)))
    else {
        state.shown = false;
        state.verts.clear();
        return;
    };
    let feet = wow_to_bevy(s.pos);
    let radius = store
        .rings
        .get(i)
        .copied()
        .unwrap_or(benilla_formats::DEGENERATE_RING_FOOTPRINT)
        .max(0.01);
    *fade_angle = ring_fade_angle(&camera).unwrap_or(*fade_angle);
    let key = RingKey {
        feet,
        radius,
        fade_angle: *fade_angle,
        surfaces: decals.receiver_count(),
    };
    if !state.shown || key != state.key {
        state.verts.clear();
        state.key = key;
        project_ring(&mut state.verts, &decals, feet, radius, *fade_angle);
    }
    state.color = reaction::tint(s, factions.as_deref()).color();
    // No ground in the box: nothing to draw, as in the client.
    state.shown = !state.verts.is_empty();
}

/// The fade's camera-relative angle, turning the texture's faded side away from the camera: the
/// texture is bright toward ring-local +Z, and the UVs are rotated by −θ. `None` looking straight
/// down.
fn ring_fade_angle(camera: &Query<&GlobalTransform, With<WorldCamera>>) -> Option<f32> {
    let f = camera.single().ok()?.forward();
    let flat = Vec3::new(f.x, 0.0, f.z);
    if flat.length_squared() < 1e-6 {
        return None;
    }
    Some(-std::f32::consts::FRAC_PI_2 - flat.z.atan2(flat.x))
}

/// The client's projection box: the texture square, yawed by the fade angle, reaching two radii
/// up and down. Vertex alpha is full within half a radius of the feet and falls to 0 at the box's
/// top and bottom, so the ring fades off walls and ledges.
fn project_ring(
    out: &mut Vec<EffectVertex>,
    decals: &WorldDecal<'_, '_>,
    feet: Vec3,
    radius: f32,
    fade_angle: f32,
) {
    let (sin, cos) = fade_angle.sin_cos();
    let vert = 2.0 * radius;
    let frame = DecalFrame {
        center: feet,
        sin,
        cos,
        min_x: -radius,
        max_x: radius,
        min_z: -radius,
        max_z: radius,
        min_y: -vert,
        max_y: vert,
    };
    decals.project(
        out,
        &frame,
        |p| ((vert - p.y.abs()) / (1.5 * radius)).clamp(0.0, 1.0),
        |x, z| frame.rect_uv(x, z),
    );
}

/// Draw the cached projection tinted: one additive draw on the client's ring rung.
fn push_ring(
    texture: Option<Res<RingTexture>>,
    state: Res<RingState>,
    cam: Query<Entity, With<WorldCamera>>,
    mut draw: WorldEffectDraw,
) {
    let Some(texture) = texture else { return };
    let Ok(cam) = cam.single() else { return };
    if !state.shown || state.verts.is_empty() {
        return;
    }
    let tint = state.color.to_linear();
    let mut batch = draw
        .batch(cam, texture.0.id())
        .additive()
        .anchored(state.key.feet)
        .rung(Rung::RING, Rung::DECAL_RASTER);
    batch.extend(state.verts.iter().map(|v| EffectVertex {
        pos: v.pos,
        uv: v.uv,
        // The selector's colour as each vertex's diffuse; alpha is the fade.
        color: [tint.red, tint.green, tint.blue, v.color[3]],
    }));
    batch.tris();
}
