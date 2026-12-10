//! The page: everything forge draws that isn't the world (React, in `ui/`), in the system's
//! own web view (WKWebView on macOS, WebView2 on Windows), laid see-through over the world.
//! Rust owns the world, the database and the files; the page only draws and asks, and this
//! folder is what answers it.
//!
//! - The page reports the rectangles that are UI (`{"t":"hits"}`); only those take clicks,
//!   everything else falls through to the world (macOS: [`mac`]'s container view, Windows:
//!   `win.rs`'s window region). Over them the window shows the mouse pointer the page asks
//!   for (`{"t":"cursor"}`, `pointer.rs`).
//! - Messages: the page calls `window.ipc.postMessage(json)`; forge answers with
//!   `window.forge.receive(json)`. A call gets a reply, a topic is a value forge keeps
//!   current ([`Topics`]), the rest are plain messages.
//! - The page is built from `ui/` by `build.rs` and embedded in the binary, served as
//!   `forge://` (nothing to install to run forge). `FORGE_UI_DEV=1` loads Vite's dev server
//!   (`npm run dev` in `ui/`) instead, so edits to the UI show at once.
//!
//! # Where things are
//!
//! - this file: the web view, its messages, who owns the keyboard, the clipboard;
//! - `editor.rs`: what every editor needs, written once ([`editor::Kind`]); then a file per
//!   editor that says only what is its own (`display.rs`, `item.rs`, `gameobject.rs`,
//!   `creature.rs`, `quest.rs`, `faction.rs`, `script.rs`, `text.rs`, `condition.rs`,
//!   `item_set.rs`, `suffix.rs`, `enchant.rs`, `spell.rs`);
//! - `lists.rs`, `names.rs`, `pages.rs`, `script.rs`: the lists, the lock, the readable text
//!   and the scripts edited beside a record, and the names every editor looks ids up in;
//! - `spawns.rs`: an editor's spawn buttons, and Add spawn's templates;
//! - `tooltip.rs`: what an item's tooltip asks of the client's files (the game's words, a
//!   spell's text, a set);
//! - `shell.rs`, `bar.rs`, `servers.rs`, `minimap.rs`: forge's own windows, the bar and
//!   status bar, Settings › Servers, the minimap;
//! - `app.rs`: what the whole page reads (the `app` topic), and who has the pointer and keys;
//! - `pointer.rs`: the mouse pointer the page asks for (an I-beam over a text box);
//! - `preview.rs`, `tex.rs`, `font.rs`, `assets.rs`: the model view's pictures, the game's
//!   own pictures as PNGs, its font, and the page's files (forge's protocol);
//! - `wire.rs`: records as JSON that keeps each value's database type;
//! - `mac.rs`, `win.rs`: what each system's web view needs.

use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::winit::WINIT_WINDOWS;
use serde_json::Value;
use wry::dpi::{LogicalPosition, LogicalSize};

mod app;
mod assets;
mod bar;
mod condition;
mod creature;
mod display;
mod editor;
mod faction;
mod font;
mod gameobject;
mod item;
mod item_set;
mod enchant;
mod spell;
mod suffix;
mod lists;
mod minimap;
mod names;
mod pages;
mod pointer;
mod preview;
mod quest;
mod script;
mod servers;
mod shell;
mod spawns;
mod tex;
mod text;
mod tooltip;
pub mod wire;
pub use minimap::WebMinimap;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod win;

/// The web view itself and the page's messages, in and out: the keyboard's owner and the
/// clipboard with them.
struct CorePlugin;

/// Takes the page's messages (first each frame).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct WebIn;

/// Sends forge's messages (last each frame); whatever answers the page runs between the two.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct WebSend;

impl Plugin for CorePlugin {
    fn build(&self, app: &mut App) {
        app.insert_non_send_resource(Web::default())
            .init_resource::<WebInbox>()
            .init_resource::<WebMsgs>()
            .init_resource::<WebOut>()
            .init_resource::<WebKeys>()
            .init_resource::<pointer::PagePointer>()
            .init_resource::<WebCalls>()
            .init_resource::<Served>()
            .configure_sets(Update, WebIn.before(WebSend))
            .add_systems(Update, ((attach, pump, core, pointer::follow).chain().in_set(WebIn), (unknown_calls, flush).chain().in_set(WebSend)));
    }
}

pub struct WebPlugin;

