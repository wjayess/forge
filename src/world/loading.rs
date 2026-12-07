//! The loading screen, the game's own (benilla's `loading_screen.rs`): the map's art from
//! `Map.dbc` → `LoadingScreens.dbc`, drawn 4:3 and centred with black bars, under the 1.12 bar
//! (`Loading-BarBorder`/`Loading-BarFill` at the reference's fractions). The page draws it
//! (`ui/src/shell/loading.tsx`, topic `loading`; the pictures come through
//! [`crate::web`]'s `/tex`); forge decides when it is up, and keeps a black cover of its own
//! under the page meanwhile.
//!
//! It covers startup, map changes and far jumps ([`Loading::raise`] from [`crate::world::nav`]), and
//! takes all input while up. It clears once the scene around the eye is presentable, a jump that
//! is landing on the ground has landed, the map's spawns are in and the nearby models are placed,
//! for a few frames running; or after [`TIMEOUT`] regardless.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::CameraOutputMode;
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;

use benilla_assets::{AssetSet, LockRecover, MapCatalogRes, WorldAssets};
use benilla_formats::{load_loading_screens, LoadingScreenCatalog};
use benilla_world::terrain_stream::WorldLoadProgress;
use benilla_world::world_map::CurrentMap;

use crate::db::Db;
use crate::world::spawns::SpawnStore;

pub struct LoadingPlugin;

impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Loading>()
            .add_systems(Startup, (load_art.after(AssetSet::Open), spawn_cover))
            .add_systems(Update, (clear_when_ready.after(crate::world::models::ModelsSet), show_cover, tell_page).chain());
    }
}

/// Never cover for less than this (seconds), so a quick load doesn't flash.
const MIN_UP: f64 = 0.4;
/// Clear regardless after this long (seconds), so nothing can hang the editor.
const TIMEOUT: f64 = 30.0;
/// Consecutive ready frames before the clear, against a one-frame ready reading after a jump.
const READY_FRAMES: u32 = 3;

/// Whether the screen is up, and since when (seconds of real time).
#[derive(Resource)]
pub struct Loading {
    pub active: bool,
    /// forge is waiting on its start menu ([`crate::startup::setup`]): there is no world to load yet,
    /// so the screen is down and only the black cover is up, under the page.
    pub held: bool,
    since: Option<f64>,
    ready_frames: u32,
}

impl Default for Loading {
    /// Up from the start: the first load is startup.
    fn default() -> Self {
        Self {
            active: true,
            held: false,
            since: None,
            ready_frames: 0,
        }
    }
}

impl Loading {
    /// Waiting on the start menu: nothing loads until [`Loading::start`].
    pub fn held() -> Self {
        Self { active: false, held: true, ..Default::default() }
    }

    /// The start menu is done: the first load begins.
    pub fn start(&mut self) {
        self.held = false;
        self.raise();
    }

    /// Put the screen up for a new load (not while forge waits on its start menu).
    pub fn raise(&mut self) {
        if self.held {
            return;
        }
        self.active = true;
        self.since = None;
        self.ready_frames = 0;
    }
}

/// `LoadingScreens.dbc`.
#[derive(Resource)]
pub struct LoadingArt {
    catalog: Option<LoadingScreenCatalog>,
}

fn load_art(mut commands: Commands, world_assets: Option<Res<WorldAssets>>) {
    let catalog = world_assets.and_then(|w| {
        let mut chain = w.chain.lock_recover();
        load_loading_screens(&mut chain)
            .map_err(|e| {
                warn!("forge: LoadingScreens.dbc unavailable, plain loading screen ({e:#})")
            })
            .ok()
    });
    commands.insert_resource(LoadingArt { catalog });
}

/// Clear the screen once everything around the eye is in.
#[allow(clippy::too_many_arguments)]
fn clear_when_ready(
    time: Res<Time<Real>>,
    mut loading: ResMut<Loading>,
    progress: Option<Res<WorldLoadProgress>>,
    landing: Option<Res<crate::world::nav::PendingGround>>,
    store: Res<SpawnStore>,
    settled: Res<crate::world::models::ModelsSettled>,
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

/// The picture the page shows for `map`: its `Map.dbc` → `LoadingScreens.dbc` art, as the
/// MPQs name it.
fn art_path(art: &LoadingArt, maps: Option<&MapCatalogRes>, map: u32) -> Option<String> {
    let id = maps?.0.loading_screen_id(map)?;
    art.catalog.as_ref()?.path(id).map(|p| p.replace('\\', "/"))
}

/// Tell the page: topic `loading` = `{active, art, fraction}` (the page draws the screen).
#[allow(clippy::too_many_arguments)]
fn tell_page(
    mut topics: Local<crate::web::Topics>,
    loading: Res<Loading>,
    art: Option<Res<LoadingArt>>,
    maps: Option<Res<MapCatalogRes>>,
    current: Option<Res<CurrentMap>>,
    progress: Option<Res<WorldLoadProgress>>,
    msgs: Res<crate::web::WebMsgs>,
    mut out: ResMut<crate::web::WebOut>,
) {
    topics.begin(&msgs);
    let value = if loading.active {
        let map = current.map(|c| c.0).unwrap_or(0);
        let fraction = progress.map_or(0.0, |p| p.fraction()).clamp(0.0, 1.0);
        serde_json::json!({
            "active": true,
            "art": art.as_deref().and_then(|a| art_path(a, maps.as_deref(), map)),
            // In hundredths: the bar doesn't need more, and the page isn't told every frame.
            "fraction": (fraction * 100.0).round() / 100.0,
        })
    } else {
        serde_json::json!({ "active": false })
    };
    topics.set(&mut out, "loading", value);
}

/// Marks the black cover.
#[derive(Component)]
struct Cover;

/// A black cover over the world, under the page: forge's own, so the world never shows for
/// the frames between a load starting (or ending) and the page drawing (or dropping) its
/// loading screen, nor at startup before the page is up.
fn spawn_cover(mut commands: Commands) {
    let cam = commands
        .spawn((
            Name::new("forge loading cover camera"),
            Camera2d,
            bevy::render::view::Msaa::Off,
            RenderLayers::none(),
            Camera {
                order: 1,
                output_mode: CameraOutputMode::Write {
                    blend_state: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    clear_color: ClearColorConfig::None,
                },
                clear_color: ClearColorConfig::Custom(Color::NONE),
                msaa_writeback: bevy::camera::MsaaWriteback::Off,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        Name::new("forge loading cover"),
        Cover,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(Color::BLACK),
        UiTargetCamera(cam),
    ));
}

fn show_cover(loading: Res<Loading>, mut cover: Query<&mut Node, With<Cover>>) {
    let want = if loading.active || loading.held { Display::Flex } else { Display::None };
    for mut node in &mut cover {
        if node.display != want {
            node.display = want;
        }
    }
}
