//! The loading screen, the game's own (benilla's `loading_screen.rs`): the map's art from
//! `Map.dbc` → `LoadingScreens.dbc`, drawn 4:3 and centred with black bars, under the 1.12 bar
//! (`Loading-BarBorder`/`Loading-BarFill` at the reference's fractions).
//!
//! It covers startup, map changes and far jumps ([`Loading::raise`] from [`crate::nav`]), and
//! takes all input while up. It clears once the scene around the eye is presentable, a jump that
//! is landing on the ground has landed, the map's spawns are in and the nearby models are placed,
//! for a few frames running; or after [`TIMEOUT`] regardless.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts, EguiTextureHandle};

use benilla_assets::{AssetSet, LockRecover, MapCatalogRes, WorldAssets};
use benilla_formats::{load_loading_screens, LoadingScreenCatalog};
use benilla_world::terrain_stream::WorldLoadProgress;
use benilla_world::world_map::CurrentMap;

use crate::db::Db;
use crate::spawns::SpawnStore;

pub struct LoadingPlugin;

impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Loading>()
            .add_systems(Startup, load_art.after(AssetSet::Open))
            .add_systems(Update, clear_when_ready.after(crate::models::ModelsSet));
    }
}

/// Never cover for less than this (seconds), so a quick load doesn't flash.
const MIN_UP: f64 = 0.4;
/// Clear regardless after this long (seconds), so nothing can hang the editor.
const TIMEOUT: f64 = 30.0;
/// Consecutive ready frames before the clear, against a one-frame ready reading after a jump.
const READY_FRAMES: u32 = 3;

// The bar, as viewport fractions of the 4:3 picture, `bottom` measured up from its bottom edge.
const BORDER_LEFT: f32 = 0.200;
const BORDER_WIDTH: f32 = 0.600;
const BORDER_BOTTOM: f32 = 0.050;
const BORDER_HEIGHT: f32 = 0.050;
const FILL_LEFT: f32 = 0.2375;
const FILL_BOTTOM: f32 = 0.0625;
const FILL_HEIGHT: f32 = 0.025;
const FILL_MAX_WIDTH: f32 = 0.525;

/// Whether the screen is up, and since when (seconds of real time).
#[derive(Resource)]
pub struct Loading {
    pub active: bool,
    since: Option<f64>,
    ready_frames: u32,
}

impl Default for Loading {
    /// Up from the start: the first load is startup.
    fn default() -> Self {
        Self {
            active: true,
            since: None,
            ready_frames: 0,
        }
    }
}

impl Loading {
    /// Put the screen up for a new load.
    pub fn raise(&mut self) {
        self.active = true;
        self.since = None;
        self.ready_frames = 0;
    }
}

/// `LoadingScreens.dbc` and the bar's two textures.
#[derive(Resource)]
pub struct LoadingArt {
    catalog: Option<LoadingScreenCatalog>,
    border: Handle<Image>,
    fill: Handle<Image>,
    /// The current backdrop: the map it is for and its image.
    backdrop: Option<(u32, Option<Handle<Image>>)>,
}

/// An MPQ path as an asset URL.
fn mpq_url(path: &str) -> String {
    format!("mpq://{}", path.replace('\\', "/"))
}

fn load_art(
    mut commands: Commands,
    world_assets: Option<Res<WorldAssets>>,
    server: Res<AssetServer>,
) {
    let catalog = world_assets.and_then(|w| {
        let mut chain = w.chain.lock_recover();
        load_loading_screens(&mut chain)
            .map_err(|e| {
                warn!("forge: LoadingScreens.dbc unavailable, plain loading screen ({e:#})")
            })
            .ok()
    });
    commands.insert_resource(LoadingArt {
        catalog,
        border: server.load(mpq_url(
            "Interface\\Glues\\LoadingBar\\Loading-BarBorder.blp",
        )),
        fill: server.load(mpq_url("Interface\\Glues\\LoadingBar\\Loading-BarFill.blp")),
        backdrop: None,
    });
}