impl Plugin for WebPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(CorePlugin)
            .init_resource::<WebModal>()
            .init_resource::<app::AppState>()
            .init_resource::<preview::WebPreview>()
            .init_resource::<lists::WebLists>()
            .init_resource::<names::WebNames>()
            .init_resource::<spawns::WebSpawns>()
            .init_resource::<shell::WebShell>()
            .init_resource::<bar::WebBar>()
            .init_resource::<servers::WebServers>()
            .init_resource::<gameobject::GoDisplayNames>()
            .init_resource::<creature::CreatureDisplayNames>()
            .init_resource::<quest::WebQuestDrops>()
            .init_resource::<tooltip::WebTooltip>()
            .configure_sets(Update, editor::WebEditors.after(WebIn).before(WebSend))
            .add_systems(Startup, (app::config_error, open_archives.after(benilla_assets::AssetSet::Open)))
            .add_systems(
                Update,
                (
                    (app::drive, app::hotkeys).chain().after(WebIn).before(editor::WebEditors),
                    (display::sounds, item::calls, tooltip::drive, names::drive, pages::drive, script::drive, text::drive, spawns::drive, shell::drive, gameobject::display_names, creature::display_names, creature::stats, quest::drops)
                        .in_set(editor::WebEditors),
                    // Replies the worker gave ([`crate::db::Db::answer`]), as they come.
                    answers.after(editor::WebEditors).before(WebSend),
                    (bar::drive, servers::drive, minimap::drive, crate::records::locks::follow_table, crate::records::item_sets::follow_table, crate::records::suffixes::follow_table, crate::records::spells::follow_table, crate::records::enchants::follow_table)
                        .in_set(editor::WebEditors),
                    shell::browse_updates.after(shell::drive).in_set(editor::WebEditors),
                    // The lists are read before the editors save with them.
                    lists::drive.in_set(editor::WebEditors).before(editor::Saves),
                    preview::drive.after(editor::WebEditors).before(WebSend),
                ),
            );
        app.world_mut().resource_mut::<WebCalls>().0.extend([
            "app", "sound", "edit", "list", "loot", "lock", "names", "pages", "text", "spawn", "settings", "find", "database", "changes", "history", "bar", "servers",
            "minimap",
        ]);
        minimap::add(app);
        // The editors: one line each (see `editor.rs`); their kinds are `db/kinds/`.
        editor::add::<crate::db::Display>(app);
        editor::add::<crate::db::Item>(app);
        editor::add::<crate::db::GameObject>(app);
        editor::add::<crate::db::Creature>(app);
        editor::add::<crate::db::Quest>(app);
        editor::add::<crate::db::Faction>(app);
        editor::add::<crate::db::Script>(app);
        editor::add::<crate::db::Condition>(app);
        editor::add::<crate::db::ItemSet>(app);
        editor::add::<crate::db::Suffix>(app);
        editor::add::<crate::db::Enchant>(app);
        editor::add::<crate::db::Spell>(app);
    }
}

/// Sends the page the replies the database worker gave its calls ([`crate::db::Db::answer`]).
fn answers(mut db: ResMut<crate::db::Db>, mut out: ResMut<WebOut>) {
    for (call, reply) in std::mem::take(&mut db.answers) {
        out.reply(call, reply);
    }
}

/// A web window that is modal for the world is open: the world takes no input.
#[derive(Resource, Default)]
pub struct WebModal(pub bool);

/// The page has the keyboard (a window or menu is open, a box is typed in): the world's keys
/// do nothing meanwhile.
#[derive(Resource, Default)]
pub struct WebKeys(pub bool);

/// What forge's protocol hands the page besides its own files: the model preview's pictures
/// (`/preview`), the game's own art from the archives (`/tex/…`) and each map's minimap
/// overview (`/minimap/<map>`).
#[derive(Resource, Clone, Default)]
pub struct Served {
    pub frames: Arc<preview::Frames>,
    pub archives: tex::Archives,
    pub minimaps: minimap::Overviews,
}

/// The engine has opened the client's archives: the page can ask for their pictures.
fn open_archives(served: Res<Served>, world_assets: Option<Res<benilla_assets::WorldAssets>>) {
    if let Some(w) = world_assets {
        *served.archives.lock().unwrap_or_else(|e| e.into_inner()) = Some(w.chain.clone());
    }
}

