//! The editors' live preview: a model (an edited display, a creature's display, a body wearing
//! an item) drawn by the same engine pieces as the
//! world's spawns ([`super::place()`]), on a render layer of its own, through a camera of its own
//! that renders into an image; forge hands that picture to the page ([`crate::web`]'s
//! preview), which shows it in the editor.
//!
//! The model stands where the world camera was when it was placed (so it's lit like the place
//! you're looking at) but only the preview camera sees it: every part, card and effect of it
//! carries [`PREVIEW_LAYER`] ([`keep_on_layer`]). The editor asks for a preview each frame it
//! shows one ([`ModelPreview::show`]); a changed display (a new signature) replaces the model,
//! and when nobody asked for a few frames the camera stops and the model goes.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{PerspectiveProjection, Projection, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::view::{Hdr, Msaa};
use bevy::asset::RenderAssetUsages;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use benilla_assets::coords::bevy_to_wow;
use benilla_world::rig_palette::RigPalettes;
use benilla_world::view::WorldCamera;

use super::display::{DisplayCache, Resolve};
use super::place::{gather, place, Extras, Gather, PREVIEW_GUID};
use super::DisplayTables;
use crate::db::{EquipItem, Spawn};
use crate::records::spawns::SpawnKind;

/// The preview's render layer (the world is on layer 0).
pub const PREVIEW_LAYER: usize = 7;
/// The preview image's size in pixels (square) to start with; it follows the view shown
/// ([`ModelPreview::show`]), in steps of [`STEP`] up to [`MAX_SIZE`].
const SIZE: u32 = 512;
/// A row of the image is then a whole number of the GPU's 256-byte copy rows, so the picture
/// read back has no padding.
const STEP: u32 = 64;
/// The largest the picture gets (it is copied to the page every frame).
const MAX_SIZE: u32 = 1536;
/// How close the mouse wheel brings it, and how far it sends it at most (× the framing
/// distance); the real limit out is the model's own ([`max_zoom`]).
const ZOOM: (f32, f32) = (0.25, 4.0);
/// Zoomed all the way out, the model's larger side (height or width) still fills this share of
/// the view's height (≈ 45%), so a hydra and a gnome stop at the same size.
const LEAST_SHARE: f32 = 0.45;
/// How far the left-drag tilts the view over or under the model (radians, ≈70°).
const TILT: f32 = 1.22;
/// The view's tilt at the start: a little from above.
const START_TILT: f32 = 0.12;
/// The preview camera's vertical field of view.
const FOV: f32 = 0.55;

/// A model the preview can draw: a creature's, and for a body dressed for show
/// ([`super::dressed`]) what it holds and the cloak it wears, which no display row says.
#[derive(Clone)]
pub struct PreviewModel {
    pub model: benilla_formats::CreatureModel,
    /// `CreatureDisplayInfo.scale` alone.
    pub display_scale: f32,
    /// What it holds: main hand, off hand, ranged (as a spawn's equipment).
    pub held: [EquipItem; 3],
    /// How it holds them, a unit's sheath state: 1 = the hands' items drawn, 2 = the ranged one.
    pub sheath: u8,
    /// The cloak it wears (an `ItemDisplayInfo` id), 0 for none.
    pub cloak: u32,
}

impl PreviewModel {
    /// A model as its display has it: nothing held, no cloak.
    pub fn of(model: benilla_formats::CreatureModel, display_scale: f32) -> Self {
        Self { model, display_scale, held: Default::default(), sheath: 0, cloak: 0 }
    }

    /// Changes whenever anything drawn does (and only then), so the preview builds a model
    /// again just when it would look different.
    pub fn stamp(&self) -> u64 {
        let mut h = DefaultHasher::new();
        let m = &self.model;
        (&m.model_path, m.scale.to_bits(), &m.textures, m.blood_display, m.blood_model, m.collision_height.to_bits()).hash(&mut h);
        if let Some(n) = &m.npc_appearance {
            (n.race, n.sex, n.skin, n.face, n.hair_style, n.hair_color, n.facial_hair, n.equipment, &n.bake_name).hash(&mut h);
        }
        let held = self.held.map(|item| (item.display, item.inv_type, item.sheath));
        (self.display_scale.to_bits(), held, self.sheath, self.cloak).hash(&mut h);
        h.finish()
    }
}

