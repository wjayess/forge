//! The minimap window (M): a map's minimap tiles (`textures\Minimap\`, named through
//! `md5translate.trs`, 256 px per ADT tile), north up, with drag to pan, the wheel to zoom and a
//! click to jump there (landing just above the ground).
//!
//! The map dropdown only changes what the window shows; nothing moves until you click on the map.
//! A map with no minimap tiles (a single-building dungeon) shows a "🎯 Entrance" button per
//! entrance instead, from VMaNGOS' `areatrigger_teleport` ([`crate::db::Entrance`]). The window
//! also holds the `.go xyz` paste box.
//!
//! It always reopens on the map you're on, centred on you, zoomed to about the 3×3 tiles around.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts, EguiTextureHandle};

use benilla_assets::{AssetSet, LockRecover, MapCatalogRes, WorldAssets};
use benilla_formats::{load_minimap_translate, MinimapTranslate};

use crate::camera::UiCapture;
use crate::db::Db;
use crate::nav::{MapList, NavReadout, Teleport, TeleportView};

pub struct MinimapPlugin;

impl Plugin for MinimapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Minimap>()
            .add_systems(Startup, load_translate.after(AssetSet::Open))
            .add_systems(Update, toggle);
    }
}

/// Yards per ADT tile (and per minimap tile).
const TILE: f32 = 533.333_3;
/// Half the 64-tile grid, in yards: the world origin's offset from the grid's corner.
const HALF_GRID: f32 = 32.0 * TILE;
/// The zoom it opens at, in screen points per yard: about three tiles across the canvas.
const OPEN_SCALE: f32 = 0.36;
const MIN_SCALE: f32 = 0.015;
const MAX_SCALE: f32 = 4.0;
/// Eastern Kingdoms and Kalimdor: `areatrigger_teleport` rows targeting them are exits.
const CONTINENTS: [u32; 2] = [0, 1];
const OCEAN: egui::Color32 = egui::Color32::from_rgb(18, 26, 38);

/// `md5translate.trs`, read once at startup.
#[derive(Resource)]
struct Translate(Option<MinimapTranslate>);

/// The window's state.
#[derive(Resource)]
pub struct Minimap {
    pub open: bool,
    /// Whether the open was just requested, so the view resets to the current map and position.
    reset: bool,
    /// The map shown, which isn't necessarily the one you're on.
    view_map: u32,
    /// The canvas centre in grid yards (`u` east from the grid's west edge, `v` south from its
    /// north edge).
    center: egui::Vec2,
    /// Screen points per yard.
    scale: f32,
    paste_go: String,
    message: Option<String>,
    /// The view map's tiles: `(map, tile (x, y) → hashed file)`.
    tiles: Option<(u32, HashMap<(u32, u32), String>)>,
    /// Loaded tile images by hashed file, and their egui ids.
    cache: HashMap<String, (Handle<Image>, egui::TextureId)>,
}

impl Default for Minimap {
    fn default() -> Self {
        Self {
            open: false,
            reset: true,
            view_map: 0,
            center: egui::Vec2::ZERO,
            scale: OPEN_SCALE,
            paste_go: String::new(),
            message: None,
            tiles: None,
            cache: HashMap::new(),
        }
    }
}

impl Minimap {
    /// Open or close the window; opening resets the view.
    pub fn set_open(&mut self, open: bool) {
        if open && !self.open {
            self.reset = true;
        }
        self.open = open;
    }
}

/// WoW `(x, y)` → grid yards `(u, v)`: `u` grows east (WoW −Y), `v` south (WoW −X).
fn to_grid(x: f32, y: f32) -> egui::Vec2 {
    egui::vec2(HALF_GRID - y, HALF_GRID - x)
}

/// Grid yards → WoW `(x, y)`.
fn from_grid(g: egui::Vec2) -> (f32, f32) {
    (HALF_GRID - g.y, HALF_GRID - g.x)
}

fn load_translate(mut commands: Commands, world_assets: Option<Res<WorldAssets>>) {
    let translate = world_assets.and_then(|w| {
        let mut chain = w.chain.lock_recover();
        load_minimap_translate(&mut chain)
            .map_err(|e| warn!("forge: md5translate.trs unavailable, no minimap tiles ({e:#})"))
            .ok()
    });
    commands.insert_resource(Translate(translate));
}

/// M opens and closes the window.
fn toggle(keys: Res<ButtonInput<KeyCode>>, capture: Res<UiCapture>, mut minimap: ResMut<Minimap>) {
    if !capture.keyboard && keys.just_pressed(KeyCode::KeyM) {
        let open = !minimap.open;
        minimap.set_open(open);
    }
}