/// The web view and what holds it (main thread only: the web view isn't `Send`).
#[derive(Default)]
struct Web {
    view: Option<wry::WebView>,
    /// It couldn't be made: logged once, never tried again.
    failed: bool,
    /// The window's logical size the view was last fitted to.
    size: (f32, f32),
    #[cfg(target_os = "macos")]
    host: Option<mac::Host>,
    #[cfg(windows)]
    host: Option<win::Host>,
}

/// Messages from the page, as the IPC handler (called by the web view) receives them.
#[derive(Resource, Default)]
struct WebInbox(Arc<Mutex<Vec<Value>>>);

/// This frame's messages from the page, for the systems that answer them. Each system reads
/// the ones it knows (by `t`, or a call's name); they are cleared at the next frame's start.
#[derive(Resource, Default)]
pub struct WebMsgs(pub Vec<Value>);

/// A call from the page: `{"t":"call","id":7,"fn":"display.load","args":{…}}`, answered with
/// [`WebOut::reply`] (now or in a later frame).
pub struct Call<'a> {
    pub id: u64,
    pub name: &'a str,
    pub args: &'a Value,
}

/// The first part of the call names some system answers ("display" for `display.load`); any
/// other call is answered with an error ([`unknown_calls`]) so the page never waits for
/// nothing. Each editor adds its own ([`editor::add`]).
#[derive(Resource)]
pub struct WebCalls(pub Vec<&'static str>);

impl Default for WebCalls {
    fn default() -> Self {
        Self(vec!["clipboard"])
    }
}

impl WebMsgs {
    /// This frame's calls whose name starts with `prefix`.
    pub fn calls<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = Call<'a>> + 'a {
        self.0.iter().filter_map(move |m| {
            if m["t"] != "call" {
                return None;
            }
            let name = m["fn"].as_str()?;
            name.starts_with(prefix).then(|| Call { id: m["id"].as_u64().unwrap_or(0), name, args: &m["args"] })
        })
    }

    /// This frame's plain messages of kind `t` (no answer expected).
    pub fn of<'a>(&'a self, t: &'a str) -> impl Iterator<Item = &'a Value> + 'a {
        self.0.iter().filter(move |m| m["t"] == t)
    }

    /// The page (re)started this frame: everything pushed must be pushed again.
    pub fn ready(&self) -> bool {
        self.0.iter().any(|m| m["t"] == "ready")
    }
}

/// Messages to the page, sent at the end of the frame.
#[derive(Resource, Default)]
pub struct WebOut {
    pub msgs: Vec<Value>,
    /// Who gets the keyboard from now on: the page (`true`: a window is open, a box is typed
    /// in) or the world (`false`). Set when the page says it changed.
    pub keys: Option<bool>,
}

impl WebOut {
    /// Answer a call.
    pub fn reply(&mut self, id: u64, result: Result<Value, String>) {
        self.msgs.push(match result {
            Ok(value) => serde_json::json!({"t": "reply", "id": id, "ok": true, "value": value}),
            Err(error) => serde_json::json!({"t": "reply", "id": id, "ok": false, "error": error}),
        });
    }

    /// Set a topic's value for the page (`useTopic("…")` there).
    pub fn push(&mut self, topic: &str, value: Value) {
        self.msgs.push(serde_json::json!({"t": "push", "topic": topic, "value": value}));
    }

    /// Open one of the page's windows (`"items"`, `"creatures"`…) with these props (`{"id": N}`
    /// opens on that record), through the open window's unsaved-changes question.
    pub fn open(&mut self, window: &str, props: Value) {
        self.msgs.push(serde_json::json!({"t": "open", "window": window, "props": props}));
    }
}

/// The topics one system keeps current for the page: each is pushed when its value changes,
/// and again when the page (re)starts or subscribes.
///
/// ```text
/// topics.begin(&msgs);                                  // first, every frame
/// topics.set(&mut out, "bar", json!({ … }));            // small, always shown
/// topics.set_watched(&mut out, "changes", || json!({ … }));   // big, shown in one window
/// ```
#[derive(Default)]
pub struct Topics {
    /// What the page has of each topic, as text.
    sent: std::collections::HashMap<&'static str, String>,
    /// The topics something on the page shows right now (`useTopic` there says "sub" when its
    /// first watcher appears and "unsub" when its last goes).
    watched: std::collections::HashSet<String>,
}

