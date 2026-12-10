//! forge: an all-in-one world editor for a VMaNGOS server and the benilla client (WoW 1.12.1).
//!
//! forge is one window. benilla's own engine (`benilla-world`) draws the world straight from
//! the client's MPQs, and a web page laid over it (React, in `ui/`) draws every menu, window
//! and editor. Rust owns the world, the database and the files; the page only draws and asks.
//!
//! # Finding your way
//!
//! Each folder of `src/` is one part of forge, and its `mod.rs` says what every file in it
//! holds; every file opens with a comment saying the same of itself.
//!
//! - [`startup`]: `forge.toml`, the start menu (nothing loads until the folders and the
//!   database check out), where the camera was.
//! - [`world`]: the world view. The camera, the spawns and their models, names, the
//!   selection ring, and the keys that move, turn, add and delete spawns.
//! - [`db`]: the database, on a worker thread. The app hands it jobs and reads its answers
//!   once a frame, so a slow server never stalls a frame.
//! - [`records`]: what the editors edit. One module per kind (quests, creatures,
//!   gameobjects, items, item sets, random suffixes, enchantments, spells, displays,
//!   factions, lists, locks, readable text, scripts, texts, conditions), each returning the
//!   rows a save, an add or a delete changes.
//! - [`changes`]: every edit goes through [`changes::history`], which writes it as a small
//!   text file in the changes folder and then into the game. The folder is the truth.
//! - [`client`]: the client's files. Reading DBC tables, changing rows of them in forge's
//!   patch MPQ, and the game's own words (what an item's or a spell's tooltip says).
//! - [`servers`]: starting and stopping realmd, mangosd and the game.
//! - [`web`]: the page (React, in `ui/`): the web view and everything that answers it.
//!
//! # How an edit travels
//!
//! 1. The page calls forge (`creature.save`): `web/editor.rs` answers every editor's calls
//!    the same way, through that kind's `web::editor::Kind`.
//! 2. That becomes a job for the worker thread ([`db::Db::save`]), which runs the kind's
//!    [`db::RecordKind::save`].
//! 3. The record's module ([`records::creatures`]) compares the edited record with the one
//!    read and returns the rows that differ as [`changes::history::Item`]s.
//! 4. [`changes::history::History::record`] writes them to the changes folder, then to the
//!    game.
//! 5. The answer comes back as a [`db::DbEvent`]; the world and the page update from it.
//!
//! # Adding things
//!
//! A new kind of record is three small pieces: `impl db::RecordKind` (a file in
//! `db/kinds/`), `impl web::editor::Kind` (a file in `web/`), and a `defineEditor` on the
//! page (`ui/README.md`), with its line in `ui/src/data/targets.ts` so every id naming one
//! opens it. A new thing the database does is a method on `db::Session` and
//! one on `db::Db` that asks for it. A new key goes in `ui/src/data/keys.ts`. Tests that
//! need a database or a folder use `testing.rs`.

use bevy::prelude::*;

mod changes;
mod client;
mod db;
mod records;
mod servers;
mod startup;
mod web;
mod world;

#[cfg(test)]
mod testing;

use client::catalog;
use servers::{play, process, realmd};
use startup::{config, setup, state, window_size};
use world::{camera, editing, esc, fps, loading, mode, models, names, nav, reaction, ring, sound, spawn_edit, spawns};

