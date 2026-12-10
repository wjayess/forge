//! Displays: a creature, gameobject, item or effect model resolved from the client's tables and
//! built once (meshes from the engine's form builder, materials from its batch materials), shared
//! by every instance that draws it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;

use benilla_assets::materials::WowModelMaterial;
use benilla_assets::{
    m2_url, skin_url, texture_url, wmo_url, BillboardInfo, M2Model, ModelAnimations,
    ModelAttachment, ModelEmitter, ModelLight, ModelRibbon, ModelSkeleton, ModelSubmesh, WmoModel,
};
use benilla_formats::{CharSkinSlot, EquipGeosets, ItemDisplay, ModelBlend, NpcAppearance};
use benilla_world::model_forms::ModelForms;
use benilla_world::model_render::{M2BatchMaterials, ModelKind};

use super::composite::{self, Composites};
use super::DisplayTables;
use crate::world::spawns::PickBox;
use benilla_assets::coords::wow_to_bevy;

/// What a model is and which row names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DisplayKey {
    /// `CreatureDisplayInfo` id (spawns and mounts).
    Creature(u32),
    /// `GameObjectDisplayInfo` id.
    GameObject(u32),
    /// `ItemDisplayInfo` id, as which piece.
    Item(u32, ItemKind),
    /// An `ItemVisualEffects` glow model, by path.
    Effect(String),
    /// The display editor's preview: an edited display not saved yet, by its generation
    /// ([`super::DisplayTables::preview`]).
    Preview(u32),
}

/// Which model of an item display, and where its file lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    Weapon,
    Shield,
    ShoulderLeft,
    ShoulderRight,
    /// Helms are modelled per race and sex.
    Helm {
        race: u8,
        sex: u8,
    },
}

/// A display's model asset while it loads.
#[derive(Clone)]
enum ModelHandle {
    M2(Handle<M2Model>),
    Wmo(Handle<WmoModel>),
}

/// What a display resolved to, before its model has loaded.
pub struct Pending {
    handle: ModelHandle,
    kind: ModelKind,
    /// The model's folder, where creature skins and item textures live.
    dir: String,
    /// The creature's `Monster1/2/3` skin names.
    skins: [Option<String>; 3],
    /// An item's texture, bound to the model's object (type 2) batches.
    object_texture: Option<String>,
    npc: Option<NpcAppearance>,
    /// The cloak a humanoid wears (an `ItemDisplayInfo` id), 0 for none: only a body dressed
    /// for the preview has one (NPCs have no cloak column).
    cloak: u32,
    /// A humanoid's composited body, filled in when its composite lands.
    body_override: Option<Handle<Image>>,
    item_visual: i32,
    display_scale: f32,
    dbc_scale: f32,
}

pub enum DisplayState {
    Loading(Box<Pending>),
    Ready(Arc<Built>),
    /// No model: no table row, no model path, or the file failed to load.
    Empty,
}

/// One drawn batch of a built display.
pub struct Part {
    pub mesh: Handle<Mesh>,
    /// The skinned twin, drawn when the instance got a palette slot.
    pub skinned: Option<Handle<Mesh>>,
    pub material: Handle<WowModelMaterial>,
    pub blend: ModelBlend,
    pub aabb: Option<Aabb>,
}

/// A batch drawn as a camera-facing card (glows, coronae, the quest `!`).
pub struct Card {
    pub mesh: Handle<Mesh>,
    pub material: Handle<WowModelMaterial>,
    pub blend: ModelBlend,
    pub aabb: Option<Aabb>,
    pub info: BillboardInfo,
}

