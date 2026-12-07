//! forge's window size (rule): always a window, never resized by hand. Settings picks a
//! resolution; the screen's own (the default) means maximized, filling the screen beside the
//! macOS menu bar and Dock or the Windows taskbar. Any other is a window of that size, centred.
//!
//! Sizes are logical pixels: what macOS calls "looks like" and what Windows shows at 100%
//! scaling, so a choice means the same on both.
//!
//! Maximizing needs a resizable window on both systems, so the window is resizable for the few
//! frames it takes, then locked again.

use bevy::prelude::*;
use bevy::window::{Monitor, MonitorSelection, PrimaryMonitor, PrimaryWindow, WindowPosition};

use crate::startup::config::ForgeConfig;

pub struct WindowSizePlugin;

impl Plugin for WindowSizePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Screen>().add_systems(Update, apply);
    }
}

/// The primary screen's own resolution (logical pixels), once known.
#[derive(Resource, Default)]
pub struct Screen {
    pub native: Option<UVec2>,
}

/// Window sizes offered in Settings, besides the screen's own (only those smaller than it).
const SIZES: &[[u32; 2]] = &[
    [3840, 2160],
    [3440, 1440],
    [3200, 1800],
    [2560, 1600],
    [2560, 1440],
    [2304, 1440],
    [2048, 1280],
    [1920, 1200],
    [1920, 1080],
    [1728, 1117],
    [1680, 1050],
    [1600, 1000],
    [1600, 900],
    [1512, 982],
    [1440, 900],
    [1366, 768],
    [1280, 800],
    [1280, 720],
];

impl Screen {
    /// The sizes Settings lists after the screen's own, largest first.
    pub fn choices(&self) -> Vec<[u32; 2]> {
        let Some(n) = self.native else {
            return Vec::new();
        };
        SIZES
            .iter()
            .copied()
            .filter(|&[w, h]| w <= n.x && h <= n.y && [w, h] != [n.x, n.y])
            .collect()
    }

    /// The size to use for `wanted`: `None` = maximized (unset, the screen's own, or too big for
    /// this screen).
    pub fn effective(&self, wanted: Option<[u32; 2]>) -> Option<[u32; 2]> {
        let n = self.native?;
        wanted.filter(|&[w, h]| w <= n.x && h <= n.y && [w, h] != [n.x, n.y])
    }
}

#[derive(Default)]
enum Step {
    #[default]
    Idle,
    /// Maximize asked for; locked again once the size has changed (or after a second).
    Maximizing { frames: u32, from: UVec2 },
    /// Un-maximize asked for; the size is set a couple of frames later.
    Sizing { frames: u32, to: [u32; 2] },
}

#[derive(Default)]
struct Applied {
    /// What was last applied (`Some(None)` = maximized).
    target: Option<Option<[u32; 2]>>,
    step: Step,
}

fn apply(
    cfg: Res<ForgeConfig>,
    mut screen: ResMut<Screen>,
    monitors: Query<&Monitor, With<PrimaryMonitor>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut st: Local<Applied>,
) {
    if let Ok(m) = monitors.single() {
        let scale = m.scale_factor.max(0.1);
        let native = UVec2::new(
            (m.physical_width as f64 / scale).round() as u32,
            (m.physical_height as f64 / scale).round() as u32,
        );
        if screen.native != Some(native) {
            screen.native = Some(native);
        }
    }
    // Nothing to size against until the screen is known.
    if screen.native.is_none() {
        return;
    }
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    let target = screen.effective(cfg.config.viewer.resolution);
    if st.target != Some(target) {
        st.target = Some(target);
        st.step = match target {
            None => {
                window.resizable = true;
                window.set_maximized(true);
                Step::Maximizing {
                    frames: 0,
                    from: window.resolution.physical_size(),
                }
            }
            Some(to) => {
                window.set_maximized(false);
                Step::Sizing { frames: 0, to }
            }
        };
    }
    match &mut st.step {
        Step::Idle => {}
        Step::Maximizing { frames, from } => {
            *frames += 1;
            let changed = window.resolution.physical_size() != *from;
            if (*frames >= 5 && changed) || *frames >= 60 {
                window.resizable = false;
                st.step = Step::Idle;
            }
        }
        Step::Sizing { frames, to } => {
            *frames += 1;
            if *frames >= 3 {
                let [w, h] = *to;
                window.resizable = false;
                window.resolution.set(w as f32, h as f32);
                window.position = WindowPosition::Centered(MonitorSelection::Primary);
                st.step = Step::Idle;
            }
        }
    }
}
