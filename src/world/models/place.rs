//! One spawn's model instance: the body, its mount, what it holds and wears, item glows, and every
//! model's particles, ribbons, lights and glow cards, through benilla's engine pieces.
//!
//! The layout follows benilla's unit path: the instance root sits at the spawn's transform and
//! carries the body's rig (`RigPose`, `AnimationPlayer`, palette slot). A mount is a child of the
//! root at the mount's own display scale; the rider's rig is then framed on the mount's saddle
//! (attachment 0) anchor. Held items hang under the body's bone anchors at their attachment
//! offsets, as items rest at bind pose; glows hang at the item's own attachment points.

use std::sync::Arc;

use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::MeshTag;
use bevy::prelude::*;

use benilla_assets::coords::wow_to_bevy;
use benilla_world::billboard::BillboardCard;
use benilla_world::model_render::ModelPart;
use benilla_world::particles::{self, EmitClock, EmitterFrames, OwnerLoss};
use benilla_world::ribbons::{self, RibbonSeq};
use benilla_world::rig_anim::{GlobalSeqDrive, RigFrame, RigPose};
use benilla_world::rig_palette::{RigPalettes, RigPart, RigSkin};

use super::display::{Built, DisplayCache, DisplayKey, ItemKind, Resolve, Status};
use super::DisplayTables;
use crate::db::Spawn;
use crate::records::spawns::SpawnKind;

/// A spawn's model instance root.
#[derive(Component)]
pub struct SpawnModel;

/// What an instance spawned outside its own hierarchy (glow cards, particle clouds, ribbons),
/// despawned with it.
#[derive(Component, Default)]
pub struct Extras(pub Vec<Entity>);

/// `AnimationData.dbc` ids the instance poses in.
mod anim {
    /// Riding.
    pub const MOUNT: u16 = 91;
    /// The looping middles of the stand states: sitting, sleeping, kneeling.
    pub const SIT_GROUND: u16 = 97;
    pub const SLEEP: u16 = 100;
    pub const KNEEL: u16 = 115;
}

/// The model attachment ids things hang from.
mod attach {
    pub const SHIELD: u16 = 0;
    pub const HAND_RIGHT: u16 = 1;
    pub const HAND_LEFT: u16 = 2;
    pub const SHOULDER_RIGHT: u16 = 5;
    pub const SHOULDER_LEFT: u16 = 6;
    pub const HELM: u16 = 11;
    pub const BACK_RIGHT: u16 = 26;
    pub const BACK_LEFT: u16 = 27;
    pub const SHIELD_BACK: u16 = 28;
    pub const BACK_LOWER_MAIN: u16 = 30;
    pub const BACK_LOWER_OFF: u16 = 31;
    pub const HIP_MAIN: u16 = 32;
    pub const HIP_OFF: u16 = 33;
    /// A mount's saddle.
    pub const SEAT: u16 = 0;
    /// PlayerName: where the overhead name hangs.
    pub const OVERHEAD: u16 = 18;
    /// The rider's overhead point while mounted, when the model has one.
    pub const OVERHEAD_MOUNTED: u16 = 29;
}

/// What placing a spawn's instance measured, all in yards at its scale.
pub struct Placed {
    pub root: Entity,
    pub height: f32,
    pub radius: f32,
    /// The box a click takes it by ([`crate::world::spawns::PickBox`]): the body's, with its mount's.
    pub bounds: crate::world::spawns::PickBox,
    /// The selection ring's radius: the body's footprint, or the mount's under a rider.
    pub ring: f32,
    /// Where the overhead name hangs ([`crate::world::spawns::Overhead`]).
    pub overhead: crate::world::spawns::Overhead,
}

/// Inventory types that matter to where an item hangs.
const INVTYPE_SHIELD: u8 = 14;
const INVTYPE_RANGED: u8 = 15;

/// Where a held slot's item hangs, the client's rule: a melee item in hand with weapons drawn
/// (sheath state 1), else on the back or hip by its own sheath type; a ranged weapon only in the
/// ranged state (2), a bow in the left hand. `None` hides it.
fn held_attachment(slot: usize, inv_type: u8, item_sheath: u8, unit_sheath: u8) -> Option<u16> {
    use attach::*;
    let shield = inv_type == INVTYPE_SHIELD;
    match slot {
        2 => (unit_sheath == 2).then_some(if inv_type == INVTYPE_RANGED {
            HAND_LEFT
        } else {
            HAND_RIGHT
        }),
        0 | 1 if unit_sheath == 1 => Some(match (slot, shield) {
            (0, _) => HAND_RIGHT,
            (_, true) => SHIELD,
            (_, false) => HAND_LEFT,
        }),
        0 | 1 => match item_sheath {
            1 => Some(if slot == 0 { BACK_RIGHT } else { BACK_LEFT }),
            2 => Some(if slot == 0 {
                BACK_LOWER_MAIN
            } else {
                BACK_LOWER_OFF
            }),
            3 => Some(if slot == 0 { HIP_MAIN } else { HIP_OFF }),
            4 => Some(SHIELD_BACK),
            _ => None,
        },
        _ => None,
    }
}