/// A display ready to place.
pub struct Built {
    pub kind: ModelKind,
    pub parts: Vec<Part>,
    pub cards: Vec<Card>,
    pub skeleton: ModelSkeleton,
    pub ibp: Option<Handle<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
    pub anims: Option<ModelAnimations>,
    /// The idle's authored box, the culling bound of a skinned part.
    pub idle_aabb: Option<Aabb>,
    pub emitters: Vec<ModelEmitter>,
    pub ribbons: Vec<ModelRibbon>,
    pub lights: Vec<ModelLight>,
    pub attachments: Vec<ModelAttachment>,
    /// A humanoid's appearance, which picks its helm and shoulder models.
    pub npc: Option<NpcAppearance>,
    /// An item's permanent glow (`ItemDisplayInfo` → `ItemVisuals`), 0 for none.
    pub item_visual: i32,
    /// Model-local height and footprint radius in yards, before the instance's scale.
    pub height: f32,
    pub radius: f32,
    /// The box a click takes it by, model-local ([`PickBox`]).
    pub pick: PickBox,
    /// The selection ring's model-local radius, the client's footprint
    /// (`M2Bounds::ring_footprint`, 1.2 for a model without bounds); a WMO's footprint radius.
    pub ring: f32,
    /// The header box's height, model-local: where an overhead name sits on a model with no
    /// PlayerName attachment (`feet + scale × this × 1.25`).
    pub bbox_z: f32,
    /// `CreatureModelData.modelScale × CreatureDisplayInfo.scale`: the server's size fallback.
    pub dbc_scale: f32,
    /// `CreatureDisplayInfo.scale` alone: how a mount is sized under its rider.
    pub display_scale: f32,
}

impl Built {
    /// The model's attachment point `id`: its bone and model-local offset.
    pub fn attachment(&self, id: u16) -> Option<&ModelAttachment> {
        self.attachments.iter().find(|a| a.id == id)
    }
}

#[derive(Resource, Default)]
pub struct DisplayCache {
    displays: HashMap<DisplayKey, DisplayState>,
    /// Keys still loading, walked each frame.
    pending: HashSet<DisplayKey>,
}

/// Where a display stands.
pub enum Status<'a> {
    Loading,
    Ready(&'a Arc<Built>),
    Empty,
}

impl DisplayCache {
    pub fn built(&self, key: &DisplayKey) -> Option<&Arc<Built>> {
        match self.displays.get(key) {
            Some(DisplayState::Ready(b)) => Some(b),
            _ => None,
        }
    }

    pub fn status(&self, key: &DisplayKey) -> Status<'_> {
        match self.displays.get(key) {
            Some(DisplayState::Ready(b)) => Status::Ready(b),
            Some(DisplayState::Empty) => Status::Empty,
            _ => Status::Loading,
        }
    }

    /// Drop the displays `gone` says no longer hold (the display tables changed; a
    /// preview replaced), so they're resolved again when next asked for. Placed instances keep
    /// what they have until they're placed again.
    pub fn forget(&mut self, gone: impl Fn(&DisplayKey) -> bool) {
        self.displays.retain(|k, _| !gone(k));
        self.pending.retain(|k| !gone(k));
    }

    /// Start resolving a display if this is the first time it is asked for.
    pub fn request(&mut self, key: &DisplayKey, ctx: &mut Resolve) {
        if self.displays.contains_key(key) {
            return;
        }
        let state = match resolve(key, ctx) {
            Some(p) => {
                self.pending.insert(key.clone());
                DisplayState::Loading(Box::new(p))
            }
            None => DisplayState::Empty,
        };
        self.displays.insert(key.clone(), state);
    }
}

/// What resolving a display needs.
pub struct Resolve<'a> {
    pub tables: &'a DisplayTables,
    pub server: &'a AssetServer,
    pub images: &'a Assets<Image>,
    pub composites: &'a mut Composites,
}

