//! Overhead names, drawn the way the client draws them (benilla's `nameplates.rs`):
//!
//! - Face: the game's own `UNIT_NAME_FONT`, `Fonts\FRIZQT__.TTF` from the client's MPQs (what the
//!   enUS `Fonts.xml` assigns; forge runs no Lua to read it).
//! - Geometry: camera-facing text in the 3D world, depth-tested.
//! - Hidden while behind something: terrain, a building or a solid doodad between the camera and
//!   the name point ([`crate::world::occlusion`]) hides the whole name, where the client would clip it
//!   pixel by pixel. Names are rechecked a few dozen per frame in turn, new ones at once.
//! - Lines: the name, then `<Subname>` under it.
//! - Seat: the top line's baseline sits `lineCount` pitches above the model's posed PlayerName
//!   attachment, the block hanging down a pitch per line.
//! - Size: one pitch is 0.2 yd, growing for units whose name point is over 4 yd up.
//! - Colour: the selector's ([`crate::world::reaction`]), the same as the ring.
//!
//! Editor differences: the client shows NPC names by its "NPC Names" option and never names a
//! gameobject; forge shows creature names within `[viewer] view_distance` while "Names over
//! spawns" is on (the selection's always, as the client always names its target), and names
//! gameobjects in white only when World › Gameobject names is on (off by default).

use std::collections::HashMap;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use benilla_assets::coords::wow_to_bevy;
use benilla_assets::{AssetSet, LockRecover, WorldAssets};
use benilla_world::rig_anim::RigPose;
use benilla_world::sky_order::Rung;
use benilla_world::view::WorldCamera;

use crate::startup::config::ForgeConfig;
use crate::db::Spawn;
use crate::records::spawns::SpawnKind;
use crate::world::reaction::{self, Factions, Tint};
use crate::world::spawns::{SpawnFilter, SpawnStore};

pub struct NamesPlugin;

impl Plugin for NamesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Plates>()
            .add_systems(Startup, load_name_font.after(AssetSet::Open))
            .add_systems(Update, drive_names.after(crate::world::models::ModelsSet));
    }
}

/// `UNIT_NAME_FONT` as the enUS client sets it.
pub(crate) const UNIT_NAME_FONT: &str = "Fonts\\FRIZQT__.TTF";
/// The bake's pixels per line pitch; it only sets crispness (benilla bakes at 36 too).
const BAKE_PX: f32 = 36.0;
/// Transparent margin around a baked block, in pixels, so filtering never clips a glyph.
const PAD: u32 = 2;
/// The client's size law: `d > KNEE ? d/KNEE · RATE · FLOOR : FLOOR` yards per pitch, `d` the
/// name point's height above the feet.
const SCALE_FLOOR: f32 = 0.2;
const SCALE_KNEE: f32 = 4.0;
const SCALE_RATE: f32 = 1.5;
/// At most this many names at once, nearest first.
const MAX_NAMES: usize = 400;
/// How many shown names' lines of sight are rechecked per frame (new names are always checked).
const TRACE_BUDGET: usize = 48;
/// A blocker this close to the name point doesn't count (the unit's own ground or wall).
const TRACE_SLACK: f32 = 0.3;

#[derive(Resource)]
struct NameFont(FontVec);

fn load_name_font(mut commands: Commands, world_assets: Option<Res<WorldAssets>>) {
    let Some(world_assets) = world_assets else {
        return;
    };
    let bytes = world_assets.chain.lock_recover().read_file(UNIT_NAME_FONT);
    match bytes
        .map_err(|e| e.to_string())
        .and_then(|b| FontVec::try_from_vec(b).map_err(|e| e.to_string()))
    {
        Ok(font) => commands.insert_resource(NameFont(font)),
        Err(e) => warn!("forge: {UNIT_NAME_FONT} unavailable, no spawn names ({e})"),
    }
}

/// One baked name block: the camera-facing quad and its glyphs.
struct Baked {
    mesh: Handle<Mesh>,
    image: Handle<Image>,
}

/// A live name entity and what it shows.
struct Live {
    entity: Entity,
    text: String,
    tint: Tint,
}

#[derive(Resource, Default)]
struct Plates {
    /// Spawn index → its name entity.
    live: HashMap<usize, Live>,
    /// Text → its bake; shared by every spawn with that name.
    baked: HashMap<String, Baked>,
    materials: HashMap<(String, Tint), Handle<StandardMaterial>>,
    /// Spawn index → whether its name is behind something, from its last check.
    blocked: HashMap<usize, bool>,
    /// Advances each frame, rotating which names are rechecked.
    frame: usize,
    /// The spawn list the indices in `live` belong to.
    list: (Option<u32>, u64, usize),
}

impl Plates {
    fn drop_live(&mut self, commands: &mut Commands) {
        for (_, l) in self.live.drain() {
            commands.entity(l.entity).try_despawn();
        }
        self.blocked.clear();
    }
}

