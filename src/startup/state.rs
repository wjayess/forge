//! Resume where you left off: the camera's map, position and angle, saved to `forge-state.toml`
//! beside forge.toml when forge exits and every 30 seconds (so a crash loses little), and used as
//! the starting view on the next launch. With no saved view, forge opens at `[viewer]
//! start_map`/`start_position` (Elwynn by default).
//!
//! A separate file from forge.toml, so quitting never saves settings you changed but didn't
//! choose to save.

use std::path::PathBuf;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::world::camera::EditorCam;
use crate::startup::config::ForgeConfig;

/// The saved view.
#[derive(Resource, Clone, Copy, Debug, Serialize, Deserialize)]
pub struct LastView {
    pub map: u32,
    /// The eye, in WoW coordinates.
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

/// How often the view is saved while forge runs, in seconds.
const SAVE_EVERY: f32 = 30.0;

/// `forge-state.toml` beside the config file.
pub fn path(cfg: &ForgeConfig) -> PathBuf {
    cfg.path.with_file_name("forge-state.toml")
}

/// The saved view, if there is a readable one.
pub fn load(cfg: &ForgeConfig) -> Option<LastView> {
    let text = std::fs::read_to_string(path(cfg)).ok()?;
    match toml::from_str::<LastView>(&text) {
        Ok(v) if v.eye.iter().all(|c| c.is_finite()) => Some(v),
        Ok(_) => None,
        Err(e) => {
            warn!("forge: ignoring unreadable forge-state.toml ({e})");
            None
        }
    }
}

pub struct StatePlugin;

impl Plugin for StatePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, save_periodically)
            .add_systems(Last, save_on_exit);
    }
}

fn current_view(
    map: Option<&benilla_world::world_map::CurrentMap>,
    cam: &Query<(&Transform, &EditorCam)>,
) -> Option<LastView> {
    let (xf, eye) = cam.single().ok()?;
    Some(LastView {
        map: map?.0,
        eye: crate::world::camera::wow_position(xf),
        yaw: eye.yaw,
        pitch: eye.pitch,
    })
}

fn write(cfg: &ForgeConfig, view: LastView) {
    let result = toml::to_string(&view)
        .map_err(|e| e.to_string())
        .and_then(|text| std::fs::write(path(cfg), text).map_err(|e| e.to_string()));
    if let Err(e) = result {
        warn!("forge: couldn't save the last view ({e})");
    }
}

fn save_periodically(
    time: Res<Time<Real>>,
    cfg: Res<ForgeConfig>,
    map: Option<Res<benilla_world::world_map::CurrentMap>>,
    cam: Query<(&Transform, &EditorCam)>,
    mut next: Local<f32>,
) {
    let now = time.elapsed_secs();
    if now < *next {
        return;
    }
    if *next > 0.0 {
        if let Some(view) = current_view(map.as_deref(), &cam) {
            write(&cfg, view);
        }
    }
    *next = now + SAVE_EVERY;
}

fn save_on_exit(
    mut exits: MessageReader<AppExit>,
    cfg: Res<ForgeConfig>,
    map: Option<Res<benilla_world::world_map::CurrentMap>>,
    cam: Query<(&Transform, &EditorCam)>,
) {
    if exits.read().count() == 0 {
        return;
    }
    if let Some(view) = current_view(map.as_deref(), &cam) {
        write(&cfg, view);
    }
}
