//! Moving and turning the selected spawn in the 3D view.
//!
//! Only in Spawn edit mode ([`crate::mode`]); other modes change no spawn. Nothing ever moves by
//! dragging (Jacob's rule: every edit is deliberate); a move starts with G, a turn with R.
//!
//! - **Move:** G grabs the selected spawn. It stands under the cursor (wherever it was when the
//!   move began) on terrain and building floors (doodads are ignored) and keeps its height over
//!   the ground; hold Alt and move the mouse up or down to change that height. A click or Enter
//!   drops it; Esc or a right-click puts it back.
//! - **Turn:** R, then it faces the point on the ground under the cursor (as a move follows
//!   it); Shift turns in 15° steps. A click or Enter
//!   applies; Esc or a right-click puts it back. A gameobject's rotation quaternion turns with its facing, so a
//!   tilted object keeps its tilt.
//! - **Snap to ground:** B (or World › Snap to ground) drops it onto the first terrain or building
//!   floor below a point 3 yd over its feet (so a slightly buried spawn comes up). Its waypoints
//!   stay. B during a move or a placement puts it back on the ground under the cursor (its
//!   height over the floor goes to 0) and it keeps following; during a turn it drops where it
//!   stands, saved with the turn.
//!
//! A right-click is a press and release of the right button with under [`RIGHT_CLICK`] px of
//! mouse travel; a right-drag still turns the camera and the spawn keeps following the cursor.
//!
//! Each drop is one history entry ("Move creature …" / "Turn …"), written through
//! [`crate::edits::move_spawn`]; a creature's waypoints move and turn with it while Settings'
//! "Waypoints follow moved spawns" is ticked (`[edit] waypoints_follow`). While the tool is busy
//! the spawn is drawn where it would go (the store's copy is changed live and put back on Esc);
//! the database's answer then sets it for good.
//!
//! The facing line is drawn in the world (gizmo lines, seen through whatever stands in front);
//! the hint with the keys is the page's (`ui/src/shell/tool.tsx`, topic `tool`). Neither is
//! part of the game's own look.

use std::f32::consts::PI;

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use benilla_assets::coords::{bevy_to_wow, wow_to_bevy};
use benilla_world::view::WorldCamera;

use crate::camera::{Looking, UiCapture};
use crate::config::ForgeConfig;
use crate::db::{Db, Spawn, SpawnKind};
use crate::edits::{wrap_facing, Placement};
use crate::occlusion::WorldTrace;
use crate::spawns::{PoseTargets, Select, SpawnStore};

pub struct SpawnEditPlugin;

impl Plugin for SpawnEditPlugin {
    fn build(&self, app: &mut App) {
        // `input` runs in the spawn systems' chain, before the picker ([`crate::spawns`]).
        app.init_resource::<SpawnEdit>()
            .add_systems(Startup, line_style)
            .add_systems(Update, facing_line.after(crate::spawns::SpawnsSet));
    }
}

/// The move/turn tool's state.
#[derive(Resource)]
pub struct SpawnEdit {
    mode: Mode,
    /// This frame's click or Esc went to the tool, so the picker leaves it alone.
    consumed: bool,
    /// A tool the card's buttons asked for, started next frame.
    requested: Option<Tool>,
    /// A template the picker asked to place, started next frame.
    place_request: Option<(SpawnKind, u32)>,
    /// The right button is down: how far (px) the mouse has moved since it went down.
    right_travel: Option<f32>,
    /// A spawn just added (kind, entry, where): selected once the database sends it.
    awaiting: Option<(SpawnKind, u32, [f32; 3])>,
    /// Put back whatever the tool has and stop, next frame (an editor window opened).
    stop_request: bool,
}

impl Default for SpawnEdit {
    fn default() -> Self {
        Self {
            mode: Mode::Idle,
            consumed: false,
            requested: None,
            place_request: None,
            right_travel: None,
            awaiting: None,
            stop_request: false,
        }
    }
}