/// What the editor wants shown.
pub struct Want {
    /// Changes whenever what is shown does ([`PreviewModel::stamp`], with what else it is drawn
    /// from).
    pub sig: u64,
    pub model: PreviewModel,
}

/// The preview's state, shared with the display editor.
#[derive(Resource, Default)]
pub struct ModelPreview {
    /// Asked for this frame (and its signature).
    asked: Option<u64>,
    /// The model to place for a new signature, taken by [`drive_preview`].
    pending: Option<Want>,
    /// The signature placed (or being placed).
    shown: Option<u64>,
    /// The display key's generation.
    gen: u32,
    /// Frames since the editor last asked.
    idle: u32,
    root: Option<Entity>,
    camera: Option<Entity>,
    image: Option<Handle<Image>>,
    /// The placed model's height and footprint radius (yards), for framing.
    size: Option<(f32, f32)>,
    /// Where it stands (Bevy space).
    at: Vec3,
    /// Its facing: dragging the preview turns it (0 = the start, facing the view).
    yaw: f32,
    /// The view's tilt (radians, + = from above), the left-drag's up and down.
    tilt: Option<f32>,
    /// Turning on its own.
    pub spin: bool,
    /// The wheel's zoom: × the framing distance (0 = not set, 1).
    zoom: f32,
    /// The right-drag pan: the camera's offset from the model's middle (yards, Bevy x and y),
    /// kept within about the model's own size.
    pan: Vec2,
    /// Drags not yet turned into yards (fractions of the view's side), for [`drive_preview`].
    pan_asked: Vec2,
    /// The largest view asked for this frame, in physical pixels.
    want_px: u32,
    /// The display names no model (or its file failed).
    empty: bool,
    /// What the model asked for belongs to ([`ModelPreview::show`]'s `who`).
    pending_who: u64,
    /// What the view was last set up for: who and the model's file. Another one starts the
    /// view as it first was ([`ModelPreview::recenter`]); the same one, its look changed, keeps
    /// the view as it is.
    framed: Option<(u64, String)>,
}

impl ModelPreview {
    /// Ask for the preview this frame: `make` is called only when `sig` differs from what's
    /// shown. Returns whether the model stands, is still coming, or there is none.
    /// `px` = the view's side in physical pixels (the image follows it).
    /// `who` names what is shown (a record and the display picked for it): another one, or
    /// another model file, recenters the view.
    pub fn show(&mut self, sig: u64, who: u64, px: f32, make: impl FnOnce() -> Option<Want>) -> Status {
        self.asked = Some(sig);
        self.want_px = self.want_px.max(px.max(0.0) as u32);
        if self.shown != Some(sig) && self.pending.as_ref().is_none_or(|p| p.sig != sig) {
            match make() {
                Some(w) => {
                    self.pending = Some(w);
                    self.pending_who = who;
                }
                None => {
                    self.pending = None;
                    self.framed = None;
                    self.shown = Some(sig);
                    self.empty = true;
                }
            }
        }
        if self.empty && self.pending.is_none() {
            Status::NoModel
        } else if self.size.is_none() || self.pending.is_some() {
            Status::Loading
        } else {
            Status::Ready
        }
    }

    /// The image the preview camera draws into (once it exists).
    pub fn image(&self) -> Option<Handle<Image>> {
        self.image.clone()
    }

    /// The wheel's zoom (× the framing distance).
    pub fn zoom(&self) -> f32 {
        if self.zoom > 0.0 { self.zoom } else { 1.0 }
    }