/// A display to its model asset, or `None` when it names none.
fn resolve(key: &DisplayKey, ctx: &mut Resolve) -> Option<Pending> {
    let tables = ctx.tables;
    let server = ctx.server;
    let blank = |handle: ModelHandle, kind: ModelKind, dir: String| Pending {
        handle,
        kind,
        dir,
        skins: Default::default(),
        object_texture: None,
        npc: None,
        cloak: 0,
        body_override: None,
        item_visual: 0,
        display_scale: 1.0,
        dbc_scale: 1.0,
    };
    let creature = |m: benilla_formats::CreatureModel, display_scale: f32, ctx: &mut Resolve| {
        let mut p = blank(
            ModelHandle::M2(ctx.server.load(m2_url(&m.model_path))),
            ModelKind::Creature,
            model_dir(&m.model_path).to_string(),
        );
        p.skins = m.textures;
        p.dbc_scale = m.scale;
        p.display_scale = display_scale;
        // A humanoid with no baked body gets one composited from its pieces.
        if let Some(npc) = &m.npc_appearance {
            if npc.bake_name.is_none() {
                p.body_override = composite::start(npc, ctx);
            }
        }
        p.npc = m.npc_appearance;
        p
    };
    match key {
        DisplayKey::Preview(g) => {
            let (gen, shown) = tables.preview.clone()?;
            (gen == *g && shown.model.scale > 0.0).then(|| {
                let mut p = creature(shown.model, shown.display_scale, ctx);
                p.cloak = shown.cloak;
                p
            })
        }
        DisplayKey::Creature(id) => {
            let m = tables.creatures.model(*id).filter(|m| m.scale > 0.0)?;
            let mut p = blank(
                ModelHandle::M2(server.load(m2_url(&m.model_path))),
                ModelKind::Creature,
                model_dir(&m.model_path).to_string(),
            );
            p.skins = m.textures;
            p.dbc_scale = m.scale;
            p.display_scale = tables.creatures.display_scale(*id).unwrap_or(1.0);
            // A humanoid with no baked body gets one composited from its pieces.
            if let Some(npc) = &m.npc_appearance {
                if npc.bake_name.is_none() {
                    p.body_override = composite::start(npc, ctx);
                }
            }
            p.npc = m.npc_appearance;
            Some(p)
        }
        DisplayKey::GameObject(id) => {
            let path = tables.gameobjects.model_path(*id)?;
            let handle = if path.to_ascii_lowercase().ends_with(".wmo") {
                ModelHandle::Wmo(server.load(wmo_url(path)))
            } else {
                ModelHandle::M2(server.load(m2_url(path)))
            };
            Some(blank(
                handle,
                ModelKind::GameObject,
                model_dir(path).to_string(),
            ))
        }
        DisplayKey::Item(id, kind) => {
            let d = tables.items.as_ref()?.get(*id)?;
            let (dir_name, col) = match kind {
                ItemKind::Weapon => ("Weapon", 0),
                ItemKind::Shield => ("Shield", 0),
                ItemKind::ShoulderLeft => ("Shoulder", 0),
                ItemKind::ShoulderRight => ("Shoulder", 1),
                ItemKind::Helm { .. } => ("Head", 0),
            };
            let mut model = d.model[col].clone()?;
            if let ItemKind::Helm { race, sex } = kind {
                // `<stem>_<race prefix><M|F>.m2`; a race with no ChrRaces row wears no helm.
                let prefix = tables.races.as_ref()?.client_prefix(u32::from(*race))?;
                let stem = model.strip_suffix(".m2").unwrap_or(&model).to_string();
                let letter = if *sex == 1 { 'F' } else { 'M' };
                model = format!("{stem}_{prefix}{letter}.m2");
            }
            let dir = format!("Item\\ObjectComponents\\{dir_name}");
            let mut p = blank(
                ModelHandle::M2(server.load(m2_url(&format!("{dir}\\{model}")))),
                ModelKind::Creature,
                dir,
            );
            p.object_texture = d.model_texture[col].clone();
            // Only hand items glow; helm and shoulder sites never light one.
            if matches!(kind, ItemKind::Weapon | ItemKind::Shield) {
                p.item_visual = d.item_visual;
            }
            Some(p)
        }
        DisplayKey::Effect(path) => Some(blank(
            ModelHandle::M2(server.load(m2_url(path))),
            ModelKind::Creature,
            model_dir(path).to_string(),
        )),
    }
}

/// `Creature\Kobold\Kobold.mdx` → `Creature\Kobold`.
fn model_dir(path: &str) -> &str {
    path.rsplit_once(['\\', '/']).map(|(d, _)| d).unwrap_or("")
}

/// Character textures are clamped, as the client binds them.
const CHAR_WRAP: (bool, bool) = (false, false);

