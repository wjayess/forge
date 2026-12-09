//! The page's `<ModelView>`: the live model preview ([`crate::world::models::ModelPreview`]) shown
//! *inside* the page, as any picture there is, so it scrolls, clips and sits under prompts
//! and dropdowns with the rest of the editor (choice; it used to be a see-through
//! hole in the page with forge's picture under it, which had to chase the page's scrolling).
//!
//! forge still draws the model (the same engine pieces as the world's spawns), into an image
//! of its own. Each frame that image is read back from the GPU ([`Readback`]) and kept as
//! the newest picture ([`Frames`]); the page fetches it (`<forge>/preview?after=<seq>`, the
//! web view's own `forge` protocol, [`respond`]) and paints it on a canvas. The page asks for
//! the next picture when it has painted the last, so a slow page slows the pictures, never
//! forge; while the page asks for none, none is read back.
//!
//! Whoever owns the open editor says what to show ([`WebPreview::model`]); the page says how
//! big its view is (`preview.view {px, side}`) and passes on drags and the wheel.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use bevy::prelude::*;
use bevy::render::gpu_readback::{Readback, ReadbackComplete};
use serde_json::{json, Value};
use wry::http::Response;

use crate::world::models::{ModelPreview, PreviewStatus, PreviewWant};

use super::{WebMsgs, WebOut};

/// What to show in the page's model view.
#[derive(Default)]
pub struct Model {
    /// Changes whenever the model or its look does.
    pub sig: u64,
    /// What is shown (the record and the display picked for it): another one recenters the view.
    pub who: u64,
    /// The model and its display's own scale; `None` = nothing to show ("No model to show").
    pub model: Option<(benilla_formats::CreatureModel, f32)>,
}

/// Frames the model has been drawn before its picture is read (the frame it stands, and one
/// for the renderer, which runs a frame behind): never a picture of what stood there before.
const DRAWN_FRAMES: u32 = 2;
/// Frames a changed look may keep the last picture while it is put together (about 0.5 s);
/// past that the view says it is loading, so a model that never stands never leaves the
/// last one up as if it were this one.
const KEEP_FRAMES: u32 = 30;
/// Frames without the page asking before forge stops reading pictures back.
const QUIET_FRAMES: u32 = 30;
/// Bytes before the pixels in a picture sent to the page: width, height, sequence (each a
/// little-endian u32) and four spare.
const HEADER: usize = 16;

/// The newest picture, shared with the web view's protocol handler.
#[derive(Default)]
pub struct Frames {
    newest: Mutex<Frame>,
    /// The page asked for a picture since forge last looked.
    asked: AtomicBool,
}

#[derive(Default)]
struct Frame {
    /// 0 = none.
    seq: u32,
    /// [`HEADER`] bytes, then RGBA rows from the top.
    bytes: Vec<u8>,
}

impl Frames {
    /// Take a picture as the GPU gave it: a square of RGBA pixels whose rows need no padding
    /// (its side is a multiple of 64, [`crate::world::models`]' preview's step).
    fn put(&self, rgba: &[u8]) {
        let side = ((rgba.len() / 4) as f64).sqrt().round() as usize;
        if side == 0 || side * side * 4 != rgba.len() || !side.is_multiple_of(64) {
            return;
        }
        let mut f = self.newest.lock().unwrap_or_else(|e| e.into_inner());
        f.seq = f.seq.wrapping_add(1).max(1);
        let seq = f.seq;
        f.bytes.clear();
        f.bytes.reserve(HEADER + rgba.len());
        for n in [side as u32, side as u32, seq, 0] {
            f.bytes.extend_from_slice(&n.to_le_bytes());
        }
        f.bytes.extend_from_slice(rgba);
    }

    /// No picture any more (the view closed, or what it showed is gone).
    fn clear(&self) {
        let mut f = self.newest.lock().unwrap_or_else(|e| e.into_inner());
        f.seq = f.seq.wrapping_add(1).max(1);
        f.bytes.clear();
    }
}

/// Answer the page's `…/preview?after=<seq>`: the newest picture, or 204 when the page has it
/// already (or there is none).
pub fn respond(frames: &Frames, query: &str) -> Response<Cow<'static, [u8]>> {
    frames.asked.store(true, Ordering::Relaxed);
    let after: u32 = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("after="))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let f = frames.newest.lock().unwrap_or_else(|e| e.into_inner());
    let (status, body) = if f.bytes.is_empty() || f.seq == after { (204, Vec::new()) } else { (200, f.bytes.clone()) };
    Response::builder()
        .status(status)
        .header("Content-Type", "application/octet-stream")
        // The page may come from Vite's dev server (`FORGE_UI_DEV`), another origin.
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "no-store")
        .body(Cow::Owned(body))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[][..])))
}