impl SpawnEdit {
    /// Whether the tool has the mouse and Esc this frame.
    pub fn owns_input(&self) -> bool {
        self.consumed || !matches!(self.mode, Mode::Idle)
    }

    pub fn busy(&self) -> bool {
        matches!(self.mode, Mode::Grab(_) | Mode::Turn(_) | Mode::Place(_))
    }

    /// Start placing a new spawn of this template (from the Add spawn picker).
    pub fn place(&mut self, kind: SpawnKind, entry: u32) {
        self.place_request = Some((kind, entry));
    }

    /// Put back a spawn being moved or turned, or a draft being placed, and stop (as Esc does).
    pub fn stop(&mut self) {
        if !matches!(self.mode, Mode::Idle) || self.place_request.is_some() || self.requested.is_some()
        {
            self.stop_request = true;
        }
    }

    /// Select this spawn once it's in the store (after a jump to it).
    pub fn select_when_here(&mut self, kind: SpawnKind, entry: u32, pos: [f32; 3]) {
        self.awaiting = Some((kind, entry, pos));
    }


    /// Start moving or turning the selection (from the card).
    pub fn request(&mut self, tool: Tool) {
        self.requested = Some(tool);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Grab,
    Turn,
    /// Not a mode: drops the spawn onto the floor under it at once.
    Snap,
}

enum Mode {
    Idle,
    Grab(Grab),
    Turn(Turn),
    /// A new spawn follows the cursor until a click adds it.
    Place(Place),
}

/// Placing a new spawn: its draft (guid 0 in the store, never written) follows the cursor.
struct Place {
    kind: SpawnKind,
    entry: u32,
    /// The draft is in the store.
    ready: bool,
    /// The floor under the cursor (Bevy y), and the yards over it (Alt).
    floor: Option<f32>,
    lift: f32,
}

/// The spawn the tool has, and where it was.
#[derive(Clone, Copy)]
struct Held {
    kind: SpawnKind,
    guid: u32,
    from: Placement,
}

struct Grab {
    held: Held,
    /// The floor under the feet (Bevy y), and the yards over it.
    floor: f32,
    lift: f32,
}

struct Turn {
    held: Held,
    /// B dropped it to the ground: the new height (WoW z), saved with the turn.
    ground_z: Option<f32>,
    /// Where it faces now (WoW radians): toward the cursor's spot on the ground, kept while
    /// the cursor is on the spawn itself or off the ground.
    facing: f32,
}

/// The cursor this near the spawn's feet (yd) doesn't turn it: the angle would jump about.
const TURN_DEAD: f32 = 0.25;
/// Shift's step while turning.
const SNAP: f32 = PI / 12.0;
/// The most the mouse may move (px) between right press and release for a right-click (more is
/// a camera turn).
const RIGHT_CLICK: f32 = 4.0;

fn placement(s: &Spawn) -> Placement {
    Placement {
        pos: s.pos,
        orientation: s.orientation,
        rotation: s.rotation,
    }
}

fn kind_word(kind: SpawnKind) -> &'static str {
    match kind {
        SpawnKind::Creature => "creature",
        SpawnKind::GameObject => "gameobject",
    }
}

/// A gameobject's rotation turned by `delta` radians about the vertical (WoW +z), keeping any
/// tilt; an unset (all-zero) rotation stays unset, as the server then uses the facing.
pub fn turned_rotation(rotation: Option<[f32; 4]>, delta: f32) -> Option<[f32; 4]> {
    let [x, y, z, w] = rotation?;
    if x * x + y * y + z * z + w * w < 0.5 {
        return rotation;
    }
    let q = (Quat::from_rotation_z(delta) * Quat::from_xyzw(x, y, z, w)).normalize();
    Some([q.x, q.y, q.z, q.w])
}

/// The facing (WoW radians, 0 = north, growing counter-clockwise seen from above) that looks
/// from `from` toward `to`; `None` when `to` is on top of it.
fn facing_toward(from: [f32; 3], to: [f32; 3]) -> Option<f32> {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    (dx.hypot(dy) > TURN_DEAD).then(|| wrap_facing(dy.atan2(dx)))
}