/// What one spawn draws besides its body: (display key, attachment id on the body).
fn worn_and_held(s: &Spawn, body: &Built) -> Vec<(DisplayKey, u16)> {
    let mut out = Vec::new();
    if s.kind != SpawnKind::Creature {
        return out;
    }
    for (slot, item) in s.equip.iter().enumerate() {
        if item.display == 0 {
            continue;
        }
        let Some(at) = held_attachment(slot, item.inv_type, item.sheath, s.sheath_state) else {
            continue;
        };
        let kind = if item.inv_type == INVTYPE_SHIELD {
            ItemKind::Shield
        } else {
            ItemKind::Weapon
        };
        out.push((DisplayKey::Item(item.display, kind), at));
    }
    if let Some(npc) = &body.npc {
        if npc.equipment[0] != 0 {
            out.push((
                DisplayKey::Item(
                    npc.equipment[0],
                    ItemKind::Helm {
                        race: npc.race,
                        sex: npc.sex,
                    },
                ),
                attach::HELM,
            ));
        }
        if npc.equipment[1] != 0 {
            out.push((
                DisplayKey::Item(npc.equipment[1], ItemKind::ShoulderLeft),
                attach::SHOULDER_LEFT,
            ));
            out.push((
                DisplayKey::Item(npc.equipment[1], ItemKind::ShoulderRight),
                attach::SHOULDER_RIGHT,
            ));
        }
    }
    out
}

/// The guid the display editor's preview spawn carries: its `display_id` is then the preview's
/// generation ([`DisplayKey::Preview`]), not a display id.
pub const PREVIEW_GUID: u32 = u32::MAX;

/// The display a spawn's body draws with.
pub fn body_key(s: &Spawn) -> DisplayKey {
    if s.guid == PREVIEW_GUID {
        return DisplayKey::Preview(s.display_id);
    }
    match s.kind {
        SpawnKind::Creature => DisplayKey::Creature(s.display_id),
        SpawnKind::GameObject => DisplayKey::GameObject(s.display_id),
    }
}

/// The glow models an item display authors, by its attachment slot.
fn glow_keys(item: &Built, tables: &DisplayTables) -> Vec<(DisplayKey, u16)> {
    if item.item_visual <= 0 {
        return Vec::new();
    }
    let Some(paths) = tables
        .item_visuals
        .as_ref()
        .and_then(|v| v.effects(item.item_visual))
    else {
        return Vec::new();
    };
    paths
        .iter()
        .enumerate()
        .filter_map(|(slot, p)| {
            p.as_ref()
                .map(|p| (DisplayKey::Effect(p.clone()), slot as u16))
        })
        .collect()
}

pub enum Gather {
    /// Something is still loading.
    Wait,
    /// The body names no model: the spawn keeps its marker.
    NoModel,
    /// Everything the instance draws is resolved.
    Ready,
}

/// Request everything a spawn's instance draws and say whether it can be placed yet. Pieces that
/// turn out to have no model (an item without one) are simply left off.
pub fn gather(s: &Spawn, cache: &mut DisplayCache, ctx: &mut Resolve) -> Gather {
    let key = body_key(s);
    cache.request(&key, ctx);
    let body = match cache.status(&key) {
        Status::Loading => return Gather::Wait,
        Status::Empty => return Gather::NoModel,
        Status::Ready(b) => b.clone(),
    };
    let mut keys: Vec<DisplayKey> = worn_and_held(s, &body)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    if s.mount_display != 0 {
        keys.push(DisplayKey::Creature(s.mount_display));
    }
    let mut waiting = false;
    for k in &keys {
        cache.request(k, ctx);
        waiting |= matches!(cache.status(k), Status::Loading);
    }
    if waiting {
        return Gather::Wait;
    }
    // The items' glows, known once the items are.
    let mut glows = Vec::new();
    for k in &keys {
        if let Some(item) = cache.built(k) {
            glows.extend(glow_keys(item, ctx.tables).into_iter().map(|(k, _)| k));
        }
    }
    for k in &glows {
        cache.request(k, ctx);
        waiting |= matches!(cache.status(k), Status::Loading);
    }
    if waiting {
        Gather::Wait
    } else {
        Gather::Ready
    }
}