#[derive(Resource, Default)]
pub struct WebPreview {
    /// Set by the open editor's system; `None` = no editor wants a preview.
    pub model: Option<Model>,
    /// The page's model view: its side in physical pixels (the picture's size) and in the
    /// page's own (what a drag is measured against). `None` = none on the page.
    view: Option<(f32, f32)>,
    /// The "preview" topic as last pushed.
    sent: Option<String>,
    /// Reads the image back each frame, while the page wants pictures.
    reader: Option<Entity>,
    /// A model was drawn since the view came up: its picture stays while the next look is
    /// being put together.
    drawn: bool,
    /// Frames it has been drawn.
    drawn_frames: u32,
    /// Frames the last picture has been kept while a changed look is put together.
    kept_frames: u32,
    /// Frames since the page last asked for a picture.
    quiet: u32,
}

pub fn drive(
    mut commands: Commands,
    mut web: ResMut<WebPreview>,
    served: Res<super::Served>,
    mut preview: ResMut<ModelPreview>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
) {
    let web = &mut *web;
    if msgs.ready() {
        web.sent = None;
        web.view = None;
    }
    if msgs.of("sub").any(|m| m["topic"] == "preview") {
        web.sent = None;
    }
    for m in &msgs.0 {
        let num = |k: &str| m[k].as_f64().unwrap_or(0.0) as f32;
        match m["t"].as_str().unwrap_or("") {
            "preview.view" => {
                let (px, side) = (num("px"), num("side"));
                web.view = (px > 0.0 && side > 0.0).then_some((px, side));
            }
            "preview.drag" => {
                let (dx, dy) = (num("dx"), num("dy"));
                if m["button"].as_u64() == Some(2) {
                    let side = web.view.map_or(300.0, |(_, side)| side.max(1.0));
                    preview.pan_by(Vec2::new(dx, dy) / side);
                } else {
                    preview.turn_by(dx * 0.01);
                    preview.tilt_by(dy * 0.01);
                }
            }
            "preview.zoom" => preview.zoom_by(-num("dy")),
            "preview.spin" => preview.spin = m["on"].as_bool().unwrap_or(false),
            "preview.recenter" => preview.recenter(),
            _ => {}
        }
    }

    let mut status = "off";
    if let (Some(model), Some((px, _))) = (&web.model, web.view) {
        let sig = model.sig;
        let s = preview.show(sig, model.who, px, || {
            model.model.clone().map(|(model, display_scale)| PreviewWant { sig, model, display_scale })
        });
        // While a changed look is put together the last picture stays (the preview's camera
        // rests until the new model stands), so the model changes in place instead of
        // blinking away and back.
        web.kept_frames = if matches!(s, PreviewStatus::Loading) { web.kept_frames.saturating_add(1) } else { 0 };
        web.drawn = match s {
            PreviewStatus::Ready => true,
            PreviewStatus::Loading => web.drawn && web.kept_frames <= KEEP_FRAMES,
            PreviewStatus::NoModel => false,
        };
        web.drawn_frames = if web.drawn { web.drawn_frames.saturating_add(1) } else { 0 };
        status = match s {
            PreviewStatus::NoModel => "none",
            _ if web.drawn_frames > DRAWN_FRAMES => "ready",
            _ => "loading",
        };
    } else {
        web.drawn = false;
        web.drawn_frames = 0;
        web.kept_frames = 0;
    }
    let now = json!({"status": status, "spin": preview.spin, "moved": preview.moved()}).to_string();
    if web.sent.as_deref() != Some(&now) {
        out.push("preview", serde_json::from_str(&now).unwrap_or(Value::Null));
        web.sent = Some(now);
    }

    // Pictures are read back while there is one to show and the page keeps asking.
    web.quiet = if served.frames.asked.swap(false, Ordering::Relaxed) { 0 } else { web.quiet.saturating_add(1) };
    let image = preview.image().filter(|_| status == "ready" && web.quiet < QUIET_FRAMES);
    match (image, web.reader) {
        (Some(image), None) => {
            let frames = served.frames.clone();
            web.reader = Some(
                commands
                    .spawn((Name::new("forge preview read-back"), Readback::texture(image)))
                    .observe(move |done: On<ReadbackComplete>| frames.put(&done.data))
                    .id(),
            );
        }
        (None, Some(reader)) => {
            commands.entity(reader).try_despawn();
            web.reader = None;
        }
        _ => {}
    }
    // Nothing to show: the page must not paint what stood there before.
    if status != "ready" && status != "loading" {
        served.frames.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_sent_once() {
        let frames = Frames::default();
        assert_eq!(respond(&frames, "after=0").status(), 204);
        frames.put(&vec![7u8; 64 * 64 * 4]);
        let r = respond(&frames, "after=0");
        assert_eq!(r.status(), 200);
        let b = r.body();
        assert_eq!(b.len(), HEADER + 64 * 64 * 4);
        assert_eq!(u32::from_le_bytes([b[0], b[1], b[2], b[3]]), 64);
        let seq = u32::from_le_bytes([b[8], b[9], b[10], b[11]]);
        // The page has it now: nothing until the next one.
        assert_eq!(respond(&frames, &format!("after={seq}")).status(), 204);
        // A picture that isn't a square of whole rows is left out.
        frames.put(&[7u8; 100]);
        assert_eq!(respond(&frames, &format!("after={seq}")).status(), 204);
        frames.clear();
        assert_eq!(respond(&frames, "after=0").status(), 204);
    }
}