/// The spawn at its tool placement: `from` turned to `facing`.
fn turned(from: &Placement, facing: f32) -> Placement {
    Placement {
        pos: from.pos,
        orientation: wrap_facing(facing),
        rotation: turned_rotation(from.rotation, facing - from.orientation),
    }
}

/// What the move writes for a placement: a gameobject's rotation only when it has one.
fn to_write(p: Placement) -> Placement {
    Placement {
        rotation: p
            .rotation
            .filter(|[x, y, z, w]| x * x + y * y + z * z + w * w > 0.5),
        ..p
    }
}

/// How far over the feet snapping starts looking down for a floor (yd).
const SNAP_ABOVE: f32 = 3.0;

/// Drop the spawn onto the floor under it: one history entry, waypoints left alone.
fn snap(db: &mut Db, store: &mut SpawnStore, i: usize, trace: &WorldTrace, xf: &mut Query<&mut Transform, PoseTargets>) {
    let s = &store.spawns[i];
    let feet = wow_to_bevy(s.pos);
    let Some(floor) = trace.ground_below(feet, SNAP_ABOVE) else {
        db.notices
            .push(format!("No ground found under {} (is its area loaded?).", s.name));
        return;
    };
    if (floor - feet.y).abs() < 0.01 {
        db.notices.push(format!("{} is already on the ground.", s.name));
        return;
    }
    let from = placement(s);
    let to = Placement {
        pos: bevy_to_wow(Vec3::new(feet.x, floor, feet.z)),
        ..from
    };
    let label = format!("Snap {} {} (guid {}) to ground", kind_word(s.kind), s.name, s.guid);
    db.move_spawn(s.kind, s.guid, to_write(to), false, label);
    show_at(store, i, &to, xf);
}

/// Send a placement to the sandbox, labelled by what changed.
fn commit(db: &Db, follow: bool, s: &Spawn, from: &Placement, to: Placement) {
    let moved = (0..3).any(|i| (from.pos[i] - to.pos[i]).abs() > 1e-3);
    let turned = (wrap_facing(from.orientation) - wrap_facing(to.orientation)).abs() > 1e-4;
    if !moved && !turned {
        return;
    }
    let verb = if moved { "Move" } else { "Turn" };
    let label = format!("{verb} {} {} (guid {})", kind_word(s.kind), s.name, s.guid);
    db.move_spawn(
        s.kind,
        s.guid,
        to_write(to),
        follow && s.kind == SpawnKind::Creature,
        label,
    );
}

/// Set the store's copy of a spawn (what the view draws) to a placement.
fn show_at(store: &mut SpawnStore, i: usize, p: &Placement, xf: &mut Query<&mut Transform, PoseTargets>) {
    store.relocate(i, p.pos);
    let s = &mut store.spawns[i];
    s.orientation = p.orientation;
    if s.kind == SpawnKind::GameObject {
        s.rotation = p.rotation;
    }
    store.pose(i, xf);
}

