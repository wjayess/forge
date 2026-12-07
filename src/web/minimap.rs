//! The page's minimap (`ui/src/shell/minimap.tsx`, M): a map's minimap tiles
//! (`textures\Minimap\`, named through `md5translate.trs`, 256 px per ADT tile), north up; the
//! page draws them ([`super::tex`] serves the pictures), pans and zooms, and asks forge to jump.
//!
//! **The overview.** Seen from far up a continent is over a thousand tiles, far too many to
//! ask for one by one. So forge stitches each map into one small picture ([`Overviews`]:
//! [`OVERVIEW_PX`] px a tile, `<forge>/minimap/<map>`), on threads of its own: the camera's
//! map as soon as it is known (behind the loading screen), any other when first asked for.
//! They are kept in memory (Kalimdor's is about 1,000 × 1,500 px), so the minimap shows whole
//! the moment it opens, and the page asks for sharp tiles only where it is zoomed in.
//!
//! The map dropdown only changes what the page shows; nothing moves until a click on the map.
//! A map with no minimap tiles (a single-building dungeon) gets a "🎯 Entrance" button per
//! entrance instead, from VMaNGOS' `areatrigger_teleport` ([`crate::db::Entrance`]).
//!
//! - M (while the world has the keyboard) → `{t: "minimap.toggle"}`;
//! - topic `minimap`: where the camera is (`{map, x, y, facing}`), kept current while the page
//!   shows the minimap (`{t: "minimap.watch", on}`);
//! - calls `minimap.maps` (every map), `minimap.tiles {map}` (its tiles as `[x, y, file]`,
//!   the `box` of tiles its overview covers and its entrances), `minimap.go {map, x, y}` (land
//!   on the ground there), `minimap.jump {map, pos}` (an entrance).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use serde_json::{json, Value};

use benilla_assets::{AssetSet, LockRecover, MapCatalogRes, WorldAssets};
use benilla_formats::{load_minimap_translate, MinimapTranslate};

use crate::world::camera::UiCapture;
use crate::db::Db;
use crate::world::nav::{MapList, NavReadout, Teleport, TeleportView};

use super::tex::{self, Archives};
use super::{Served, Topics, WebMsgs, WebOut};

/// Eastern Kingdoms and Kalimdor: `areatrigger_teleport` rows targeting them are exits.
const CONTINENTS: [u32; 2] = [0, 1];
/// Seconds between two pushes of where the camera is.
const HERE_EVERY: f64 = 0.1;

/// `md5translate.trs`, read once at startup.
#[derive(Resource)]
pub struct Translate(Option<MinimapTranslate>);

/// Pixels a map tile gets in its map's overview (the tiles themselves are 256).
const OVERVIEW_PX: u32 = 32;
/// Threads decoding the tiles of one overview.
const OVERVIEW_THREADS: usize = 3;

