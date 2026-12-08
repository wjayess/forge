//! The mouse pointer over forge's window: the one the page's style asks for (its `cursor`: an
//! I-beam over a text box, a hand, a grab) while the pointer is over the page's UI, the
//! world's arrow elsewhere. Without it macOS never shows the page's own: winit's view sets
//! the pointer for the whole window, over the web view's.

use bevy::prelude::*;
use bevy::window::{CursorIcon, PrimaryWindow, SystemCursorIcon};

use super::WebMsgs;

/// What the page asks for, and where it is UI.
#[derive(Resource, Default)]
pub struct PagePointer {
    /// Where the page is UI (logical px: x, y, width, height from the top left).
    rects: Vec<[f64; 4]>,
    /// What the page asks for where the pointer last was on it (`{"t":"cursor","css":…}`).
    wanted: SystemCursorIcon,
    /// What the window shows now.
    shown: Option<SystemCursorIcon>,
}

impl PagePointer {
    /// The page's UI rectangles changed (`{"t":"hits"}`).
    pub fn set_rects(&mut self, rects: Vec<[f64; 4]>) {
        self.rects = rects;
    }

    fn over_page(&self, at: Vec2) -> bool {
        let (x, y) = (at.x as f64, at.y as f64);
        self.rects.iter().any(|r| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3])
    }
}

/// A CSS `cursor` as the system's pointer (anything else: the arrow).
fn system_icon(css: &str) -> SystemCursorIcon {
    match css {
        "text" => SystemCursorIcon::Text,
        "pointer" => SystemCursorIcon::Pointer,
        "grab" => SystemCursorIcon::Grab,
        "grabbing" => SystemCursorIcon::Grabbing,
        "crosshair" => SystemCursorIcon::Crosshair,
        "move" => SystemCursorIcon::Move,
        "not-allowed" => SystemCursorIcon::NotAllowed,
        _ => SystemCursorIcon::Default,
    }
}

/// Show the page's pointer over its UI and the arrow over the world; set only on a change.
pub(super) fn follow(
    msgs: Res<WebMsgs>,
    mut pointer: ResMut<PagePointer>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut commands: Commands,
) {
    for m in msgs.of("cursor") {
        pointer.wanted = system_icon(m["css"].as_str().unwrap_or(""));
    }
    let (id, window) = *window;
    let icon = match window.cursor_position() {
        Some(at) if pointer.over_page(at) => pointer.wanted,
        _ => SystemCursorIcon::Default,
    };
    if pointer.shown != Some(icon) {
        commands.entity(id).insert(CursorIcon::System(icon));
        pointer.shown = Some(icon);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_pointer_shows_only_over_its_ui() {
        let mut p = PagePointer::default();
        p.set_rects(vec![[10.0, 10.0, 100.0, 20.0]]);
        assert!(p.over_page(Vec2::new(50.0, 15.0)));
        assert!(!p.over_page(Vec2::new(50.0, 40.0)));
        assert_eq!(system_icon("text"), SystemCursorIcon::Text);
        assert_eq!(system_icon("auto"), SystemCursorIcon::Default);
    }
}
