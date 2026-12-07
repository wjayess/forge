//! The world trace that decides what is in view, the client's (benilla's `target/hover.rs`
//! `OcclusionTrace`, the reference's `CWorld::Intersect` leg of the mouse pick): terrain and WMO
//! faces (the engine's `PickOccluder` colliders) and the opaque drawn batches of static doodads
//! (tree trunks, rocks, fences; never see-through leaves, never doodad collision hulls). Spawns
//! never occlude, as server-spawned units and gameobjects don't in game.
//!
//! The click pick ([`crate::world::spawns`]) drops a spawn the trace hits first; names
//! ([`crate::world::names`]) hide while the line to them is blocked.

use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;

use benilla_world::collision::{PickOccluder, WorldCollision};
use benilla_world::interact::DoodadOccluders;

#[derive(bevy::ecs::system::SystemParam)]
pub struct WorldTrace<'w, 's> {
    spatial: SpatialQuery<'w, 's>,
    occluders: Query<'w, 's, (), With<PickOccluder>>,
    doodads: DoodadOccluders<'w, 's>,
}

impl WorldTrace<'_, '_> {
    /// The distance along `ray` to the nearest thing that blocks the view, if any.
    pub fn nearest(&self, ray: Ray3d) -> Option<f32> {
        let world = self
            .spatial
            .cast_ray_predicate(
                ray.origin,
                ray.direction,
                f32::MAX,
                true,
                &WorldCollision::body_filter(),
                &|e| self.occluders.contains(e),
            )
            .map(|hit| hit.distance);
        match (world, self.doodads.nearest(ray)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// The distance along `ray` to the first terrain or building face (doodads ignored): where
    /// a dragged spawn lands.
    pub fn floor_hit(&self, ray: Ray3d) -> Option<f32> {
        self.spatial
            .cast_ray_predicate(
                ray.origin,
                ray.direction,
                f32::MAX,
                true,
                &WorldCollision::body_filter(),
                &|e| self.occluders.contains(e),
            )
            .map(|hit| hit.distance)
    }

    /// The top solid surface (terrain, or a building's roof or floor) under `at`'s column, from
    /// `above` yards over it: its height (Bevy y). Doodads are ignored, so the eye never lands in
    /// a treetop.
    pub fn ground_below(&self, at: Vec3, above: f32) -> Option<f32> {
        let origin = Vec3::new(at.x, at.y + above, at.z);
        self.spatial
            .cast_ray_predicate(
                origin,
                Dir3::NEG_Y,
                f32::MAX,
                true,
                &WorldCollision::body_filter(),
                &|e| self.occluders.contains(e),
            )
            .map(|hit| origin.y - hit.distance)
    }

    /// Whether the straight line from `from` to `to` is blocked, short of `slack` yards before
    /// `to` (so the ground a point stands on doesn't count).
    pub fn blocked(&self, from: Vec3, to: Vec3, slack: f32) -> bool {
        let Ok(dir) = Dir3::new(to - from) else {
            return false;
        };
        let length = from.distance(to);
        self.nearest(Ray3d::new(from, dir))
            .is_some_and(|d| d < length - slack)
    }
}