/// A minimap tile: its ADT tile and its file under `textures\Minimap\`.
type Tile = (u32, u32, String);
type Respond = Box<dyn FnOnce(wry::http::Response<Cow<'static, [u8]>>) + Send>;

#[derive(Default)]
struct OverviewState {
    /// Every map's tiles, known once the archives are open.
    tiles: HashMap<u32, Arc<Vec<Tile>>>,
    /// The overviews made, as PNGs.
    made: HashMap<u32, Arc<Vec<u8>>>,
    /// The maps being stitched, each with who waits for it.
    building: HashMap<u32, Vec<Respond>>,
}

/// Each map's overview picture, made once and kept. Shared with forge's protocol, which
/// answers `<forge>/minimap/<map>` from it.
#[derive(Clone, Default)]
pub struct Overviews(Arc<Mutex<OverviewState>>);

impl Overviews {
    /// `map`'s overview is wanted: it is stitched now unless it is made or under way, and
    /// `respond` (the page asking for it) is answered with it once it is there.
    pub fn want(&self, archives: &Archives, map: u32, respond: Option<Respond>) {
        let mut st = self.0.lock_recover();
        if let Some(png) = st.made.get(&map) {
            if let Some(respond) = respond {
                respond(tex::answer(200, "image/png", png.to_vec()));
            }
            return;
        }
        if let Some(waiting) = st.building.get_mut(&map) {
            waiting.extend(respond);
            return;
        }
        let Some(tiles) = st.tiles.get(&map).filter(|t| !t.is_empty()).cloned() else {
            if let Some(respond) = respond {
                respond(tex::answer(404, "text/plain", b"this map has no minimap".to_vec()));
            }
            return;
        };
        st.building.insert(map, respond.into_iter().collect());
        drop(st);
        let (state, archives) = (self.0.clone(), archives.clone());
        std::thread::spawn(move || {
            let made = stitch(&archives, &tiles).map(Arc::new);
            let mut st = state.lock_recover();
            let waiting = st.building.remove(&map).unwrap_or_default();
            if let Ok(png) = &made {
                st.made.insert(map, png.clone());
            }
            drop(st);
            for respond in waiting {
                respond(match &made {
                    Ok(png) => tex::answer(200, "image/png", png.to_vec()),
                    Err(e) => tex::answer(404, "text/plain", e.clone().into_bytes()),
                });
            }
        });
    }
}

/// The tiles an overview covers: `[x0, y0, x1, y1]`, the last two past the end.
fn bounds(tiles: &[Tile]) -> Option<[u32; 4]> {
    let first = tiles.first()?;
    Some(tiles.iter().fold([first.0, first.1, first.0 + 1, first.1 + 1], |b, t| {
        [b[0].min(t.0), b[1].min(t.1), b[2].max(t.0 + 1), b[3].max(t.1 + 1)]
    }))
}

/// Copy one tile's `side` × `side` pixels into the picture (`width` px wide) at `(left, top)`.
fn blit(picture: &mut [u8], width: u32, left: u32, top: u32, side: u32, rgba: &[u8]) {
    let row = (side * 4) as usize;
    for y in 0..side {
        let to = (((top + y) * width + left) * 4) as usize;
        let from = y as usize * row;
        picture[to..to + row].copy_from_slice(&rgba[from..from + row]);
    }
}

/// A map's tiles as one PNG, [`OVERVIEW_PX`] px each; where there is no tile it is see-through.
fn stitch(archives: &Archives, tiles: &[Tile]) -> Result<Vec<u8>, String> {
    let [x0, y0, x1, y1] = bounds(tiles).ok_or("this map has no minimap")?;
    let (w, h) = ((x1 - x0) * OVERVIEW_PX, (y1 - y0) * OVERVIEW_PX);
    let chain = tex::chain(archives)?;
    let small = |t: &Tile| {
        let (tw, th, rgba) = tex::rgba(&chain, &format!("textures\\Minimap\\{}", t.2), Some(OVERVIEW_PX)).ok()?;
        (tw == OVERVIEW_PX && th == OVERVIEW_PX).then_some((t.0, t.1, rgba))
    };
    let per = tiles.len().div_ceil(OVERVIEW_THREADS).max(1);
    let parts: Vec<Vec<(u32, u32, Vec<u8>)>> = std::thread::scope(|s| {
        let threads: Vec<_> = tiles.chunks(per).map(|some| s.spawn(|| some.iter().filter_map(small).collect())).collect();
        threads.into_iter().map(|t| t.join().unwrap_or_default()).collect()
    });
    let mut picture = vec![0u8; (w * h * 4) as usize];
    for (x, y, rgba) in parts.iter().flatten() {
        blit(&mut picture, w, (x - x0) * OVERVIEW_PX, (y - y0) * OVERVIEW_PX, OVERVIEW_PX, rgba);
    }
    tex::encode(w, h, &picture)
}

#[derive(Resource, Default)]
pub struct WebMinimap {
    topics: Topics,
    watched: bool,
    here_at: f64,
    /// Every map's tiles, read once the archives and `Map.dbc` are in.
    tiles: Option<HashMap<u32, Arc<Vec<Tile>>>>,
    /// The map whose overview was last asked for ahead of the page: the camera's.
    prepared: Option<u32>,
}

impl WebMinimap {
    /// The page is showing the minimap.
    pub fn open(&self) -> bool {
        self.watched
    }
}

pub fn load_translate(mut commands: Commands, world_assets: Option<Res<WorldAssets>>) {
    let translate = world_assets.and_then(|w| {
        let mut chain = w.chain.lock_recover();
        load_minimap_translate(&mut chain)
            .map_err(|e| warn!("forge: md5translate.trs unavailable, no minimap tiles ({e:#})"))
            .ok()
    });
    commands.insert_resource(Translate(translate));
}

pub fn add(app: &mut App) {
    app.init_resource::<WebMinimap>().add_systems(Startup, load_translate.after(AssetSet::Open)).add_systems(Update, prepare);
}

/// Every minimap tile `dir`'s map has, by ADT tile.
fn map_tiles(translate: &MinimapTranslate, dir: &str) -> Vec<Tile> {
    let mut out = Vec::new();
    for x in 0..64u32 {
        for y in 0..64u32 {
            if let Some(file) = translate.tile(dir, x, y) {
                out.push((x, y, file.to_string()));
            }
        }
    }
    out
}

/// Lists every map's tiles once the archives and `Map.dbc` are in, and has the overview of
/// the map the camera is on stitched before the minimap is opened on it.
fn prepare(
    mut st: ResMut<WebMinimap>,
    translate: Option<Res<Translate>>,
    catalog: Option<Res<MapCatalogRes>>,
    maps: Res<MapList>,
    nav: Res<NavReadout>,
    served: Res<Served>,
) {
    if st.tiles.is_none() {
        let (Some(translate), Some(catalog)) = (translate, catalog) else { return };
        if maps.0.is_empty() {
            return;
        }
        let tiles: HashMap<u32, Arc<Vec<Tile>>> = match &translate.0 {
            Some(t) => maps.0.iter().filter_map(|(id, _)| Some((*id, Arc::new(map_tiles(t, catalog.0.directory(*id)?))))).collect(),
            None => HashMap::new(),
        };
        served.minimaps.0.lock_recover().tiles = tiles.clone();
        st.tiles = Some(tiles);
    }
    if nav.map != st.prepared {
        st.prepared = nav.map;
        if let Some(map) = nav.map {
            served.minimaps.want(&served.archives, map, None);
        }
    }
}

/// `map`'s entrances as `[label, hover, x, y, z]`: one per name (Dire Maul lists some twice).
fn entrances(db: &Db, map: u32) -> Vec<Value> {
    let mut seen = HashSet::new();
    // Rows that land on a continent are instance exits, not entrances.
    let list: Vec<_> = db
        .entrances
        .iter()
        .filter(|e| e.map == map && !CONTINENTS.contains(&e.map) && seen.insert(e.name.clone()))
        .collect();
    let several = list.len() > 1;
    list.iter()
        .map(|e| {
            let label = if several && !e.name.is_empty() {
                // "Uldaman - Back Entrance" → "Back Entrance".
                e.name.rsplit_once(" - ").map_or(e.name.as_str(), |(_, p)| p)
            } else {
                "Entrance"
            };
            let hover = format!("{}  ({:.1}, {:.1}, {:.1})", e.name, e.pos[0], e.pos[1], e.pos[2]);
            json!([label, hover, e.pos[0], e.pos[1], e.pos[2]])
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn drive(
    mut st: ResMut<WebMinimap>,
    keys: Res<ButtonInput<KeyCode>>,
    capture: Res<UiCapture>,
    (maps, nav, db): (Res<MapList>, Res<NavReadout>, Res<Db>),
    time: Res<Time<Real>>,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
    mut teleport: MessageWriter<Teleport>,
) {
    let st = &mut *st;
    st.topics.begin(&msgs);
    if msgs.ready() {
        st.watched = false;
    }
    for m in msgs.of("minimap.watch") {
        st.watched = m["on"].as_bool().unwrap_or(false);
    }
    // M opens and closes it.
    let held = |k: &[KeyCode]| keys.any_pressed(k.iter().copied());
    let chord = held(&[KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::SuperLeft, KeyCode::SuperRight, KeyCode::AltLeft, KeyCode::AltRight]);
    if !capture.keyboard && !chord && keys.just_pressed(KeyCode::KeyM) {
        out.msgs.push(json!({ "t": "minimap.toggle" }));
    }
    for c in msgs.calls("minimap.") {
        let num = |k: &str| c.args[k].as_f64().map(|v| v as f32);
        let map = c.args["map"].as_u64().map(|m| m as u32);
        let result: Result<Value, String> = match (c.name, map) {
            ("minimap.maps", _) => Ok(maps.0.iter().map(|(id, name)| json!([id, name])).collect()),
            ("minimap.tiles", Some(map)) => {
                let tiles = st.tiles.as_ref().and_then(|t| t.get(&map));
                Ok(json!({
                    "tiles": tiles.map(|t| t.iter().map(|(x, y, file)| json!([x, y, file])).collect::<Vec<_>>()).unwrap_or_default(),
                    "box": tiles.and_then(|t| bounds(t)),
                    "entrances": entrances(&db, map),
                    "connected": db.is_connected(),
                }))
            }
            ("minimap.go", Some(map)) => match (num("x"), num("y")) {
                (Some(x), Some(y)) => {
                    teleport.write(Teleport { map, pos: [x, y, 0.0], view: TeleportView::Ground });
                    Ok(Value::Null)
                }
                _ => Err("where?".into()),
            },
            ("minimap.jump", Some(map)) => {
                let p = |i: usize| c.args["pos"].get(i).and_then(Value::as_f64).map(|v| v as f32);
                match (p(0), p(1), p(2)) {
                    (Some(x), Some(y), Some(z)) => {
                        teleport.write(Teleport { map, pos: [x, y, z], view: TeleportView::At });
                        Ok(Value::Null)
                    }
                    _ => Err("where?".into()),
                }
            }
            (other, _) => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result);
    }
    let now = time.elapsed_secs_f64();
    if st.watched && now - st.here_at >= HERE_EVERY {
        st.here_at = now;
        let round = |v: f32| (v * 10.0).round() / 10.0;
        st.topics.set(
            &mut out,
            "minimap",
            json!({ "map": nav.map.unwrap_or(0), "x": round(nav.pos[0]), "y": round(nav.pos[1]), "facing": (nav.facing * 100.0).round() / 100.0 }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overview_covers_its_tiles_and_no_more() {
        let tile = |x, y| (x, y, String::new());
        assert_eq!(bounds(&[]), None);
        assert_eq!(bounds(&[tile(30, 40)]), Some([30, 40, 31, 41]));
        assert_eq!(bounds(&[tile(30, 40), tile(28, 44), tile(33, 41)]), Some([28, 40, 34, 45]));
    }

    #[test]
    fn a_tile_lands_in_its_own_square() {
        // A 4 × 4 picture of four 2 × 2 tiles: the bottom right one is filled with 7.
        let mut picture = vec![0u8; 4 * 4 * 4];
        blit(&mut picture, 4, 2, 2, 2, &[7; 2 * 2 * 4]);
        let px = |x: usize, y: usize| picture[(y * 4 + x) * 4];
        assert_eq!([px(1, 1), px(2, 1), px(1, 2), px(2, 2), px(3, 3)], [0, 0, 0, 7, 7]);
        assert_eq!(picture.iter().filter(|v| **v == 7).count(), 16);
    }
}
