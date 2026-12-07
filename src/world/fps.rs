//! The frame-rate cap, `[viewer] max_fps` (0 = uncapped, the default: vsync paces frames to the
//! display, and a sleep cap drifts against it, so 60 on a 120 Hz screen stutters). benilla has
//! none of its own, so the
//! last system of each frame waits out whatever is left of the frame's time: a coarse sleep, then
//! a short spin, because a plain sleep can overshoot by a millisecond or more (more on Windows).
//! Vsync stays on, so the display's refresh is still the ceiling.

use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::startup::config::ForgeConfig;

pub struct FpsPlugin;

impl Plugin for FpsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Last, limit_frame_rate);
    }
}

/// How much of the wait is spun instead of slept, for a precise wake-up.
const SPIN: Duration = Duration::from_micros(1500);

fn limit_frame_rate(cfg: Res<ForgeConfig>, mut last: Local<Option<Instant>>) {
    let max = cfg.config.viewer.max_fps;
    let now = Instant::now();
    let Some(prev) = *last else {
        *last = Some(now);
        return;
    };
    if max == 0 {
        *last = Some(now);
        return;
    }
    let target = prev + Duration::from_secs_f64(1.0 / f64::from(max));
    if let Some(wait) = target.checked_duration_since(now) {
        if wait > SPIN {
            std::thread::sleep(wait - SPIN);
        }
        while Instant::now() < target {
            std::hint::spin_loop();
        }
        // Frame starts stay on the grid, so a long frame isn't followed by a short one.
        *last = Some(target);
    } else {
        // Behind (a slow frame): start the grid again from now.
        *last = Some(now);
    }
}