/// The parts of the world the window reads and writes.
#[derive(bevy::ecs::system::SystemParam)]
pub struct MinimapParams<'w> {
    minimap: ResMut<'w, Minimap>,
    translate: Option<Res<'w, Translate>>,
    catalog: Option<Res<'w, MapCatalogRes>>,
    maps: Res<'w, MapList>,
    nav: Res<'w, NavReadout>,
    db: Res<'w, Db>,
    server: Res<'w, AssetServer>,
    teleport: MessageWriter<'w, Teleport>,
}

/// Draw the window, on the editor's egui pass.
pub fn draw_minimap(mut contexts: EguiContexts, mut p: MinimapParams) -> Result {
    if !p.minimap.open {
        // Closed: let go of the tile images.
        release_tiles(&mut contexts, &mut p.minimap);
        return Ok(());
    }
    let here = p.nav.map.unwrap_or(0);
    if p.minimap.reset {
        p.minimap.reset = false;
        p.minimap.view_map = here;
        p.minimap.center = to_grid(p.nav.pos[0], p.nav.pos[1]);
        p.minimap.scale = OPEN_SCALE;
        p.minimap.message = None;
    }
    let view_map = p.minimap.view_map;
    if p.minimap.tiles.as_ref().is_none_or(|(m, _)| *m != view_map) {
        release_tiles(&mut contexts, &mut p.minimap);
        let tiles = map_tiles(p.translate.as_deref(), p.catalog.as_deref(), view_map);
        p.minimap.tiles = Some((view_map, tiles));
    }

    let ctx = contexts.ctx_mut()?.clone();
    let mut open = !crate::esc::closes(&ctx, egui::Id::new("forge_minimap"));
    egui::Window::new("Minimap")
        .id(egui::Id::new("forge_minimap"))
        .open(&mut open)
        .default_size([640.0, 700.0])
        .min_size([320.0, 320.0])
        .resizable(true)
        .collapsible(false)
        .show(&ctx, |ui| {
            header(ui, &mut p, here);
            ui.separator();
            let has_tiles = p.minimap.tiles.as_ref().is_some_and(|(_, t)| !t.is_empty());
            entrances(ui, &mut p, has_tiles);
            if has_tiles {
                canvas(ui, &mut contexts, &mut p, here);
            }
        });
    if !open {
        p.minimap.set_open(false);
    }
    Ok(())
}

/// The map dropdown (view only), "Centre on me" and the `.go` paste box.
fn header(ui: &mut egui::Ui, p: &mut MinimapParams, here: u32) {
    ui.horizontal(|ui| {
        ui.label("Map");
        let name = |id: u32| {
            p.maps
                .0
                .iter()
                .find(|(m, _)| *m == id)
                .map(|(_, n)| n.clone())
                .unwrap_or_else(|| format!("map {id}"))
        };
        let mut view_map = p.minimap.view_map;
        egui::ComboBox::from_id_salt("minimap_map")
            .selected_text(format!("{view_map} · {}", name(view_map)))
            .width(280.0)
            .show_ui(ui, |ui| {
                for (id, n) in &p.maps.0 {
                    ui.selectable_value(&mut view_map, *id, format!("{id} · {n}"));
                }
            });
        if view_map != p.minimap.view_map {
            // Only the view changes; nothing moves until a click on the map.
            p.minimap.view_map = view_map;
            p.minimap.message = None;
            let tiles = map_tiles(p.translate.as_deref(), p.catalog.as_deref(), view_map);
            p.minimap.center = if view_map == here {
                to_grid(p.nav.pos[0], p.nav.pos[1])
            } else {
                tiles_centre(&tiles)
            };
            p.minimap.scale = if view_map == here {
                OPEN_SCALE
            } else {
                // Fit the whole map, within reason.
                fit_scale(&tiles, egui::vec2(600.0, 560.0))
            };
        }
        if ui
            .button("Centre on me")
            .on_hover_text("Show the map you're on, centred on you")
            .clicked()
        {
            p.minimap.reset = true;
        }
    });
    ui.horizontal(|ui| {
        let r = crate::tabbing::add(ui, egui::TextEdit::singleline(&mut p.minimap.paste_go)
                .hint_text("paste .go xyz x y z map")
                .desired_width(260.0),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Go").clicked() || enter {
            match crate::ui::parse_go(&p.minimap.paste_go) {
                Some((pos, map)) => {
                    p.minimap.message = None;
                    p.teleport.write(Teleport {
                        map: map.unwrap_or(here),
                        pos,
                        view: TeleportView::At,
                    });
                }
                None => {
                    p.minimap.message = Some("Couldn't read that: expected x y z [map].".into())
                }
            }
        }
    });
    if let Some(msg) = &p.minimap.message {
        ui.label(egui::RichText::new(msg).italics());
    }
}