fn main() -> AppExit {
    let args = config::args();
    let cfg = config::load(&args);

    // The engine opens the client's files once, as it boots: the client folder forge.toml
    // names now. Everything else waits for the start menu's Continue ([`setup::Begin`]).
    let data_dir = setup::client_data(&cfg);
    // Until Continue the servers' pieces know of no folders.
    let realmd = realmd::Realmd::new(None, None, process::record_path(&cfg.path));
    let play = play::Play::new(Default::default(), Default::default(), Default::default(), (None, None));

    // The engine resolves the client install from `$WOW_DATA` in more than one place, and seeds
    // its starting map from `$WOW_MAP`. Set both before anything reads them (single-threaded here).
    // Where the last session ended, else the configured start.
    let resume = state::load(&cfg);
    let start_map = resume.map_or(cfg.config.viewer.start_map, |v| v.map);
    if let Some(data_dir) = &data_dir {
        std::env::set_var("WOW_DATA", data_dir);
    }
    std::env::set_var("WOW_MAP", start_map.to_string());
    // Anything the engine writes in a dev build (diagnostics) lands in forge's folder, not benilla's.
    benilla_formats::set_project_folder(env!("CARGO_MANIFEST_DIR"));

    let mut app = App::new();
    app.insert_resource(benilla_world::build_id::BuildId {
        version: env!("CARGO_PKG_VERSION"),
        profile: if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        ..Default::default()
    });

    // The `mpq://` source must be registered before `AssetPlugin` (in `DefaultPlugins`) builds.
    // With no client folder yet there is nothing to read: the start menu asks for it, and
    // forge starts itself again once it has one ([`setup`]).
    if let Some(data_dir) = &data_dir {
        if let Err(e) = benilla_assets::register_mpq_source(&mut app, data_dir) {
            eprintln!("forge: mpq:// source unavailable ({e:#})");
        }
    }

    app.add_plugins(benilla_world::boot::tuned_default_plugins(Window {
        title: "forge".into(),
        resolution: UVec2::new(1600, 900).into(),
        // Sized from Settings only ([`window_size`]): maximized at the screen's resolution.
        resizable: false,
        enabled_buttons: bevy::window::EnabledButtons {
            maximize: false,
            ..default()
        },
        // Windows: let the web UI's child window draw over the world (wry's own setup).
        clip_children: false,
        ..default()
    }))
    .add_plugins(benilla_world::thread_qos::ThreadQosPlugin)
    .add_plugins(benilla_world::bgwin::BgWinPlugin)
    // macOS Cmd+Q goes through the window close, so shutdown systems run (no-op elsewhere).
    .add_plugins(benilla_world::mac_quit::MacQuitPlugin);

    // The engine: terrain, WMOs, doodads, water, sky, lighting and streaming, exactly as the
    // client composes them.
    app.add_plugins(benilla_world::world_plugins::WorldPlugins);
    // The engine waits to be told there is a world: there is one once the start menu is done.
    app.insert_resource(benilla_world::schedule::WorldLive(false));
    app.insert_resource(loading::Loading::held());

    app.insert_resource(play);
    app.insert_resource(setup::Booted(data_dir));
    app.insert_resource(setup::Start::new(&cfg));
    app.insert_resource(cfg);
    app.insert_resource(realmd);
    app.init_resource::<mode::WorldMode>();
    if let Some(view) = resume {
        app.insert_resource(view);
    }
    app.add_plugins((
        camera::CameraPlugin,
        nav::NavPlugin,
        db::DbPlugin,
        fps::FpsPlugin,
        loading::LoadingPlugin,
        spawns::SpawnsPlugin,
        state::StatePlugin,
        models::ModelsPlugin,
        reaction::ReactionPlugin,
        ring::RingPlugin,
        names::NamesPlugin,
        editing::EditingPlugin,
    ));
    // Past the 15 a tuple takes.
    app.add_plugins((
        realmd::RealmdPlugin,
        play::PlayPlugin,
        window_size::WindowSizePlugin,
        spawn_edit::SpawnEditPlugin,
        esc::EscPlugin,
        catalog::CatalogPlugin,
        sound::SoundPlugin,
    ));
    // forge's whole interface: a React page in the system's web view, over the world.
    app.add_plugins(web::WebPlugin);
    app.add_plugins(setup::StartPlugin);

    // After `AssetPlugin`: the loaders go into the live `AssetServer`, as in the client.
    benilla_assets::register_asset_loaders(&mut app);

    app.run()
}