/// A humanoid NPC's resolved look: which geosets show and its three character textures.
struct NpcLook {
    visible: benilla_formats::VisibleGeosets,
    body: Option<Handle<Image>>,
    hair: Option<Handle<Image>>,
    skin_extra: Option<Handle<Image>>,
    /// The cloak's cloth, drawn on the body's cape batches.
    cape: Option<Handle<Image>>,
}

/// Where a cloak's cloth is: its display's first texture, in this folder.
const CAPE_DIR: &str = "Item\\ObjectComponents\\Cape";

/// The worn armour's ItemDisplayInfo rows by body slot (shirt … tabard), from the
/// `CreatureDisplayInfoExtra` columns 2..=9.
pub fn worn<'a>(npc: &NpcAppearance, tables: &'a DisplayTables) -> [Option<&'a ItemDisplay>; 8] {
    let mut worn: [Option<&ItemDisplay>; 8] = [None; 8];
    if let Some(items) = &tables.items {
        for (i, slot) in worn.iter_mut().enumerate() {
            let id = npc.equipment[i + 2];
            if id != 0 {
                *slot = items.get(id);
            }
        }
    }
    worn
}

fn npc_look(
    p: &Pending,
    npc: &NpcAppearance,
    tables: &DisplayTables,
    server: &AssetServer,
) -> Option<NpcLook> {
    let geosets = tables.geosets.as_ref()?;
    let worn = worn(npc, tables);
    let mut equip = EquipGeosets::default();
    for (i, row) in worn.iter().enumerate() {
        equip.bodyslots[i] = row.map(|r| r.geoset_groups);
    }
    equip.forearm_dressed = benilla_formats::forearm_dressed(&worn);
    // A cloak picks its shape by its display's first geoset group.
    let cloak = tables.items.as_ref().filter(|_| p.cloak != 0).and_then(|items| items.get(p.cloak));
    equip.cloak = cloak.map(|c| c.geoset_groups[0]);
    if npc.equipment[0] != 0 {
        equip.helm_vis = tables
            .items
            .as_ref()
            .and_then(|items| items.get(npc.equipment[0]))
            .and_then(ItemDisplay::worn_helm_vis);
    }
    let visible =
        geosets.visible_geosets(npc.race, npc.sex, npc.hair_style, npc.facial_hair, &equip);
    let load = |path: &str| server.load::<Image>(texture_url(path, CHAR_WRAP));
    let sections = tables.sections.as_ref();
    let body = match (&p.body_override, &npc.bake_name) {
        (Some(h), _) => Some(h.clone()),
        (None, Some(name)) => Some(load(&format!("Textures\\BakedNpcTextures\\{name}"))),
        // No bake and no composite: the bare skin colour.
        (None, None) => sections
            .and_then(|s| s.skin_texture(npc.race, npc.sex, npc.skin))
            .map(load),
    };
    let hair = sections
        .and_then(|s| s.hair_mesh_texture(npc.race, npc.sex, npc.hair_style, npc.hair_color))
        .map(load);
    let skin_extra = sections
        .and_then(|s| s.skin_extra_texture(npc.race, npc.sex, npc.skin))
        .map(load);
    let cape = cloak.and_then(|c| c.model_texture[0].as_deref()).map(|name| server.load(skin_url(CAPE_DIR, name)));
    Some(NpcLook {
        visible,
        body,
        hair,
        skin_extra,
        cape,
    })
}