/// The spawn's world transform: position, facing (or a gameobject's full rotation) and the size
/// the server gives it.
pub fn spawn_transform(s: &Spawn, body: &Built) -> Transform {
    Transform {
        translation: wow_to_bevy(s.pos),
        rotation: spawn_rotation(s),
        scale: Vec3::splat(spawn_scale(s, body)),
    }
}

/// The spawn's rotation in Bevy space: a gameobject's quaternion, else its facing.
pub fn spawn_rotation(s: &Spawn) -> Quat {
    match s.rotation {
        // A gameobject's quaternion, WoW space → Bevy space: the axis maps like a vector,
        // (x, y, z) → (−y, z, −x), a proper rotation.
        Some([x, y, z, w]) if x * x + y * y + z * z + w * w > 0.5 => {
            Quat::from_xyzw(-y, z, -x, w).normalize()
        }
        // WoW facing is counter-clockwise about +z from +x; that's +y from −z in Bevy.
        _ => Quat::from_rotation_y(s.orientation),
    }
}

/// vmangos' sizes: a creature takes its template's `display_scale1`, else the DBC scale
/// (`Creature.cpp`), a gameobject its template's `size`.
fn spawn_scale(s: &Spawn, body: &Built) -> f32 {
    let v = match s.kind {
        _ if s.scale > 0.0 => s.scale,
        SpawnKind::Creature => body.dbc_scale,
        SpawnKind::GameObject => 1.0,
    };
    v.clamp(0.01, 100.0)
}

/// Which sequence a model plays.
#[derive(Clone, Copy)]
enum Anim {
    /// Its loader idle (Stand for creatures, the first sequence for props).
    Idle,
    /// A specific `AnimationData` id, looped; the idle if the model lacks it.
    Id(u16),
}