/// The name's lines, as the client builds an NPC's: the name, then `<Subname>`.
fn name_text(s: &Spawn) -> String {
    if s.subname.is_empty() {
        s.name.clone()
    } else {
        format!("{}\n<{}>", s.name, s.subname)
    }
}

fn height_scale(d: f32) -> f32 {
    if d > SCALE_KNEE {
        (d / SCALE_KNEE) * SCALE_RATE * SCALE_FLOOR
    } else {
        SCALE_FLOOR
    }
}

/// Show, place and colour the names near the camera.
#[allow(clippy::too_many_arguments)]
fn drive_names(
    mut commands: Commands,
    mut plates: ResMut<Plates>,
    font: Option<Res<NameFont>>,
    store: Res<SpawnStore>,
    filter: Res<SpawnFilter>,
    cfg: Res<ForgeConfig>,
    factions: Option<Res<Factions>>,
    camera: Query<&GlobalTransform, With<WorldCamera>>,
    poses: Query<&RigPose>,
    globals: Query<&GlobalTransform>,
    trace: crate::world::occlusion::WorldTrace,
    mut transforms: Query<(
        &mut Transform,
        &mut Visibility,
        &mut Mesh3d,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let plates = &mut *plates;
    // A new spawn list: the indices changed meaning.
    let list = (store.map, store.generation, store.spawns.len());
    if plates.list != list {
        plates.list = list;
        plates.drop_live(&mut commands);
    }
    let (Some(font), Ok(cam)) = (font, camera.single()) else {
        return;
    };
    let eye = cam.translation();
    let facing = cam.rotation();
    let max = cfg.config.viewer.view_distance;

    // Which spawns are named this frame, nearest first.
    let mut near = store.near(eye, max);
    if let Some(sel) = store.selected {
        if !near.contains(&sel) {
            near.push(sel);
        }
    }
    let mut wanted: Vec<(usize, f32)> = near
        .into_iter()
        .filter_map(|i| {
            let s = &store.spawns[i];
            let selected = store.selected == Some(i);
            let toggle = match s.kind {
                SpawnKind::Creature => filter.labels,
                // Gameobject names follow their own switch, the selection's included.
                SpawnKind::GameObject => filter.object_labels,
            };
            if s.kind == SpawnKind::GameObject && !toggle {
                return None;
            }
            if !selected && (!toggle || !filter.shows(s.kind)) {
                return None;
            }
            let d2 = wow_to_bevy(s.pos).distance_squared(eye);
            (selected || d2 <= max * max).then_some((i, d2))
        })
        .collect();
    wanted.sort_by(|a, b| a.1.total_cmp(&b.1));
    wanted.truncate(MAX_NAMES);

    // Each shown name is rechecked every `stride` frames.
    plates.frame = plates.frame.wrapping_add(1);
    let stride = wanted.len().div_ceil(TRACE_BUDGET).max(1);

    let mut keep = Vec::with_capacity(wanted.len());
    for (k, &(i, _)) in wanted.iter().enumerate() {
        let s = &store.spawns[i];
        let feet = wow_to_bevy(s.pos);
        let anchor = name_point(&store, i, feet, &poses, &globals);
        let due = !plates.blocked.contains_key(&i) || (k + plates.frame).is_multiple_of(stride);
        if due {
            plates
                .blocked
                .insert(i, trace.blocked(eye, anchor, TRACE_SLACK));
        }
        let shown = if plates.blocked.get(&i).copied().unwrap_or(false) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        let place = Transform {
            translation: anchor,
            rotation: facing,
            scale: Vec3::splat(height_scale(anchor.y - feet.y)),
        };
        let text = name_text(s);
        let tint = reaction::tint(s, factions.as_deref());

        let current = plates
            .live
            .get(&i)
            .map(|l| (l.text == text, l.tint == tint, l.entity));
        if let Some((true, true, entity)) = current {
            if let Ok((mut tf, mut vis, ..)) = transforms.get_mut(entity) {
                *tf = place;
                vis.set_if_neq(shown);
            }
            keep.push(i);
            continue;
        }
        let baked = plates
            .baked
            .entry(text.clone())
            .or_insert_with(|| bake(&font.0, &text, &mut meshes, &mut images));
        let (mesh, image) = (baked.mesh.clone(), baked.image.clone());
        let material = plates
            .materials
            .entry((text.clone(), tint))
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: tint.color(),
                    base_color_texture: Some(image),
                    unlit: true,
                    // Depth-tested; blended names don't write depth (benilla's deviation).
                    alpha_mode: AlphaMode::Blend,
                    cull_mode: None,
                    // After ordinary transparents, so water never covers a name.
                    depth_bias: Rung::NAMEPLATE,
                    ..default()
                })
            })
            .clone();
        match current {
            Some((_, _, entity)) => {
                if let Ok((mut tf, mut vis, mut m, mut mat)) = transforms.get_mut(entity) {
                    *tf = place;
                    vis.set_if_neq(shown);
                    m.0 = mesh;
                    mat.0 = material;
                }
                let live = plates.live.get_mut(&i).expect("just looked up");
                live.text = text;
                live.tint = tint;
            }
            None => {
                let entity = commands
                    .spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        place,
                        shown,
                        Name::new("spawn name"),
                    ))
                    .id();
                plates.live.insert(i, Live { entity, text, tint });
            }
        }
        keep.push(i);
    }

    // Names no longer wanted go.
    if plates.live.len() > keep.len() {
        let keep: std::collections::HashSet<usize> = keep.into_iter().collect();
        plates.live.retain(|i, l| {
            let stays = keep.contains(i);
            if !stays {
                commands.entity(l.entity).try_despawn();
            }
            stays
        });
        plates.blocked.retain(|i, _| keep.contains(i));
    }
}