/// Keys and mouse for the tool; runs before the picker.
#[allow(clippy::too_many_arguments)]
pub fn input(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    capture: Res<UiCapture>,
    looking: Res<Looking>,
    cfg: Res<ForgeConfig>,
    mut db: ResMut<Db>,
    mut edit: ResMut<SpawnEdit>,
    mut store: ResMut<SpawnStore>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cams: Query<(&Camera, &GlobalTransform), With<WorldCamera>>,
    trace: WorldTrace,
    mut xf: Query<&mut Transform, PoseTargets>,
    mut commands: Commands,
    mut select: MessageWriter<Select>,
    world_mode: Res<crate::mode::WorldMode>,
) {
    let edit = &mut *edit;
    let store = &mut *store;
    edit.consumed = false;
    // Other modes change no spawn: whatever the tool had goes back, and no key starts it.
    if *world_mode != crate::mode::WorldMode::SpawnEdit {
        if matches!(edit.mode, Mode::Idle) && edit.place_request.is_none() {
            edit.requested = None;
            return;
        }
        edit.stop_request = true;
    }
    let follow = cfg.config.edit.waypoints_follow;
    if std::mem::take(&mut edit.stop_request) {
        edit.place_request = None;
        edit.requested = None;
        let held = match &edit.mode {
            Mode::Grab(g) => Some(g.held),
            Mode::Turn(t) => Some(t.held),
            _ => None,
        };
        if let Some(i) = held.and_then(|h| store.index_of(h.kind, h.guid)) {
            show_at(store, i, &held.unwrap().from, &mut xf);
        }
        if matches!(edit.mode, Mode::Place(_)) {
            drop_drafts(store, &mut commands);
        }
        edit.mode = Mode::Idle;
        return;
    }
    let cursor = windows.single().ok().and_then(|w| w.cursor_position());
    let ray = cursor.and_then(|c| {
        let (camera, cam_xf) = cams.single().ok()?;
        camera.viewport_to_world(cam_xf, c).ok()
    });
    let cam_pos = cams.single().map(|(_, t)| t.translation()).unwrap_or_default();
    let keys_free = !capture.keyboard;
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    // A right-click (not a camera drag) puts back what the tool has, as Esc does.
    if buttons.just_pressed(MouseButton::Right) && !capture.pointer {
        edit.right_travel = Some(0.0);
    } else if let Some(t) = edit.right_travel.as_mut() {
        *t += motion.delta.length();
    }
    let right_click = buttons.just_released(MouseButton::Right)
        && edit.right_travel.take().is_some_and(|t| t < RIGHT_CLICK);
    let cancel = (keys_free && keys.just_pressed(KeyCode::Escape)) || right_click;
    // B while a tool is busy: down to the ground, and carry on.
    let ground = keys_free && keys.just_pressed(KeyCode::KeyB);

    // A spawn just added: select it once it's here.
    if let Some((kind, entry, at)) = edit.awaiting {
        let found = store.spawns.iter().position(|s| {
            s.kind == kind
                && s.entry == entry
                && s.guid != 0
                && (0..3).all(|k| (s.pos[k] - at[k]).abs() < 0.05)
        });
        if let Some(i) = found {
            select.write(Select(Some(i)));
            edit.awaiting = None;
        }
    }

    // The picker asked for a new placement: whatever the tool had goes back, a draft is asked
    // for.
    if let Some((kind, entry)) = edit.place_request.take() {
        if !db.sandbox_ready() {
            db.notices
                .push("The sandbox isn't ready (Settings › Sandbox): no spawns can be added.".into());
        } else {
            let held = match &edit.mode {
                Mode::Grab(g) => Some(g.held),
                Mode::Turn(t) => Some(t.held),
                _ => None,
            };
            if let Some(h) = held {
                if let Some(i) = store.index_of(h.kind, h.guid) {
                    show_at(store, i, &h.from, &mut xf);
                }
            }
            drop_drafts(store, &mut commands);
            db.draft(kind, entry);
            edit.mode = Mode::Place(Place {
                kind,
                entry,
                ready: false,
                floor: None,
                lift: 0.0,
            });
            return;
        }
    }

    if let Mode::Place(p) = &mut edit.mode {
        let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        let next = place_step(
            p,
            PlaceInput {
                ray: ray.filter(|_| !looking.0),
                cam_pos,
                dy: motion.delta.y,
                alt: alt && keys_free,
                click: buttons.just_pressed(MouseButton::Left) && !capture.pointer && !looking.0,
                escape: cancel,
                ground,
                shift,
            },
            &mut db,
            store,
            &trace,
            &mut commands,
            &mut xf,
        );
        match next {
            PlaceNext::Keep => {}
            PlaceNext::Consumed => edit.consumed = true,
            PlaceNext::Stop { added } => {
                drop_drafts(store, &mut commands);
                edit.awaiting = added.or(edit.awaiting);
                edit.mode = Mode::Idle;
                edit.consumed = true;
            }
        }
        return;
    }

    // The spawn the tool has, found again by guid (indices move when spawns come and go).
    let held = match &edit.mode {
        Mode::Idle | Mode::Place(_) => None,
        Mode::Grab(g) => Some(g.held),
        Mode::Turn(t) => Some(t.held),
    };
    let held_index = held.and_then(|h| store.index_of(h.kind, h.guid));
    if let Some(h) = held {
        // Gone, or no longer the selection: the tool lets go, putting it back.
        let selected = store.selected_spawn().map(|s| (s.kind, s.guid));
        if held_index.is_none() || selected != Some((h.kind, h.guid)) {
            if let (Some(i), true) = (held_index, edit.busy()) {
                show_at(store, i, &h.from, &mut xf);
            }
            edit.mode = Mode::Idle;
            return;
        }
    }

    match &mut edit.mode {
        Mode::Idle => {
            let Some(i) = store.selected else {
                edit.requested = None;
                return;
            };
            let s = &store.spawns[i];
            let held = Held {
                kind: s.kind,
                guid: s.guid,
                from: placement(s),
            };
            let mut tool = edit.requested.take();
            if keys_free && !looking.0 {
                if keys.just_pressed(KeyCode::KeyG) {
                    tool = Some(Tool::Grab);
                } else if keys.just_pressed(KeyCode::KeyR) {
                    tool = Some(Tool::Turn);
                } else if keys.just_pressed(KeyCode::KeyB) {
                    tool = Some(Tool::Snap);
                }
            }
            if tool.is_some() && !db.sandbox_ready() {
                db.notices
                    .push("The sandbox isn't ready (Settings › Sandbox): spawns can't be moved.".into());
                return;
            }
            match tool {
                Some(Tool::Grab) => edit.mode = Mode::Grab(begin_grab(store, i, held, &trace)),
                Some(Tool::Turn) => {
                    edit.mode = Mode::Turn(Turn {
                        held,
                        facing: held.from.orientation,
                        ground_z: None,
                    })
                }
                Some(Tool::Snap) => snap(&mut db, store, i, &trace, &mut xf),
                None => {}
            }
        }
        Mode::Grab(g) => {
            let i = held_index.expect("checked above");
            if cancel {
                show_at(store, i, &g.held.from, &mut xf);
                edit.mode = Mode::Idle;
                edit.consumed = true;
                return;
            }
            let drop = (buttons.just_pressed(MouseButton::Left) && !capture.pointer)
                || (keys_free && keys.just_pressed(KeyCode::Enter));
            let feet = wow_to_bevy(store.spawns[i].pos);
            let alt = alt && keys_free;
            if ground {
                g.lift = 0.0;
            }
            if alt {
                // Height: up the screen raises it, faster when far away.
                let rate = 0.004 * cam_pos.distance(feet).max(5.0);
                g.lift -= motion.delta.y * rate;
            } else if let Some(ray) = ray.filter(|_| !looking.0) {
                if let Some(hit) = trace.floor_hit(ray).map(|d| ray.get_point(d)) {
                    // The spawn stands under the cursor (after Alt too).
                    let (x, z) = (hit.x, hit.z);
                    g.floor = trace
                        .ground_below(Vec3::new(x, hit.y, z), 3.0)
                        .unwrap_or(hit.y);
                    store.relocate(i, bevy_to_wow(Vec3::new(x, g.floor + g.lift, z)));
                }
            }
            if alt || ground {
                // The floor stays the one found while following; only the height changes.
                let [x, y, _] = store.spawns[i].pos;
                store.relocate(i, [x, y, g.floor + g.lift]);
            }
            store.pose(i, &mut xf);
            if drop {
                let from = g.held.from;
                let to = placement(&store.spawns[i]);
                commit(&db, follow, &store.spawns[i], &from, to);
                edit.mode = Mode::Idle;
                edit.consumed = true;
            }
        }
        Mode::Place(_) => {}
        Mode::Turn(t) => {
            let i = held_index.expect("checked above");
            if cancel {
                show_at(store, i, &t.held.from, &mut xf);
                edit.mode = Mode::Idle;
                edit.consumed = true;
                return;
            }
            // It looks at the cursor's spot on the ground (a floor under the cursor, else the
            // level its feet are on).
            if let Some(ray) = ray.filter(|_| !looking.0) {
                let feet = wow_to_bevy(t.held.from.pos);
                let level = || {
                    let down = -ray.direction.y;
                    (down > 1e-3).then(|| ray.get_point((ray.origin.y - feet.y) / down)).filter(|p| p.distance(feet) < 500.0)
                };
                if let Some(at) = trace.floor_hit(ray).map(|d| ray.get_point(d)).or_else(level) {
                    if let Some(facing) = facing_toward(t.held.from.pos, bevy_to_wow(at)) {
                        t.facing = facing;
                    }
                }
            }
            if ground {
                let feet = wow_to_bevy(t.held.from.pos);
                match trace.ground_below(feet, SNAP_ABOVE) {
                    Some(floor) => t.ground_z = Some(bevy_to_wow(Vec3::new(feet.x, floor, feet.z))[2]),
                    None => db.notices.push(format!(
                        "No ground found under {} (is its area loaded?).",
                        store.spawns[i].name
                    )),
                }
            }
            let mut facing = t.facing;
            if shift {
                facing = (facing / SNAP).round() * SNAP;
            }
            let mut to = turned(&t.held.from, facing);
            if let Some(z) = t.ground_z {
                to.pos[2] = z;
            }
            show_at(store, i, &to, &mut xf);
            let apply = (buttons.just_pressed(MouseButton::Left) && !capture.pointer)
                || (keys_free && keys.just_pressed(KeyCode::Enter));
            if apply {
                let from = t.held.from;
                commit(&db, follow, &store.spawns[i], &from, to);
                edit.mode = Mode::Idle;
                edit.consumed = true;
            }
        }
    }
}

