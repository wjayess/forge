//! The editor camera: a free-fly eye the terrain streamer follows (benilla's `ViewFocus::camera`
//! default), driven like most level editors. Hold the right mouse button to look, WASD to move,
//! E/Space up, Q/C down, Shift to go fast, Alt to go slow, the wheel sets the speed. The left
//! button is left free for picking. Input the editor UI is using never reaches the camera.

use bevy::camera::{PerspectiveProjection, Projection};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, MouseWheel};
use bevy::prelude::*;
use bevy::render::view::Hdr;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

use benilla_assets::coords::{bevy_to_wow, wow_to_bevy};
use benilla_world::schedule::WorldStage;
use benilla_world::view::{MsaaSetting, WorldCamera};

use crate::startup::config::ForgeConfig;

/// Whether the editor UI owns the pointer or keyboard this frame; written by the UI pass.
#[derive(Resource, Default)]
pub struct UiCapture {
    pub pointer: bool,
    pub keyboard: bool,
}

/// The fly speed in yards per second, shown and edited in the UI.
#[derive(Resource)]
pub struct CameraSpeed(pub f32);

/// The editor eye's orientation; the transform's rotation is rebuilt from it every frame.
#[derive(Component)]
pub struct EditorCam {
    pub yaw: f32,
    pub pitch: f32,
}

/// Mouse-look is in progress (right button held), so the cursor is hidden and locked.
#[derive(Resource, Default)]
pub struct Looking(pub bool);

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UiCapture>()
            .init_resource::<Looking>()
            .add_systems(Startup, spawn_camera.after(benilla_assets::AssetSet::Open))
            .add_systems(Update, fly.in_set(WorldStage::Input).in_set(FlySet));
    }
}

/// The fly controller's set, which jumps order after so a jump wins its frame.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FlySet;

/// Height above the start point the camera opens at, in yards.
const OPEN_HEIGHT: f32 = 40.0;

fn spawn_camera(
    mut commands: Commands,
    msaa: Res<MsaaSetting>,
    cfg: Res<ForgeConfig>,
    resume: Option<Res<crate::startup::state::LastView>>,
) {
    let v = &cfg.config.viewer;
    commands.insert_resource(CameraSpeed(v.camera_speed.clamp(1.0, 2000.0)));

    // The last session's view, else a look down at the configured start.
    let (eye, yaw, pitch) = match resume {
        Some(last) => (wow_to_bevy(last.eye), last.yaw, last.pitch),
        None => {
            let target = wow_to_bevy(v.start_position);
            let eye = target + Vec3::new(0.0, OPEN_HEIGHT, OPEN_HEIGHT);
            let (yaw, pitch) = yaw_pitch_towards(eye, target);
            (eye, yaw, pitch)
        }
    };
    commands.spawn((
        Camera3d::default(),
        WorldCamera,
        msaa.level(),
        Projection::from(PerspectiveProjection {
            far: benilla_world::view::CAM_FAR,
            near: benilla_world::view::NEARCLIP_DEFAULT,
            fov: benilla_world::view::world_fovy(16.0 / 9.0),
            ..default()
        }),
        Hdr,
        Tonemapping::None,
        benilla_world::ffx_glow::FfxGlow::WORLD,
        Transform::from_translation(eye).with_rotation(rotation(yaw, pitch)),
        EditorCam { yaw, pitch },
    ));
}

/// The camera rotation for a yaw (about +Y) and pitch (about the camera's X), Bevy space.
pub fn rotation(yaw: f32, pitch: f32) -> Quat {
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0)
}

/// The yaw and pitch that look from `eye` at `target` (Bevy space). The inverse of [`rotation`]:
/// its forward (`-Z`) is `(-sin yaw · cos pitch, sin pitch, -cos yaw · cos pitch)`.
pub fn yaw_pitch_towards(eye: Vec3, target: Vec3) -> (f32, f32) {
    let d = (target - eye).normalize_or(Vec3::NEG_Z);
    let yaw = (-d.x).atan2(-d.z);
    let pitch = d.y.clamp(-1.0, 1.0).asin().clamp(-PITCH_LIMIT, PITCH_LIMIT);
    (yaw, pitch)
}

const PITCH_LIMIT: f32 = 1.54;

/// The camera's position in WoW coordinates, for readouts.
pub fn wow_position(xf: &Transform) -> [f32; 3] {
    bevy_to_wow(xf.translation)
}

/// The WoW-space facing (radians, 0 = north/+x, counter-clockwise) of a yaw, as `.go` and the
/// server's `orientation` use it. Bevy -Z is WoW +x, Bevy -X is WoW +y.
pub fn wow_facing(yaw: f32) -> f32 {
    yaw.rem_euclid(std::f32::consts::TAU)
}

#[allow(clippy::too_many_arguments)]
fn fly(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    mut wheel: MessageReader<MouseWheel>,
    capture: Res<UiCapture>,
    mut looking: ResMut<Looking>,
    speed: Option<ResMut<CameraSpeed>>,
    mut window: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut cam: Query<(&mut Transform, &mut EditorCam)>,
) {
    let Ok((mut xf, mut cam)) = cam.single_mut() else {
        return;
    };
    let Some(mut speed) = speed else { return };

    // Look starts only on a press outside the UI, and lasts until the button is released.
    if buttons.just_pressed(MouseButton::Right) && !capture.pointer {
        looking.0 = true;
    }
    if !buttons.pressed(MouseButton::Right) {
        looking.0 = false;
    }
    if let Ok(mut cursor) = window.single_mut() {
        let want = if looking.0 {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        if cursor.grab_mode != want {
            cursor.grab_mode = want;
            cursor.visible = !looking.0;
        }
    }
    if looking.0 {
        const LOOK: f32 = 0.003;
        cam.yaw -= motion.delta.x * LOOK;
        cam.pitch = (cam.pitch - motion.delta.y * LOOK).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }
    xf.rotation = rotation(cam.yaw, cam.pitch);

    for ev in wheel.read() {
        if capture.pointer && !looking.0 {
            continue;
        }
        speed.0 = (speed.0 * (1.0 + ev.y.signum() * 0.15)).clamp(1.0, 2000.0);
    }

    // Movement keys belong to the UI while a text field has focus.
    if capture.keyboard && !looking.0 {
        return;
    }
    let mut dir = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        dir += *xf.forward();
    }
    if keys.pressed(KeyCode::KeyS) {
        dir += *xf.back();
    }
    if keys.pressed(KeyCode::KeyA) {
        dir += *xf.left();
    }
    if keys.pressed(KeyCode::KeyD) {
        dir += *xf.right();
    }
    if keys.pressed(KeyCode::KeyE) || keys.pressed(KeyCode::Space) {
        dir += Vec3::Y;
    }
    if keys.pressed(KeyCode::KeyQ) || keys.pressed(KeyCode::KeyC) {
        dir -= Vec3::Y;
    }
    if dir != Vec3::ZERO {
        let mut mult = 1.0;
        if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            mult *= 5.0;
        }
        if keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]) {
            mult *= 0.2;
        }
        xf.translation += dir.normalize() * speed.0 * mult * time.delta_secs();
    }
}