    /// Drag the view by `frac` of its side (the model follows the mouse).
    pub fn pan_by(&mut self, frac: Vec2) {
        self.pan_asked += frac;
    }

    /// Tilt the view by `by` radians (+ = more from above), within ±70°.
    pub fn tilt_by(&mut self, by: f32) {
        self.tilt = Some((self.tilt() + by).clamp(-TILT, TILT));
    }

    fn tilt(&self) -> f32 {
        self.tilt.unwrap_or(START_TILT)
    }

    /// Turn it by `by` radians (a drag; stops Spin).
    pub fn turn_by(&mut self, by: f32) {
        self.spin = false;
        self.yaw = (self.yaw + by).rem_euclid(std::f32::consts::TAU);
    }

    /// The view as it first was: facing, tilt, pan and zoom back to the start (Spin kept).
    pub fn recenter(&mut self) {
        self.yaw = 0.0;
        self.tilt = None;
        self.pan = Vec2::ZERO;
        self.pan_asked = Vec2::ZERO;
        self.zoom = 1.0;
    }

    /// Turned, tilted, panned or zoomed away from the start (a spin's turning doesn't count).
    pub fn moved(&self) -> bool {
        (!self.spin && self.yaw.min(std::f32::consts::TAU - self.yaw) > 0.001)
            || self.tilt.is_some_and(|t| (t - START_TILT).abs() > 0.001)
            || self.pan != Vec2::ZERO
            || self.pan_asked != Vec2::ZERO || (self.zoom() - 1.0).abs() > 0.001
    }

    /// Wheel `steps` (positive = closer).
    pub fn zoom_by(&mut self, steps: f32) {
        self.zoom = (self.zoom() * (-steps * 0.0025).exp()).clamp(ZOOM.0, ZOOM.1);
    }
}

/// The camera's distance from a model `h` tall and `r` around that shows all of it (zoom 1).
fn frame_distance(h: f32, r: f32) -> f32 {
    let extent = h.max(r * 2.0) * 0.5 * 1.15;
    extent / (FOV * 0.5).tan() + r
}

/// How far out the wheel may go for this model (× [`frame_distance`]): until its larger side
/// fills [`LEAST_SHARE`] of the view's height, never closer than zoom 1.
fn max_zoom(h: f32, r: f32) -> f32 {
    let side = h.max(r * 2.0);
    let far = side / (LEAST_SHARE * 2.0 * (FOV * 0.5).tan());
    (far / frame_distance(h, r)).clamp(1.0, ZOOM.1)
}

/// How the preview stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Loading,
    Ready,
    NoModel,
}

/// Marks the preview's model root.
#[derive(Component)]
pub struct PreviewRoot;

fn new_image() -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 4],
        // As a picture file is: the page shows its bytes as they are.
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    // `COPY_SRC`: the picture is read back for the page.
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING
        | TextureUsages::COPY_DST
        | TextureUsages::COPY_SRC
        | TextureUsages::RENDER_ATTACHMENT;
    image
}

fn despawn_model(commands: &mut Commands, root: Entity, extras: &Query<&Extras>) {
    if let Ok(Extras(list)) = extras.get(root) {
        for &e in list {
            commands.entity(e).try_despawn();
        }
    }
    commands.entity(root).try_despawn();
}