/// Build every loading display whose asset and mesh forms are ready.
#[allow(clippy::too_many_arguments)]
pub fn build_displays(
    mut cache: ResMut<DisplayCache>,
    tables: Option<Res<DisplayTables>>,
    server: Res<AssetServer>,
    m2s: Res<Assets<M2Model>>,
    wmos: Res<Assets<WmoModel>>,
    mut forms: ResMut<ModelForms>,
    mut mats: M2BatchMaterials,
) {
    let Some(tables) = tables else { return };
    if cache.pending.is_empty() || !mats.ready() {
        return;
    }
    let cache = &mut *cache;
    let keys: Vec<DisplayKey> = cache.pending.iter().cloned().collect();
    for key in keys {
        let Some(DisplayState::Loading(p)) = cache.displays.get(&key) else {
            cache.pending.remove(&key);
            continue;
        };
        let failed = match &p.handle {
            ModelHandle::M2(h) => server.load_state(h).is_failed(),
            ModelHandle::Wmo(h) => server.load_state(h).is_failed(),
        };
        let next = if failed {
            Some(DisplayState::Empty)
        } else {
            build(p, &tables, &server, &m2s, &wmos, &mut forms, &mut mats)
                .map(|b| DisplayState::Ready(Arc::new(b)))
        };
        if let Some(state) = next {
            cache.displays.insert(key.clone(), state);
            cache.pending.remove(&key);
        }
    }
}

/// A display's parts, or `None` while its asset or forms are still on the way.
fn build(
    p: &Pending,
    tables: &DisplayTables,
    server: &AssetServer,
    m2s: &Assets<M2Model>,
    wmos: &Assets<WmoModel>,
    forms: &mut ModelForms,
    mats: &mut M2BatchMaterials,
) -> Option<Built> {
    match &p.handle {
        ModelHandle::M2(h) => {
            let model = m2s.get(h)?;
            // Both forms: the static one for unrigged instances, the skinned twin for rigs.
            if !forms.require_rigged(h, 0) {
                return None;
            }
            let look = p.npc.as_ref().and_then(|n| npc_look(p, n, tables, server));
            let slices = forms.slices(h);
            let (stat, skin) = (slices.stat, slices.skin.unwrap_or(&[]));
            let mut parts = Vec::with_capacity(model.submeshes.len());
            let mut cards = Vec::new();
            for (i, sub) in model.submeshes.iter().enumerate() {
                if look
                    .as_ref()
                    .is_some_and(|l| !l.visible.contains(&sub.geoset_id))
                {
                    continue;
                }
                let Some((mesh, aabb)) = stat.get(i).cloned() else {
                    continue;
                };
                let texture = submesh_texture(sub, p, look.as_ref(), server);
                // The authored batch order (index + 1) keys the batch's own material.
                let order = u16::try_from(i + 1).unwrap_or(u16::MAX);
                let material = mats.steady(sub, texture, order)?;
                match &sub.billboard {
                    Some(info) => cards.push(Card {
                        mesh,
                        material,
                        blend: sub.blend,
                        aabb,
                        info: info.clone(),
                    }),
                    None => parts.push(Part {
                        mesh,
                        skinned: skin.get(i).cloned(),
                        material,
                        blend: sub.blend,
                        aabb,
                    }),
                }
            }
            let idle_aabb = model
                .animations
                .as_ref()
                .and_then(|a| a.idle_clip())
                .filter(|c| c.bounds_max.cmpgt(c.bounds_min).all())
                .map(|c| Aabb::from_min_max(c.bounds_min, c.bounds_max));
            let (height, radius) = match model.bounds {
                Some(b) => {
                    let dx = b.bbox_max[0] - b.bbox_min[0];
                    let dy = b.bbox_max[1] - b.bbox_min[1];
                    (
                        (b.bbox_max[2] - b.bbox_min[2]).max(0.5),
                        (dx.max(dy) * 0.5).max(0.3),
                    )
                }
                None => extent(&parts),
            };
            // Where it stands in its idle (a bat hovers over its spot, wings out), else the
            // header's box, else its parts'.
            let header = model.bounds.map(|b| {
                let (a, c) = (wow_to_bevy(b.bbox_min), wow_to_bevy(b.bbox_max));
                PickBox::new(a.min(c), a.max(c))
            });
            let pick = idle_aabb
                .map(|a| PickBox::new(a.min().into(), a.max().into()))
                .or(header)
                .or_else(|| parts_box(&parts))
                .unwrap_or_else(|| PickBox::upright(height, radius));
            let (ring, bbox_z) = match model.bounds {
                Some(b) => (b.ring_footprint, b.bbox_max[2] - b.bbox_min[2]),
                None => (benilla_formats::DEGENERATE_RING_FOOTPRINT, height),
            };
            Some(Built {
                kind: p.kind,
                parts,
                cards,
                skeleton: model.skeleton.clone(),
                ibp: Some(model.inverse_bindposes.clone()),
                anims: model.animations.clone(),
                idle_aabb,
                emitters: model.emitters.clone(),
                ribbons: model.ribbons.clone(),
                lights: model.lights.clone(),
                attachments: model.attachments.clone(),
                npc: p.npc.clone(),
                item_visual: p.item_visual,
                height,
                radius,
                pick,
                ring,
                bbox_z,
                dbc_scale: p.dbc_scale,
                display_scale: p.display_scale,
            })
        }
        ModelHandle::Wmo(h) => {
            let model = wmos.get(h)?;
            if !forms.require_static(h, 0) {
                return None;
            }
            let stat = forms.slices(h).stat;
            let mut parts = Vec::with_capacity(model.submeshes.len());
            for (i, sub) in model.submeshes.iter().enumerate() {
                let Some((mesh, aabb)) = stat.get(i).cloned() else {
                    continue;
                };
                let material = mats.steady(sub, sub.texture.clone(), 0)?;
                parts.push(Part {
                    mesh,
                    skinned: None,
                    material,
                    blend: sub.blend,
                    aabb,
                });
            }
            let (height, radius) = extent(&parts);
            let pick = parts_box(&parts).unwrap_or_else(|| PickBox::upright(height, radius));
            let (ring, bbox_z) = (radius, height);
            Some(Built {
                kind: p.kind,
                parts,
                cards: Vec::new(),
                skeleton: ModelSkeleton::default(),
                ibp: None,
                anims: None,
                idle_aabb: None,
                emitters: Vec::new(),
                ribbons: Vec::new(),
                lights: Vec::new(),
                attachments: Vec::new(),
                npc: None,
                item_visual: 0,
                height,
                radius,
                pick,
                ring,
                bbox_z,
                dbc_scale: p.dbc_scale,
                display_scale: p.display_scale,
            })
        }
    }
}