/// The world point the name hangs from: the model's posed PlayerName attachment, else the
/// client's fallback height above the feet.
fn name_point(
    store: &SpawnStore,
    i: usize,
    feet: Vec3,
    poses: &Query<&RigPose>,
    globals: &Query<&GlobalTransform>,
) -> Vec3 {
    let Some(overhead) = store.overheads.get(i) else {
        return feet + Vec3::Y * crate::world::spawns::CREATURE_HEIGHT;
    };
    store
        .models
        .get(i)
        .copied()
        .flatten()
        .zip(overhead.point)
        .and_then(|(root, (bone, offset))| {
            let pose = poses.get(root).ok()?;
            let frame = globals.get(pose.joints_root).ok()?;
            pose.posed_point(frame, bone, offset)
        })
        .unwrap_or(feet + Vec3::Y * overhead.fallback)
}

/// Bake a name block: white glyphs with coverage alpha (the material tints them), and a quad in
/// pitch units seated so line `i`'s baseline is at `y = lineCount − i`, centred on `x = 0`.
fn bake(
    font: &FontVec,
    text: &str,
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
) -> Baked {
    let scaled = font.as_scaled(PxScale::from(BAKE_PX));
    let (ascent, descent) = (scaled.ascent(), scaled.descent());
    let lines: Vec<&str> = text.lines().collect();
    let n = lines.len().max(1);

    // Lay each line out from x = 0.
    let layouts: Vec<(Vec<ab_glyph::Glyph>, f32)> = lines
        .iter()
        .map(|line| {
            let mut x = 0.0;
            let mut prev = None;
            let mut glyphs = Vec::new();
            for c in line.chars() {
                let id = scaled.glyph_id(c);
                if let Some(p) = prev {
                    x += scaled.kern(p, id);
                }
                glyphs.push(id.with_scale_and_position(BAKE_PX, ab_glyph::point(x, 0.0)));
                x += scaled.h_advance(id);
                prev = Some(id);
            }
            (glyphs, x)
        })
        .collect();
    let widest = layouts.iter().map(|l| l.1).fold(1.0_f32, f32::max);
    let w = widest.ceil() as u32 + 2 * PAD;
    let block = ascent - descent + (n - 1) as f32 * BAKE_PX;
    let h = block.ceil() as u32 + 2 * PAD;

    let mut alpha = vec![0u8; (w * h) as usize];
    for (li, (glyphs, line_w)) in layouts.iter().enumerate() {
        let x0 = PAD as f32 + (widest - line_w) * 0.5;
        let baseline = PAD as f32 + ascent + li as f32 * BAKE_PX;
        for g in glyphs {
            let mut g = g.clone();
            g.position = ab_glyph::point(g.position.x + x0, baseline);
            let Some(outline) = font.outline_glyph(g) else {
                continue;
            };
            let b = outline.px_bounds();
            outline.draw(|gx, gy, c| {
                let (x, y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    return;
                }
                let at = (y as u32 * w + x as u32) as usize;
                alpha[at] = alpha[at].max((c.clamp(0.0, 1.0) * 255.0) as u8);
            });
        }
    }
    let rgba: Vec<u8> = alpha.iter().flat_map(|&a| [255, 255, 255, a]).collect();
    let mut image = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();

    // Pixel row 0 is `PAD + ascent` above the first baseline, which sits at y = n.
    let top = n as f32 + (PAD as f32 + ascent) / BAKE_PX;
    let bottom = top - h as f32 / BAKE_PX;
    let half = w as f32 / BAKE_PX * 0.5;
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [-half, top, 0.0],
            [half, top, 0.0],
            [half, bottom, 0.0],
            [-half, bottom, 0.0],
        ],
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
    mesh.insert_indices(Indices::U32(vec![0, 2, 1, 0, 3, 2]));
    Baked {
        mesh: meshes.add(mesh),
        image: images.add(image),
    }
}