/// Clear the screen once everything around the eye is in.
#[allow(clippy::too_many_arguments)]
fn clear_when_ready(
    time: Res<Time<Real>>,
    mut loading: ResMut<Loading>,
    progress: Option<Res<WorldLoadProgress>>,
    landing: Option<Res<crate::nav::PendingGround>>,
    store: Res<SpawnStore>,
    settled: Res<crate::models::ModelsSettled>,
    db: Res<Db>,
    current: Option<Res<CurrentMap>>,
) {
    if !loading.active {
        return;
    }
    let now = time.elapsed_secs_f64();
    let since = *loading.since.get_or_insert(now);
    let up = now - since;
    if up > TIMEOUT {
        warn!("forge: loading took over {TIMEOUT} s; showing the world anyway");
        loading.active = false;
        return;
    }
    let scene = progress.is_some_and(|p| p.presentable());
    // With a database, wait for this map's spawns and the models around the eye; while it is
    // still connecting, wait for it.
    let connecting = matches!(db.state, crate::db::DbState::Connecting);
    let spawns = !connecting
        && (!db.is_connected()
            || (store.loading.is_none() && store.map == current.map(|c| c.0) && settled.0));
    let ready = scene && landing.is_none() && spawns;
    loading.ready_frames = if ready { loading.ready_frames + 1 } else { 0 };
    if up >= MIN_UP && loading.ready_frames >= READY_FRAMES {
        loading.active = false;
    }
}

/// Draw the screen over everything, on the editor's egui pass.
pub fn draw_loading(
    mut contexts: EguiContexts,
    loading: Res<Loading>,
    art: Option<ResMut<LoadingArt>>,
    maps: Option<Res<MapCatalogRes>>,
    current: Option<Res<CurrentMap>>,
    progress: Option<Res<WorldLoadProgress>>,
    server: Res<AssetServer>,
) -> Result {
    if !loading.active {
        return Ok(());
    }
    let Some(mut art) = art else { return Ok(()) };
    let map = current.map(|c| c.0).unwrap_or(0);
    // The map's backdrop, looked up once per map.
    if art.backdrop.as_ref().is_none_or(|(m, _)| *m != map) {
        let image = maps
            .as_ref()
            .and_then(|m| m.0.loading_screen_id(map))
            .and_then(|id| art.catalog.as_ref()?.path(id).map(mpq_url))
            .map(|url| server.load::<Image>(url));
        art.backdrop = Some((map, image));
    }
    let backdrop = art.backdrop.as_ref().and_then(|(_, h)| h.clone());
    let backdrop = backdrop.map(|h| contexts.add_image(EguiTextureHandle::Strong(h)));
    let border = contexts.add_image(EguiTextureHandle::Strong(art.border.clone()));
    let fill = contexts.add_image(EguiTextureHandle::Strong(art.fill.clone()));
    let fraction = progress.map_or(0.0, |p| p.fraction()).clamp(0.0, 1.0);

    let ctx = contexts.ctx_mut()?;
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::new("forge_loading"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            // Swallow the pointer: nothing under the screen can be clicked.
            ui.allocate_rect(screen, egui::Sense::click_and_drag());
            let painter = ui.painter();
            painter.rect_filled(screen, 0.0, egui::Color32::BLACK);
            // The picture is authored 4:3: fit it, centred, with black bars.
            let pic = fit_4_3(screen);
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            if let Some(tex) = backdrop {
                painter.image(tex, pic, uv, egui::Color32::WHITE);
            }
            let frac_rect = |left: f32, bottom: f32, width: f32, height: f32| {
                egui::Rect::from_min_size(
                    egui::pos2(
                        pic.min.x + left * pic.width(),
                        pic.max.y - (bottom + height) * pic.height(),
                    ),
                    egui::vec2(width * pic.width(), height * pic.height()),
                )
            };
            painter.image(
                fill,
                frac_rect(
                    FILL_LEFT,
                    FILL_BOTTOM,
                    FILL_MAX_WIDTH * fraction,
                    FILL_HEIGHT,
                ),
                uv,
                egui::Color32::WHITE,
            );
            painter.image(
                border,
                frac_rect(BORDER_LEFT, BORDER_BOTTOM, BORDER_WIDTH, BORDER_HEIGHT),
                uv,
                egui::Color32::WHITE,
            );
        });
    Ok(())
}

/// The largest centred 4:3 rectangle inside `screen`.
fn fit_4_3(screen: egui::Rect) -> egui::Rect {
    let (w, h) = (screen.width(), screen.height());
    let size = if w / h > 4.0 / 3.0 {
        egui::vec2(h * 4.0 / 3.0, h)
    } else {
        egui::vec2(w, w * 3.0 / 4.0)
    };
    egui::Rect::from_center_size(screen.center(), size)
}