/// What placing reads this frame.
struct PlaceInput {
    ray: Option<Ray3d>,
    cam_pos: Vec3,
    dy: f32,
    alt: bool,
    click: bool,
    escape: bool,
    ground: bool,
    shift: bool,
}

enum PlaceNext {
    Keep,
    /// A spawn was added and placing goes on (Shift).
    Consumed,
    /// Placing ends; `added` is the spawn just added, to select when it arrives.
    Stop {
        added: Option<(SpawnKind, u32, [f32; 3])>,
    },
}

/// Remove every draft (guid 0) from the store.
fn drop_drafts(store: &mut SpawnStore, commands: &mut Commands) {
    let gone = [(SpawnKind::Creature, 0), (SpawnKind::GameObject, 0)]
        .into_iter()
        .collect();
    store.remove(commands, &gone);
}

/// One frame of placing: take the draft when it comes, follow the cursor, add on a click.
fn place_step(
    p: &mut Place,
    input: PlaceInput,
    db: &mut Db,
    store: &mut SpawnStore,
    trace: &WorldTrace,
    commands: &mut Commands,
    xf: &mut Query<&mut Transform, PoseTargets>,
) -> PlaceNext {
    if input.escape {
        return PlaceNext::Stop { added: None };
    }
    let Some(map) = store.map else {
        return PlaceNext::Stop { added: None };
    };
    if !p.ready {
        match db.draft.take() {
            Some(Ok(mut d)) if d.kind == p.kind && d.entry == p.entry => {
                d.map = map;
                // Out of sight until the cursor finds a floor.
                d.pos = bevy_to_wow(input.cam_pos - Vec3::Y * 10_000.0);
                store.upsert(commands, vec![d], xf);
                p.ready = true;
            }
            Some(Err(e)) => {
                db.notices.push(format!("Add spawn: {e}"));
                return PlaceNext::Stop { added: None };
            }
            // An answer to an earlier pick, or none yet.
            _ => return PlaceNext::Keep,
        }
    }
    // The draft left with the map's spawns (a map change or a reload).
    let Some(i) = store.index_of(p.kind, 0) else {
        return PlaceNext::Stop { added: None };
    };
    let mut at = wow_to_bevy(store.spawns[i].pos);
    if input.ground {
        p.lift = 0.0;
        if let Some(floor) = p.floor {
            at.y = floor;
        }
    }
    if input.alt {
        if let Some(floor) = p.floor {
            let rate = 0.004 * input.cam_pos.distance(at).max(5.0);
            p.lift -= input.dy * rate;
            at.y = floor + p.lift;
        }
    } else if let Some(hit) = input
        .ray
        .and_then(|r| trace.floor_hit(r).map(|d| r.get_point(d)))
    {
        p.floor = Some(hit.y);
        at = Vec3::new(hit.x, hit.y + p.lift, hit.z);
    }
    // It faces the camera.
    let [x, y, _] = bevy_to_wow(at);
    let [cx, cy, _] = bevy_to_wow(input.cam_pos);
    let facing = wrap_facing((cy - y).atan2(cx - x));
    store.relocate(i, bevy_to_wow(at));
    store.spawns[i].orientation = facing;
    store.pose(i, xf);
    if input.click && p.floor.is_some() {
        let s = &store.spawns[i];
        let at = Placement {
            pos: s.pos,
            orientation: s.orientation,
            rotation: None,
        };
        db.add_spawn(p.kind, p.entry, map, at);
        if input.shift {
            return PlaceNext::Consumed;
        }
        return PlaceNext::Stop {
            added: Some((p.kind, p.entry, at.pos)),
        };
    }
    PlaceNext::Keep
}