/// Spawn one model's drawable pieces under `holder`: parts, glow cards, particles, ribbons and
/// lights, rigged on `joints_root` and playing `anim` when it has a skeleton and sequences. Returns
/// the pose, not yet inserted, so the caller can hang more anchors on it; insert it on `holder`.
#[allow(clippy::too_many_arguments)]
fn place_model(
    commands: &mut Commands,
    palettes: &mut RigPalettes,
    built: &Built,
    holder: Entity,
    joints_root: Entity,
    world: Transform,
    anim: Option<Anim>,
    extras: &mut Vec<Entity>,
) -> Option<RigPose> {
    let mut pose = None;
    let mut slot = 0u16;
    let mut animated = false;
    if !built.skeleton.joints.is_empty() {
        let nbones = built.skeleton.joints.len();
        pose = Some(RigPose::new(joints_root, &built.skeleton));
        if let (Some(anims), Some(anim)) = (&built.anims, anim) {
            let mut player = AnimationPlayer::default();
            let clip = match anim {
                Anim::Id(id) => anims
                    .clips
                    .iter()
                    .find(|c| c.anim_id == id)
                    .map(|c| (c, true))
                    .or_else(|| anims.idle_clip().map(|c| (c, c.looping))),
                Anim::Idle => anims.idle_clip().map(|c| (c, c.looping)),
            };
            if let Some((clip, looping)) = clip {
                let active = player.play(clip.node);
                if looping {
                    active.repeat();
                }
            }
            commands.entity(holder).insert((
                player,
                AnimationGraphHandle(anims.graph.clone()),
                anims.clone(),
            ));
            if let Some(drive) = GlobalSeqDrive::new_rig(&anims.global_bones, nbones) {
                commands.entity(holder).insert(drive);
            }
            animated = true;
            // Skinned parts draw through a palette slot; slot 0 (palette full) draws bind pose.
            if built.parts.iter().any(|p| p.skinned.is_some()) {
                if let Some(ibp) = &built.ibp {
                    if let Some(skin) =
                        RigSkin::allocate_bones(palettes, nbones as u32, ibp.clone())
                    {
                        slot = skin.slot;
                        commands.entity(holder).insert(skin);
                    }
                }
            }
        }
    }

    for part in &built.parts {
        let skinned = slot != 0 && part.skinned.is_some();
        let mesh = match &part.skinned {
            Some(m) if skinned => m.clone(),
            _ => part.mesh.clone(),
        };
        let mut child = commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(part.material.clone()),
            Transform::default(),
            ChildOf(holder),
            ModelPart {
                kind: built.kind,
                blend: part.blend,
            },
            MeshTag(benilla_world::mesh_tag::spawn_tag(slot, 1.0)),
        ));
        if skinned {
            // A skinned part moves with its bones: cull on the idle's box (or the bind box),
            // never on Bevy's per-part test.
            child.insert((RigPart(holder), NoFrustumCulling));
            if let Some(aabb) = built.idle_aabb.or(part.aabb) {
                child.insert(aabb);
            }
        } else if let Some(aabb) = part.aabb {
            // The render meshes live in the render world only, so Bevy can't derive a box itself.
            child.insert(aabb);
        }
    }

    // Glow cards: world roots that follow their bone's anchor (or the model) and face the camera.
    for card in &built.cards {
        let follow = match pose
            .as_mut()
            .and_then(|p| p.anchor_for(commands, holder, card.info.bone))
        {
            Some(joint) => BillboardCard::following_joint(&card.info, joint),
            None => BillboardCard::following(&card.info, holder),
        };
        let mut e = commands.spawn((
            Mesh3d(card.mesh.clone()),
            MeshMaterial3d(card.material.clone()),
            Transform::default(),
            ModelPart {
                kind: built.kind,
                blend: card.blend,
            },
            MeshTag(benilla_world::mesh_tag::spawn_tag(slot, 1.0)),
            follow,
        ));
        if let Some(aabb) = card.aabb {
            e.insert(aabb);
        }
        extras.push(e.id());
    }

    // Particles ride their bone's anchor, rebased by the bone pivot, or the model itself.
    for em in &built.emitters {
        let owner = pose
            .as_mut()
            .and_then(|p| p.anchor_for(commands, holder, em.def.bone))
            .map_or((holder, [0.0; 3]), |j| (j, em.bone_pivot));
        if let Some(e) = particles::spawn_emitter(
            commands,
            em,
            world,
            EmitterFrames {
                owner: Some(owner),
                anchor: Some(holder),
                on_owner_loss: OwnerLoss::Free,
                ..default()
            },
            if animated {
                EmitClock::Host(holder)
            } else {
                EmitClock::Pinned
            },
        ) {
            extras.push(e);
        }
    }

    // Ribbon trails, on the same ride.
    for rb in &built.ribbons {
        let (owner, use_pivot) = pose
            .as_mut()
            .and_then(|p| p.anchor_for(commands, holder, rb.def.bone))
            .map_or((holder, false), |j| (j, true));
        if let Some(e) = ribbons::spawn_ribbon(
            commands,
            rb,
            owner,
            use_pivot,
            world.scale.max_element(),
            if animated {
                RibbonSeq::Host(holder)
            } else {
                RibbonSeq::Fixed(0)
            },
            None,
            None,
        ) {
            extras.push(e);
        }
    }

    // The model's point lights (a held torch, a brazier), on their bones.
    for l in &built.lights {
        if !l.def.casts() {
            continue;
        }
        let joint = u16::try_from(l.def.bone).ok().and_then(|b| {
            pose.as_mut()
                .and_then(|p| p.anchor_for(commands, holder, b))
        });
        let (parent, local) = match joint {
            Some(j) => (
                j,
                [
                    l.def.position[0] - l.bone_pivot[0],
                    l.def.position[1] - l.bone_pivot[1],
                    l.def.position[2] - l.bone_pivot[2],
                ],
            ),
            None => (holder, l.def.position),
        };
        commands.spawn((
            benilla_world::terrain_stream::point_light(
                l.def.diffuse_color,
                l.def.diffuse_intensity,
            ),
            Transform::from_translation(wow_to_bevy(local)),
            Visibility::default(),
            ChildOf(parent),
        ));
    }

    pose
}

/// Spawn a static attached model (an item or a glow) under `parent` at `offset`; returns its root.
fn place_attached(
    commands: &mut Commands,
    palettes: &mut RigPalettes,
    built: &Built,
    parent: Entity,
    offset: Vec3,
    world: Transform,
    extras: &mut Vec<Entity>,
) -> Entity {
    let root = commands
        .spawn((
            Transform::from_translation(offset),
            Visibility::default(),
            ChildOf(parent),
        ))
        .id();
    // Items rest at bind pose; glow models play their own loops.
    let pose = place_model(
        commands,
        palettes,
        built,
        root,
        root,
        world,
        Some(Anim::Idle),
        extras,
    );
    if let Some(pose) = pose {
        commands.entity(root).insert(pose);
    }
    root
}