/// Place, replace, frame and retire the preview.
#[allow(clippy::too_many_arguments)]
pub fn drive_preview(
    mut commands: Commands,
    mut preview: ResMut<ModelPreview>,
    tables: Option<ResMut<DisplayTables>>,
    mut cache: ResMut<DisplayCache>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut composites: ResMut<super::composite::Composites>,
    mut palettes: ResMut<RigPalettes>,
    world_cam: Query<&GlobalTransform, With<WorldCamera>>,
    extras: Query<&Extras>,
    mut cams: Query<(&mut Camera, &mut Transform), Without<PreviewRoot>>,
    mut roots: Query<&mut Transform, With<PreviewRoot>>,
    time: Res<Time>,
) {
    let Some(mut tables) = tables else { return };
    let p = &mut *preview;
    let asked = p.asked.take();
    if asked.is_some() {
        p.idle = 0;
    } else {
        p.idle = p.idle.saturating_add(1);
    }
    // Nobody looking: stop the camera and drop the model.
    if p.idle > 3 {
        if let Some(root) = p.root.take() {
            despawn_model(&mut commands, root, &extras);
        }
        if let Some((mut cam, _)) = p.camera.and_then(|c| cams.get_mut(c).ok()) {
            cam.is_active = false;
        }
        p.shown = None;
        p.pending = None;
        p.size = None;
        p.empty = false;
        p.framed = None;
        return;
    }
    // The camera and its image, made once.
    if p.camera.is_none() {
        let image = images.add(new_image());
        p.camera = Some(
            commands
                .spawn((
                    Camera3d::default(),
                    Camera {
                        // Before the world camera, every frame it's on.
                        order: -20,
                        // The page's well colour (`--bg-deep` in kit.css).
                        clear_color: ClearColorConfig::Custom(Color::srgb_u8(18, 16, 14)),
                        ..default()
                    },
                    RenderTarget::Image(image.clone().into()),
                    Hdr,
                    Tonemapping::None,
                    Msaa::Off,
                    benilla_world::ffx_glow::FfxGlow::BOOTH,
                    Projection::from(PerspectiveProjection {
                        fov: FOV,
                        near: 0.05,
                        far: 400.0,
                        ..default()
                    }),
                    RenderLayers::layer(PREVIEW_LAYER),
                    Name::new("forge display preview camera"),
                ))
                .id(),
        );
        p.image = Some(image);
    }
    // The image follows the view shown.
    let px = std::mem::take(&mut p.want_px).clamp(256, MAX_SIZE).div_ceil(STEP) * STEP;
    // Only touched when the size changes: every `get_mut` makes the renderer replace the
    // image with its (blank) stored pixels, which wiped the picture each frame; unseen while
    // the camera redraws it, a blink whenever the camera rests (a changed look being built).
    if let Some(h) = p.image.as_ref().filter(|h| images.get(*h).is_some_and(|img| img.width() != px)) {
        if let Some(img) = images.get_mut(h) {
            img.resize(Extent3d {
                width: px,
                height: px,
                depth_or_array_layers: 1,
            });
        }
    }
    // A new display: the old model goes, the new one is resolved.
    if let Some(want) = p.pending.take() {
        let framed = Some((p.pending_who, want.model.model.model_path.clone()));
        if p.framed != framed {
            p.recenter();
            p.framed = framed;
        }
        if let Some(root) = p.root.take() {
            despawn_model(&mut commands, root, &extras);
        }
        let old = p.gen;
        cache.forget(|k| matches!(k, super::display::DisplayKey::Preview(g) if *g == old));
        p.gen = p.gen.wrapping_add(1);
        tables.preview = Some((p.gen, want.model));
        p.shown = Some(want.sig);
        p.size = None;
        p.empty = false;
        p.at = world_cam
            .single()
            .map(|c| c.translation())
            .unwrap_or_default();
    }
    if let (true, Some((_, model))) = (p.shown.is_some() && p.root.is_none() && !p.empty, &tables.preview) {
        let spawn = preview_spawn(p.gen, p.at, p.yaw, model);
        let mut ctx = Resolve {
            tables: &tables,
            server: &server,
            images: &images,
            composites: &mut composites,
        };
        match gather(&spawn, &mut cache, &mut ctx) {
            Gather::Wait => {}
            Gather::NoModel => p.empty = true,
            Gather::Ready => {
                let placed = place(&mut commands, &mut palettes, &spawn, &cache, &tables);
                commands.entity(placed.root).insert((PreviewRoot, RenderLayers::layer(PREVIEW_LAYER)));
                p.root = Some(placed.root);
                p.size = Some((placed.height.max(0.2), placed.radius.max(0.2)));
            }
        }
    }
    // Turn it, and frame it: its middle at the image's centre, all of it in view.
    if p.spin {
        p.yaw = (p.yaw + time.delta_secs() * 0.6).rem_euclid(std::f32::consts::TAU);
    }
    if let Some(mut xf) = p.root.and_then(|r| roots.get_mut(r).ok()) {
        xf.rotation = Quat::from_rotation_y(p.yaw);
    }
    if let Some((mut cam, mut xf)) = p.camera.and_then(|c| cams.get_mut(c).ok()) {
        cam.is_active = p.root.is_some();
        if let Some((h, r)) = p.size {
            let max = max_zoom(h, r);
            if p.zoom() > max {
                p.zoom = max;
            }
            let dist = frame_distance(h, r) * p.zoom();
            // The pan: what the view shows across, in yards at the model, × the drag.
            let across = 2.0 * (dist - r).max(0.1) * (FOV * 0.5).tan();
            let asked = std::mem::take(&mut p.pan_asked) * across;
            let reach = Vec2::new(r.max(0.5) * 1.2, h * 0.5);
            p.pan = (p.pan + asked).clamp(-reach, reach);
            let target = p.at + Vec3::Y * (h * 0.5) + Vec3::new(p.pan.x, p.pan.y, 0.0);
            // In front of its facing (Bevy −Z is its forward at yaw 0), tilted over or under.
            let t = p.tilt();
            let eye = target + Vec3::new(0.0, dist * t.sin(), -dist * t.cos());
            *xf = Transform::from_translation(eye).looking_at(target, Vec3::Y);
        }
    }
}