impl Topics {
    /// Call first each frame: forgets what the page no longer has, and notes who watches.
    pub fn begin(&mut self, msgs: &WebMsgs) {
        if msgs.ready() {
            self.sent.clear();
            self.watched.clear();
        }
        for m in &msgs.0 {
            let (Some(t), Some(topic)) = (m["t"].as_str(), m["topic"].as_str()) else { continue };
            match t {
                "sub" => {
                    self.sent.retain(|k, _| *k != topic);
                    self.watched.insert(topic.to_string());
                }
                "unsub" => {
                    self.watched.remove(topic);
                }
                _ => {}
            }
        }
    }

    /// Push `value` as `topic` if it differs from what the page has.
    pub fn set(&mut self, out: &mut WebOut, topic: &'static str, value: Value) {
        let text = value.to_string();
        if self.sent.get(topic) != Some(&text) {
            self.sent.insert(topic, text);
            out.push(topic, value);
        }
    }

    /// [`Topics::set`] for a topic that costs something to put together and that only one
    /// window shows: `value` is made only while the page watches the topic, so a closed
    /// window costs nothing each frame.
    pub fn set_watched(&mut self, out: &mut WebOut, topic: &'static str, value: impl FnOnce() -> Value) {
        if self.watched.contains(topic) {
            self.set(out, topic, value());
        }
    }
}

/// Answer calls nothing handles.
fn unknown_calls(msgs: Res<WebMsgs>, known: Res<WebCalls>, mut out: ResMut<WebOut>) {
    for c in msgs.calls("") {
        if !known.0.contains(&c.name.split('.').next().unwrap_or("")) {
            out.reply(c.id, Err(format!("forge has no \"{}\"", c.name)));
        }
    }
}

/// Run before the page's own scripts: a queue for messages that arrive before React is up.
const INIT_JS: &str = r#"
window.__forgeQueue = [];
window.forge = { receive: function (m) { window.__forgeQueue.push(m); } };
"#;

/// The keyboard's owner and the clipboard, for any page.
fn core(
    _main_thread: bevy::ecs::system::NonSendMarker,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
    mut owner: ResMut<WebKeys>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    if msgs.ready() {
        owner.0 = false;
        out.keys = Some(false);
    }
    // The keyboard goes to the page while it has a window or menu open or a box being typed
    // in, and back to the world otherwise (also after any click on the page, which takes it).
    for m in msgs.of("keys") {
        // Either way every key is let go: while the page has the keyboard forge still sees
        // keys go down (the web view passes on what it doesn't use, a held key's repeats
        // too) but never come up, so one held across the change would stay down. A key
        // still held when the world gets the keyboard back repeats and counts again.
        keys.release_all();
        owner.0 = m["want"].as_bool().unwrap_or(false);
        out.keys = Some(owner.0);
    }
    // The system clipboard, on the main thread (the web view has no Edit menu of its own).
    for c in msgs.calls("clipboard.") {
        let result = arboard::Clipboard::new().and_then(|mut cb| match c.name {
            "clipboard.write" => cb.set_text(c.args["text"].as_str().unwrap_or("").to_string()).map(|()| Value::Null),
            // Nothing copied, or a picture: an empty paste.
            _ => Ok(Value::String(cb.get_text().unwrap_or_default())),
        });
        out.reply(c.id, result.map_err(|e| format!("The clipboard isn't available: {e}")));
    }
}