fn begin_grab(
    store: &SpawnStore,
    i: usize,
    held: Held,
    trace: &WorldTrace,
) -> Grab {
    let feet = wow_to_bevy(store.spawns[i].pos);
    let floor = trace.ground_below(feet, 2.0).unwrap_or(feet.y);
    Grab {
        held,
        floor,
        lift: feet.y - floor,
    }
}

/// The spawn the tool has in hand, and the keys that work on it now.
fn in_hand(mode: &Mode) -> Option<(SpawnKind, u32, &'static str)> {
    Some(match mode {
        Mode::Place(p) => (
            p.kind,
            0,
            "Click to add · Shift+click: add and keep going · Alt + mouse: height · B: ground · Esc or right-click: stop",
        ),
        Mode::Grab(g) => (
            g.held.kind,
            g.held.guid,
            "Click or Enter to drop · Alt + mouse: height · B: ground · Esc or right-click: put back",
        ),
        Mode::Turn(t) => (
            t.held.kind,
            t.held.guid,
            "It faces the cursor · Shift: 15° steps · B: ground · Click or Enter to apply · Esc or right-click: put back",
        ),
        Mode::Idle => return None,
    })
}

impl SpawnEdit {
    /// While the tool is busy: where the spawn in hand is (or faces) and the keys that work
    /// now, for the page's hint.
    pub fn hint(&self, store: &SpawnStore) -> Option<(String, &'static str)> {
        let (kind, guid, keys) = in_hand(&self.mode)?;
        let s = store.index_of(kind, guid).and_then(|i| store.spawns.get(i))?;
        let [x, y, z] = s.pos;
        let readout = match self.mode {
            Mode::Turn(_) => format!("facing {:.3} ({:.1}°)", s.orientation, s.orientation.to_degrees()),
            _ => format!("{x:.2} {y:.2} {z:.2}"),
        };
        Some((readout, keys))
    }
}