/// The view map's entrances: the only way in to a map with no minimap, a shortcut otherwise.
fn entrances(ui: &mut egui::Ui, p: &mut MinimapParams, has_tiles: bool) {
    let view_map = p.minimap.view_map;
    let list: Vec<_> =
        p.db.entrances
            .iter()
            // Rows that land on a continent are instance exits, not entrances.
            .filter(|e| e.map == view_map && !CONTINENTS.contains(&e.map))
            .cloned()
            .collect();
    // One button per named entrance (Dire Maul lists some twice).
    let mut seen = HashSet::new();
    let list: Vec<_> = list
        .into_iter()
        .filter(|e| seen.insert(e.name.clone()))
        .collect();
    if !has_tiles {
        ui.add_space(8.0);
        ui.label("This map has no minimap: it is a single building.");
        ui.add_space(4.0);
    }
    if list.is_empty() {
        if !has_tiles {
            let why = if p.db.is_connected() {
                "No entrance for it in areatrigger_teleport."
            } else {
                "Connect to the database to find its entrance."
            };
            ui.label(egui::RichText::new(why).weak());
        }
        return;
    }
    let several = list.len() > 1;
    ui.horizontal_wrapped(|ui| {
        for e in &list {
            let label = if several && !e.name.is_empty() {
                // "Uldaman - Back Entrance" → "Back Entrance".
                let part = e
                    .name
                    .rsplit_once(" - ")
                    .map_or(e.name.as_str(), |(_, p)| p);
                format!("🎯 {part}")
            } else {
                "🎯 Entrance".to_string()
            };
            let hover = format!(
                "{}  ({:.1}, {:.1}, {:.1})",
                e.name, e.pos[0], e.pos[1], e.pos[2]
            );
            if ui.button(label).on_hover_text(hover).clicked() {
                p.teleport.write(Teleport {
                    map: e.map,
                    pos: e.pos,
                    view: TeleportView::At,
                });
            }
        }
    });
    if has_tiles {
        ui.separator();
    }
}

/// The map itself: tiles, your position and facing, drag, zoom and click to jump.
fn canvas(ui: &mut egui::Ui, contexts: &mut EguiContexts, p: &mut MinimapParams, here: u32) {
    let size = ui.available_size().max(egui::vec2(200.0, 200.0));
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, OCEAN);

    // Zoom about the pointer, pan by dragging.
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            let old = p.minimap.scale;
            let new = (old * (scroll * 0.003).exp()).clamp(MIN_SCALE, MAX_SCALE);
            if let Some(pointer) = response.hover_pos() {
                let off = pointer - rect.center();
                // Keep the point under the pointer still.
                p.minimap.center += off / old - off / new;
            }
            p.minimap.scale = new;
        }
    }
    if response.dragged() {
        let scale = p.minimap.scale;
        p.minimap.center -= response.drag_delta() / scale;
    }

    let scale = p.minimap.scale;
    let center = p.minimap.center;
    let to_screen = |g: egui::Vec2| rect.center() + (g - center) * scale;
    let to_grid_pt = |s: egui::Pos2| center + (s - rect.center()) / scale;

    // The tiles in view.
    let lo = to_grid_pt(rect.min);
    let hi = to_grid_pt(rect.max);
    let range = |a: f32, b: f32| {
        let first = (a / TILE).floor().clamp(0.0, 63.0) as u32;
        let last = (b / TILE).floor().clamp(0.0, 63.0) as u32;
        first..=last
    };
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let mut wanted = HashSet::new();
    let tiles = p.minimap.tiles.take();
    if let Some((_, tiles)) = &tiles {
        for ty in range(lo.y, hi.y) {
            for tx in range(lo.x, hi.x) {
                let Some(file) = tiles.get(&(tx, ty)) else {
                    continue;
                };
                wanted.insert(file.clone());
                let entry = p.minimap.cache.entry(file.clone()).or_insert_with(|| {
                    let handle = p
                        .server
                        .load::<Image>(format!("mpq://textures/Minimap/{file}"));
                    let id = contexts.add_image(EguiTextureHandle::Strong(handle.clone()));
                    (handle, id)
                });
                if !p.server.is_loaded_with_dependencies(&entry.0) {
                    continue;
                }
                let min = to_screen(egui::vec2(tx as f32 * TILE, ty as f32 * TILE));
                let tile_rect = egui::Rect::from_min_size(min, egui::vec2(TILE, TILE) * scale);
                painter.image(entry.1, tile_rect, uv, egui::Color32::WHITE);
            }
        }
    }
    p.minimap.tiles = tiles;

    // You: an arrow pointing where the camera faces, when this is your map.
    if p.minimap.view_map == here {
        let at = to_screen(to_grid(p.nav.pos[0], p.nav.pos[1]));
        let f = p.nav.facing;
        let dir = egui::vec2(-f.sin(), -f.cos());
        let side = egui::vec2(-dir.y, dir.x);
        let tip = at + dir * 11.0;
        let points = vec![
            tip,
            at - dir * 6.0 + side * 7.0,
            at - dir * 2.0,
            at - dir * 6.0 - side * 7.0,
        ];
        painter.add(egui::Shape::convex_polygon(
            points,
            egui::Color32::from_rgb(255, 210, 60),
            egui::Stroke::new(1.5_f32, egui::Color32::BLACK),
        ));
    }

    // Where a click would land, and the click itself.
    if let Some(pointer) = response.hover_pos() {
        let (x, y) = from_grid(to_grid_pt(pointer));
        let text = format!("{x:.1}, {y:.1}");
        let at = rect.left_bottom() + egui::vec2(6.0, -6.0);
        let galley =
            painter.layout_no_wrap(text, egui::FontId::monospace(12.0), egui::Color32::WHITE);
        let bg = egui::Rect::from_min_size(at - egui::vec2(0.0, galley.size().y), galley.size())
            .expand(3.0);
        painter.rect_filled(bg, 3.0, egui::Color32::from_black_alpha(170));
        painter.galley(bg.min + egui::vec2(3.0, 3.0), galley, egui::Color32::WHITE);
    }
    if response.clicked() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let (x, y) = from_grid(to_grid_pt(pointer));
            p.teleport.write(Teleport {
                map: p.minimap.view_map,
                pos: [x, y, 0.0],
                view: TeleportView::Ground,
            });
        }
    }
    let response =
        response.on_hover_text_at_pointer("Click to go there · drag to move · wheel to zoom");
    let _ = response;

    // Let go of tiles well out of view, so a long pan doesn't keep the whole map loaded.
    if p.minimap.cache.len() > wanted.len() + 64 {
        let stale: Vec<String> = p
            .minimap
            .cache
            .keys()
            .filter(|k| !wanted.contains(*k))
            .cloned()
            .collect();
        for k in stale {
            if let Some((handle, _)) = p.minimap.cache.remove(&k) {
                contexts.remove_image(&handle);
            }
        }
    }
}