/// Make the web view once the window exists; keep it the window's size.
fn attach(
    mut web: NonSendMut<Web>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    inbox: Res<WebInbox>,
    served: Res<Served>,
) {
    let (entity, window) = *window;
    let size = (window.width(), window.height());
    if let Some(view) = &web.view {
        if web.size != size {
            let _ = view.set_bounds(bounds(size));
            web.size = size;
        }
        #[cfg(target_os = "macos")]
        if let Some(host) = &web.host {
            host.fit();
        }
        return;
    }
    if web.failed {
        return;
    }
    let made = WINIT_WINDOWS.with_borrow(|ww| -> Option<Result<_, String>> {
        let w = ww.get_window(entity)?;
        let inbox = inbox.0.clone();
        let served = served.clone();
        let builder = wry::WebViewBuilder::new()
            .with_transparent(true)
            .with_devtools(assets::dev())
            .with_accept_first_mouse(true)
            .with_initialization_script(format!(
                "{INIT_JS}window.__forgeBase = \"{}\";",
                assets::base_url()
            ))
            .with_ipc_handler(move |req| match serde_json::from_str::<Value>(req.body()) {
                Ok(v) => inbox.lock().unwrap_or_else(|e| e.into_inner()).push(v),
                Err(e) => warn!("forge web: a message that isn't JSON: {e}"),
            })
            // Answered from wherever the answer is made: the game's pictures are decoded on
            // threads of their own, everything else at once.
            .with_asynchronous_custom_protocol("forge".into(), move |_id, req, responder| {
                assets::respond(&req, &served, move |r| responder.respond(r))
            })
            .with_bounds(bounds(size))
            .with_url(assets::start_url());
        #[cfg(target_os = "macos")]
        let made = mac::Host::new(&**w).and_then(|host| {
            let view = builder.build_as_child(&host).map_err(|e| e.to_string())?;
            Ok((view, host))
        });
        #[cfg(windows)]
        let made = builder
            .build_as_child(&**w)
            .map_err(|e| e.to_string())
            .map(|view| (view, win::Host::find(&**w)));
        #[cfg(not(any(target_os = "macos", windows)))]
        let made: Result<(wry::WebView, ()), String> = {
            let _ = (builder, w);
            Err("the web UI is only made on macOS and Windows".into())
        };
        Some(made)
    });
    match made {
        None => {} // the window isn't up yet
        Some(Ok((view, host))) => {
            #[cfg(any(target_os = "macos", windows))]
            {
                web.host = Some(host);
            }
            #[cfg(not(any(target_os = "macos", windows)))]
            let _ = host;
            web.view = Some(view);
            web.size = size;
            info!("forge web: the web UI is up ({})", assets::start_url());
        }
        Some(Err(e)) => {
            error!("forge web: couldn't make the web view: {e}");
            web.failed = true;
            // forge's whole interface is the page: without it there is nothing to click.
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("forge")
                .set_description(format!(
                    "forge couldn't start its interface (the system's web view): {e}\n\nOn Windows it needs the WebView2 runtime, \
                     which comes with Windows 11 and Microsoft Edge."
                ))
                .show();
        }
    }
}

fn bounds((w, h): (f32, f32)) -> wry::Rect {
    wry::Rect {
        position: LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(w as f64, h as f64).into(),
    }
}

/// Take the page's messages: the UI rectangles here, the rest for [`WebMsgs`].
fn pump(
    mut web: NonSendMut<Web>,
    inbox: Res<WebInbox>,
    mut msgs: ResMut<WebMsgs>,
    mut pointer: ResMut<pointer::PagePointer>,
    window: Single<&Window, With<PrimaryWindow>>,
) {
    msgs.0.clear();
    let taken = std::mem::take(&mut *inbox.0.lock().unwrap_or_else(|e| e.into_inner()));
    for m in taken {
        if m["t"] == "hits" {
            let rects: Vec<[f64; 4]> = m["rects"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|r| {
                            let r = r.as_array()?;
                            let n = |i: usize| r.get(i).and_then(Value::as_f64);
                            Some([n(0)?, n(1)?, n(2)?, n(3)?])
                        })
                        .collect()
                })
                .unwrap_or_default();
            pointer.set_rects(rects.clone());
            set_hits(&mut web, rects, window.scale_factor());
        } else {
            msgs.0.push(m);
        }
    }
}

/// Where the page is UI (logical pixels: x, y, width, height from the top left).
fn set_hits(web: &mut Web, rects: Vec<[f64; 4]>, scale: f32) {
    #[cfg(target_os = "macos")]
    {
        let _ = (&web, scale);
        mac::set_hits(rects);
    }
    #[cfg(windows)]
    if let Some(host) = &web.host {
        host.set_hits(&rects, scale as f64);
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (web, rects, scale);
}

/// Send this frame's messages to the page.
fn flush(web: NonSend<Web>, mut out: ResMut<WebOut>) {
    let Some(view) = &web.view else {
        if web.failed {
            out.msgs.clear();
        }
        return;
    };
    match out.keys.take() {
        Some(true) => {
            let _ = view.focus();
        }
        Some(false) => {
            #[cfg(target_os = "macos")]
            if let Some(host) = &web.host {
                host.focus_world();
            }
            #[cfg(not(target_os = "macos"))]
            let _ = view.focus_parent();
        }
        None => {}
    }
    for m in out.msgs.drain(..) {
        let js = format!("window.forge.receive({m})");
        if let Err(e) = view.evaluate_script(&js) {
            warn!("forge web: couldn't send a message: {e}");
        }
    }
}