/// The box around every part's box, if any part has one.
fn parts_box(parts: &[Part]) -> Option<PickBox> {
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for a in parts.iter().filter_map(|p| p.aabb) {
        lo = lo.min(Vec3::from(a.min()));
        hi = hi.max(Vec3::from(a.max()));
    }
    (lo.x <= hi.x).then(|| PickBox::new(lo, hi))
}

/// Height and footprint radius from the parts' boxes (Bevy space, so height is y).
fn extent(parts: &[Part]) -> (f32, f32) {
    let Some(b) = parts_box(parts) else {
        return (1.0, 0.5);
    };
    let size = b.half * 2.0;
    (size.y.max(0.5), (size.x.max(size.z) * 0.5).max(0.3))
}

/// A batch's texture: an item's object texture, a humanoid's character slots, then the batch's
/// own texture, else the creature's skin variation for a `Monster` slot.
fn submesh_texture(
    sub: &ModelSubmesh,
    p: &Pending,
    look: Option<&NpcLook>,
    server: &AssetServer,
) -> Option<Handle<Image>> {
    if sub.char_slot == Some(CharSkinSlot::Object) {
        if let Some(t) = &p.object_texture {
            return Some(server.load(skin_url(&p.dir, t)));
        }
    }
    if let (Some(slot), Some(look)) = (sub.char_slot, look) {
        match slot {
            CharSkinSlot::Body => return look.body.clone(),
            CharSkinSlot::Hair => return look.hair.clone(),
            CharSkinSlot::SkinExtra => return look.skin_extra.clone(),
            // A cape: only a body dressed for the preview wears one.
            CharSkinSlot::Object => return look.cape.clone(),
        }
    }
    match (&sub.texture, sub.skin_slot) {
        (Some(t), _) => Some(t.clone()),
        (None, Some(slot)) => p
            .skins
            .get(slot as usize)
            .and_then(|o| o.as_ref())
            .map(|name| server.load(skin_url(&p.dir, name))),
        (None, None) => None,
    }
}