/// Drop every cached tile image.
fn release_tiles(contexts: &mut EguiContexts, minimap: &mut Minimap) {
    for (_, (handle, _)) in minimap.cache.drain() {
        contexts.remove_image(&handle);
    }
}

/// Every minimap tile `map` has, by ADT tile.
fn map_tiles(
    translate: Option<&Translate>,
    catalog: Option<&MapCatalogRes>,
    map: u32,
) -> HashMap<(u32, u32), String> {
    let mut out = HashMap::new();
    let (Some(Translate(Some(t))), Some(dir)) =
        (translate, catalog.and_then(|c| c.0.directory(map)))
    else {
        return out;
    };
    for x in 0..64 {
        for y in 0..64 {
            if let Some(file) = t.tile(dir, x, y) {
                out.insert((x, y), file.to_string());
            }
        }
    }
    out
}

/// The grid bounds of a map's tiles, in yards.
fn tiles_bounds(tiles: &HashMap<(u32, u32), String>) -> Option<egui::Rect> {
    let mut it = tiles.keys();
    let &(x0, y0) = it.next()?;
    let mut r = egui::Rect::from_min_max(
        egui::pos2(x0 as f32, y0 as f32),
        egui::pos2(x0 as f32 + 1.0, y0 as f32 + 1.0),
    );
    for &(x, y) in it {
        r.extend_with(egui::pos2(x as f32, y as f32));
        r.extend_with(egui::pos2(x as f32 + 1.0, y as f32 + 1.0));
    }
    Some(egui::Rect::from_min_max(
        (r.min.to_vec2() * TILE).to_pos2(),
        (r.max.to_vec2() * TILE).to_pos2(),
    ))
}

fn tiles_centre(tiles: &HashMap<(u32, u32), String>) -> egui::Vec2 {
    tiles_bounds(tiles).map_or(egui::vec2(HALF_GRID, HALF_GRID), |r| r.center().to_vec2())
}

/// The zoom that fits the whole map in `view` points.
fn fit_scale(tiles: &HashMap<(u32, u32), String>, view: egui::Vec2) -> f32 {
    tiles_bounds(tiles).map_or(OPEN_SCALE, |r| {
        (view.x / r.width())
            .min(view.y / r.height())
            .clamp(MIN_SCALE, MAX_SCALE)
    })
}