/// Every part of the preview's model on its layer, the effects it spawned outside its own
/// hierarchy too (they come a frame after the root, so this runs every frame).
pub fn keep_on_layer(
    mut commands: Commands,
    preview: Res<ModelPreview>,
    children: Query<&Children>,
    extras: Query<&Extras>,
    layers: Query<Option<&RenderLayers>>,
) {
    let Some(root) = preview.root else { return };
    let want = RenderLayers::layer(PREVIEW_LAYER);
    let mut all: Vec<Entity> = vec![root];
    all.extend(children.iter_descendants(root));
    if let Ok(Extras(list)) = extras.get(root) {
        for &e in list {
            all.push(e);
            all.extend(children.iter_descendants(e));
        }
    }
    for e in all {
        if layers.get(e).is_ok_and(|l| l != Some(&want)) {
            commands.entity(e).try_insert(want.clone());
        }
    }
}

/// The spawn the preview places: a creature standing, facing `yaw`, holding what `model` does.
fn preview_spawn(gen: u32, at: Vec3, yaw: f32, model: &PreviewModel) -> Spawn {
    Spawn {
        kind: SpawnKind::Creature,
        guid: PREVIEW_GUID,
        entry: 0,
        map: 0,
        pos: bevy_to_wow(at),
        orientation: yaw,
        name: String::new(),
        subname: String::new(),
        level: (0, 0),
        display_id: gen,
        type_or_rank: 0,
        scale: 0.0,
        rotation: None,
        equip: model.held,
        mount_display: 0,
        stand_state: 0,
        sheath_state: model.sheath,
        faction: 0,
    }
}

#[cfg(test)]
mod zoom_tests {
    use super::*;

    /// Zoomed all the way out, a gnome and a hydra both fill about the same share of the view.
    #[test]
    fn the_limit_follows_the_model() {
        for (h, r) in [(1.0, 0.3), (2.0, 0.5), (12.0, 6.0)] {
            let dist = frame_distance(h, r) * max_zoom(h, r);
            let share = h.max(r * 2.0) / (2.0 * dist * (FOV * 0.5).tan());
            assert!((share - LEAST_SHARE).abs() < 0.01, "{h}×{r}: {share}");
        }
    }
}
