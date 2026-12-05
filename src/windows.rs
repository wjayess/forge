//! forge's windows (Jacob's rules): fixed in the middle of the view, never dragged or resized,
//! and one at a time. Opening one closes the one that was open; an editor with unsaved changes
//! asks first (Save / Keep editing / Revert), and the new window opens only after Save or Revert.
//!
//! Each window keeps its own `show`/`open` flag; [`one_at_a_time`] watches them all. The minimap
//! (a tool kept open beside the world) and small prompts aren't part of this.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::egui;

use crate::db::Db;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Win {
    Quests,
    Creatures,
    Gameobjects,
    Items,
    Displays,
    History,
    Publish,
    Servers,
    Sandbox,
    AddSpawn,
    Database,
    Settings,
    FindSpawn,
}

const ALL: [Win; 13] = [
    Win::Quests,
    Win::Creatures,
    Win::Gameobjects,
    Win::Items,
    Win::Displays,
    Win::History,
    Win::Publish,
    Win::Servers,
    Win::Sandbox,
    Win::AddSpawn,
    Win::Database,
    Win::Settings,
    Win::FindSpawn,
];

/// The window that is open.
#[derive(Resource, Default)]
pub struct Windows {
    current: Option<Win>,
}

/// Every window's flag.
#[derive(SystemParam)]
pub struct Flags<'w> {
    edit: ResMut<'w, crate::editing::EditUi>,
    publish: ResMut<'w, crate::publish::PublishUi>,
    realm: ResMut<'w, crate::testrealm::TestRealm>,
    ui: ResMut<'w, crate::ui::UiState>,
    quests: ResMut<'w, crate::quest_editor::QuestEditor>,
    creatures: ResMut<'w, crate::creature_editor::CreatureEditor>,
    gos: ResMut<'w, crate::go_editor::GoEditor>,
    items: ResMut<'w, crate::item_editor::ItemEditor>,
    displays: ResMut<'w, crate::display_editor::DisplayEditor>,
}

impl Flags<'_> {
    fn get(&self, w: Win) -> bool {
        match w {
            Win::Quests => self.quests.open,
            Win::Creatures => self.creatures.open,
            Win::Gameobjects => self.gos.open,
            Win::Items => self.items.open,
            Win::Displays => self.displays.open,
            Win::History => self.edit.show_history,
            Win::Publish => self.publish.show || self.edit.show_publish,
            Win::Servers => self.realm.show,
            Win::Sandbox => self.edit.show_sandbox,
            Win::AddSpawn => self.edit.show_add,
            Win::Database => self.ui.show_db_window,
            Win::Settings => self.ui.show_settings,
            Win::FindSpawn => self.ui.show_find,
        }
    }

    fn set(&mut self, w: Win, on: bool) {
        match w {
            // The quest editor closes through its own leave (it may ask first).
            Win::Quests => self.quests.open = on,
            Win::Creatures => self.creatures.open = on,
            Win::Gameobjects => self.gos.open = on,
            Win::Items => self.items.open = on,
            Win::Displays => self.displays.open = on,
            Win::History => self.edit.show_history = on,
            Win::Publish => {
                self.publish.show = on;
                self.edit.show_publish = on;
            }
            Win::Servers => self.realm.show = on,
            Win::Sandbox => self.edit.show_sandbox = on,
            Win::AddSpawn => self.edit.show_add = on,
            Win::Database => self.ui.show_db_window = on,
            Win::Settings => self.ui.show_settings = on,
            Win::FindSpawn => self.ui.show_find = on,
        }
    }
}

/// Keep one window open: a newly opened one closes the other (asking first for an editor with
/// unsaved changes). Runs on the egui pass right after the menu bar.
pub fn one_at_a_time(mut windows: ResMut<Windows>, mut f: Flags, mut db: ResMut<Db>) {
    // An editor let go (saved or reverted): open what was asked for.
    if let Some(w) = f
        .quests
        .then_open
        .take()
        .or_else(|| f.creatures.then_open.take())
        .or_else(|| f.gos.then_open.take())
        .or_else(|| f.items.then_open.take())
        .or_else(|| f.displays.then_open.take())
    {
        f.set(w, true);
        windows.current = Some(w);
        return;
    }
    let open: Vec<Win> = ALL.iter().copied().filter(|w| f.get(*w)).collect();
    if windows.current.is_some_and(|c| !open.contains(&c)) {
        windows.current = None;
    }
    let Some(new) = open.iter().copied().find(|w| Some(*w) != windows.current) else {
        return;
    };
    for w in open {
        if w == new {
            continue;
        }
        // An editor opens the new window itself once it has let go (`then_open`).
        if w == Win::Quests {
            f.set(new, false);
            f.quests.leave_for(&mut db, new);
            return;
        }
        if w == Win::Creatures {
            f.set(new, false);
            f.creatures.leave_for(&mut db, new);
            return;
        }
        if w == Win::Gameobjects {
            f.set(new, false);
            f.gos.leave_for(&mut db, new);
            return;
        }
        if w == Win::Items {
            f.set(new, false);
            f.items.leave_for(new);
            return;
        }
        if w == Win::Displays {
            f.set(new, false);
            f.displays.leave_for(&mut db, new);
            return;
        }
        f.set(w, false);
    }
    windows.current = Some(new);
}

/// An editor's size: 60% of the view's width and 85% of its height (the forge window's, so it
/// follows a resolution change), never smaller than an editor needs.
pub fn editor_size(ctx: &egui::Context) -> egui::Vec2 {
    let view = ctx.available_rect().size();
    fit(
        ctx,
        egui::vec2(view.x * 0.60, view.y * 0.85).max(egui::vec2(900.0, 400.0)),
    )
}

/// A wider editor's size: `width` of the view's width (the display editor: 75%, for its
/// preview), 85% of its height, never smaller than an editor needs.
pub fn editor_size_wide(ctx: &egui::Context, width: f32) -> egui::Vec2 {
    let view = ctx.available_rect().size();
    fit(
        ctx,
        egui::vec2(view.x * width, view.y * 0.85).max(egui::vec2(900.0, 400.0)),
    )
}

/// `size` shrunk to fit the view (with room for the title bar).
pub fn fit(ctx: &egui::Context, size: egui::Vec2) -> egui::Vec2 {
    let view = ctx.available_rect().size();
    size.min(view - egui::vec2(24.0, 60.0)).max(egui::vec2(200.0, 100.0))
}

/// A window fixed in the middle of the view: not movable, not resizable; `size` fixes its
/// content area (else it fits its content).
pub fn fixed<'a>(w: egui::Window<'a>, ctx: &egui::Context, size: Option<egui::Vec2>) -> egui::Window<'a> {
    let w = w
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .movable(false)
        .resizable(false)
        .collapsible(false);
    match size {
        Some(s) => w.fixed_size(fit(ctx, s)),
        None => w,
    }
}