/// Place a spawn's whole instance and measure it.
pub fn place(
    commands: &mut Commands,
    palettes: &mut RigPalettes,
    s: &Spawn,
    cache: &DisplayCache,
    tables: &DisplayTables,
) -> Placed {
    let body: Arc<Built> = cache
        .built(&body_key(s))
        .cloned()
        .expect("gather said the body is ready");
    let world = spawn_transform(s, &body);
    let root = commands
        .spawn((
            world,
            Visibility::default(),
            SpawnModel,
            Name::new(format!("model {} {}", s.guid, s.name)),
        ))
        .id();
    let mut extras = Vec::new();
    let mut height = body.height;
    let mut radius = body.radius;
    let mut bounds = body.pick;
    let mut ring = body.ring;

    // The mount, and the saddle the rider's rig is framed on.
    let mut rider_frame = root;
    let mount = (s.mount_display != 0)
        .then(|| cache.built(&DisplayKey::Creature(s.mount_display)))
        .flatten();
    if let Some(m) = mount {
        let ms = m.display_scale.max(0.01);
        let holder = commands
            .spawn((
                Transform::from_scale(Vec3::splat(ms)),
                Visibility::default(),
                ChildOf(root),
            ))
            .id();
        let mut pose = place_model(
            commands,
            palettes,
            m,
            holder,
            holder,
            world,
            Some(Anim::Idle),
            &mut extras,
        );
        if let (Some(p), Some(seat)) = (pose.as_mut(), m.attachment(attach::SEAT)) {
            if let Some(joint) = p.anchor_for(commands, holder, seat.bone) {
                let frame = commands
                    .spawn((
                        Transform::from_translation(seat.offset).with_scale(Vec3::splat(1.0 / ms)),
                        Visibility::default(),
                        RigFrame(root),
                    ))
                    .id();
                commands.entity(joint).add_child(frame);
                rider_frame = frame;
            }
        }
        if let Some(p) = pose {
            commands.entity(holder).insert(p);
        }
        height = m.height * ms + body.height * 0.6;
        radius = radius.max(m.radius * ms);
        // The rider sits about where the mount's back is.
        let mount_box = m.pick.scaled(ms);
        let back = mount_box.center.y + mount_box.half.y * 0.4;
        bounds = mount_box.with(body.pick.raised(back));
        // The client sizes a rider's ring from the mount's footprint at the mount's scale.
        ring = m.ring * ms;
    }

    // The body, in its pose: riding, sitting, sleeping, kneeling or standing.
    let anim = if mount.is_some() {
        Anim::Id(anim::MOUNT)
    } else {
        match s.stand_state {
            1 => Anim::Id(anim::SIT_GROUND),
            3 => Anim::Id(anim::SLEEP),
            8 => Anim::Id(anim::KNEEL),
            _ => Anim::Idle,
        }
    };
    let mut pose = place_model(
        commands,
        palettes,
        &body,
        root,
        rider_frame,
        world,
        Some(anim),
        &mut extras,
    );

    // What it holds and wears, each at its attachment point on the body, and the items' glows.
    for (key, at) in worn_and_held(s, &body) {
        let Some(item) = cache.built(&key) else {
            continue;
        };
        let Some(point) = body.attachment(at) else {
            continue;
        };
        let parent = pose
            .as_mut()
            .and_then(|p| p.anchor_for(commands, root, point.bone))
            .unwrap_or(root);
        let item_root = place_attached(
            commands,
            palettes,
            item,
            parent,
            point.offset,
            world,
            &mut extras,
        );
        for (gkey, gslot) in glow_keys(item, tables) {
            let Some(glow) = cache.built(&gkey) else {
                continue;
            };
            let offset = item.attachment(gslot).map_or(Vec3::ZERO, |a| a.offset);
            place_attached(
                commands,
                palettes,
                glow,
                item_root,
                offset,
                world,
                &mut extras,
            );
        }
    }

    // The pose lands last, with every anchor the build hung on it.
    if let Some(p) = pose {
        commands.entity(root).insert(p);
    }
    commands.entity(root).insert(Extras(extras));
    let scale = world.scale.x;
    // The name hangs at the body's posed PlayerName point (the mounted one on a rider, when it
    // has one), else above the box.
    let mounted = mount.is_some();
    let point = mounted
        .then(|| body.attachment(attach::OVERHEAD_MOUNTED))
        .flatten()
        .or_else(|| body.attachment(attach::OVERHEAD));
    let overhead = crate::world::spawns::Overhead {
        point: point.map(|a| (a.bone, a.offset)),
        fallback: body.bbox_z * scale * 1.25,
    };
    Placed {
        root,
        height: height * scale,
        radius: radius * scale,
        bounds: bounds.scaled(scale),
        ring: ring * scale,
        overhead,
    }
}