const FACING_COLOUR: Color = Color::srgb(1.0, 0.82, 0.31);

/// The facing line, while the tool is busy: drawn in the world, from the feet of the spawn
/// in hand to a little past its ring, with a ring at its feet and a dot at the tip.
fn facing_line(edit: Res<SpawnEdit>, store: Res<SpawnStore>, mut gizmos: Gizmos) {
    let Some((kind, guid, _)) = in_hand(&edit.mode) else { return };
    let Some(i) = store.index_of(kind, guid) else { return };
    let Some(s) = store.spawns.get(i) else { return };
    let feet = wow_to_bevy(s.pos) + Vec3::Y * 0.05;
    // WoW facing o points along (cos o, sin o) in WoW x, y: (−sin o, 0, −cos o) in Bevy.
    let length = store.rings.get(i).copied().unwrap_or(1.0) + 1.5;
    let tip = feet + Vec3::new(-s.orientation.sin(), 0.0, -s.orientation.cos()) * length;
    let flat = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    gizmos.line(feet, tip, FACING_COLOUR);
    gizmos.circle(Isometry3d::new(feet, flat), 0.18, FACING_COLOUR);
    gizmos.sphere(Isometry3d::from_translation(tip), 0.09, FACING_COLOUR);
}

/// The facing line shows through what stands in front of it (it is a tool's mark, not part
/// of the world), a little thicker than a hairline.
fn line_style(mut store: ResMut<GizmoConfigStore>) {
    let (config, _) = store.config_mut::<DefaultGizmoConfigGroup>();
    config.depth_bias = -1.0;
    config.line.width = 3.0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn yaw(a: f32) -> [f32; 4] {
        [0.0, 0.0, (a / 2.0).sin(), (a / 2.0).cos()]
    }

    fn close(a: [f32; 4], b: [f32; 4]) -> bool {
        // q and −q are the same rotation.
        let d = a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        let e = a.iter().zip(b).map(|(x, y)| (x + y).abs()).fold(0.0, f32::max);
        d < 1e-5 || e < 1e-5
    }

    #[test]
    fn a_turn_faces_the_point_under_the_cursor() {
        let at = [10.0, 20.0, 5.0];
        // North is +x (facing 0), west is +y (a quarter turn counter-clockwise).
        assert!(facing_toward(at, [15.0, 20.0, 0.0]).unwrap().abs() < 1e-5);
        assert!((facing_toward(at, [10.0, 25.0, 9.0]).unwrap() - PI / 2.0).abs() < 1e-5);
        assert!((facing_toward(at, [5.0, 20.0, 5.0]).unwrap() - PI).abs() < 1e-5);
        // East, as a facing between 0 and 2π.
        assert!((facing_toward(at, [10.0, 15.0, 5.0]).unwrap() - 1.5 * PI).abs() < 1e-5);
        // On top of it: no jump.
        assert!(facing_toward(at, [10.1, 20.1, 5.0]).is_none());
    }

    #[test]
    fn a_turn_composes_the_yaw_and_keeps_the_tilt() {
        let r = turned_rotation(Some(yaw(0.5)), 1.0).unwrap();
        assert!(close(r, yaw(1.5)), "{r:?}");
        // A tilt about x stays, under the new yaw.
        let tilt = Quat::from_rotation_x(0.3);
        let q = Some([tilt.x, tilt.y, tilt.z, tilt.w]);
        let r = turned_rotation(q, 1.0).unwrap();
        let want = Quat::from_rotation_z(1.0) * tilt;
        assert!(close(r, [want.x, want.y, want.z, want.w]));
        // Unset rotations stay unset.
        assert_eq!(turned_rotation(Some([0.0; 4]), 1.0), Some([0.0; 4]));
        assert_eq!(turned_rotation(None, 1.0), None);
    }

    #[test]
    fn a_turn_wraps_the_facing() {
        let from = Placement {
            pos: [1.0, 2.0, 3.0],
            orientation: 6.0,
            rotation: Some(yaw(6.0)),
        };
        let to = turned(&from, 6.0 + 1.0);
        assert!((to.orientation - (7.0 - TAU)).abs() < 1e-5);
        assert!(close(to.rotation.unwrap(), yaw(7.0)));
        assert_eq!(to.pos, from.pos);
        assert_eq!(to_write(Placement { rotation: Some([0.0; 4]), ..to }).rotation, None);
    }
}
