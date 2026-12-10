//! The page's files, built from `ui/` by `build.rs` and embedded in forge (so nothing is
//! needed beside the binary), served to the web view as `forge://localhost/…`; the same
//! protocol hands the page what forge draws for it (`/preview`: the model preview's picture)
//! and the game's own pictures (`/tex/…`, [`super::tex`]; `/minimap/<map>`,
//! [`super::minimap::Overviews`]) and font (`/font/name`, [`super::font`]).

use std::borrow::Cow;

use wry::http::{Request, Response};

// `FILES: &[(&str, &[u8])]`, paths relative to `ui/dist` with `/`.
include!(concat!(env!("OUT_DIR"), "/ui_files.rs"));

/// Where the web view starts: Vite's dev server with `FORGE_UI_DEV` set (hot reload while the
/// UI is worked on), else the embedded page. wry serves a custom protocol as `forge://` on
/// macOS and `http://forge.localhost` on Windows.
pub fn start_url() -> String {
    if let Ok(v) = std::env::var("FORGE_UI_DEV") {
        if v.starts_with("http") {
            return v;
        }
        if !v.is_empty() && v != "0" {
            return "http://localhost:5173/".into();
        }
    }
    if cfg!(windows) { "http://forge.localhost/index.html".into() } else { "forge://localhost/index.html".into() }
}

/// The UI is being worked on (`FORGE_UI_DEV`): the web view's inspector is on.
pub fn dev() -> bool {
    std::env::var("FORGE_UI_DEV").is_ok_and(|v| !v.is_empty() && v != "0")
}

/// Where the page reaches forge's protocol from any origin (Vite's dev server included).
pub fn base_url() -> &'static str {
    if cfg!(windows) { "http://forge.localhost" } else { "forge://localhost" }
}

/// Answer one request through `respond`: now, or (the game's pictures) from a thread.
pub fn respond(req: &Request<Vec<u8>>, served: &super::Served, respond: impl FnOnce(Response<Cow<'static, [u8]>>) + Send + 'static) {
    let path = req.uri().path().trim_start_matches('/');
    // The model preview's newest picture.
    if path == "preview" {
        return respond(super::preview::respond(&served.frames, req.uri().query().unwrap_or("")));
    }
    // A texture from the client's archives, as a PNG.
    if let Some(texture) = path.strip_prefix("tex/") {
        return super::tex::respond(&served.archives, texture, req.uri().query().unwrap_or(""), respond);
    }
    // A map's minimap from far up, as one picture.
    if let Some(map) = path.strip_prefix("minimap/") {
        return match map.parse::<u32>() {
            Ok(map) => served.minimaps.want(&served.archives, map, Some(Box::new(respond))),
            Err(_) => respond(super::tex::answer(404, "text/plain", b"which map?".to_vec())),
        };
    }
    // The font the game writes names in.
    if path == "font/name" {
        return super::font::respond(&served.archives, respond);
    }
    let path = if path.is_empty() { "index.html" } else { path };
    respond(match FILES.iter().find(|(p, _)| *p == path) {
        Some((p, bytes)) => Response::builder()
            .header("Content-Type", mime(p))
            // Vite marks its scripts crossorigin; WebKit wants this for them on a custom scheme.
            .header("Access-Control-Allow-Origin", "*")
            // Always the page built into this forge, never one the web view kept.
            .header("Cache-Control", "no-store")
            .body(Cow::Borrowed(*bytes))
            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[]))),
        None => Response::builder()
            .status(404)
            .body(Cow::Borrowed(&b"not found"[..]))
            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[]))),
    })
}

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    }
}
