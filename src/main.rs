//! forge: an all-in-one world editor for a VMaNGOS server and the benilla client.
//!
//! forge always opens on its start menu ([`setup`]), which checks the client folder, the server
//! folder (`forge.toml`) and the sandbox beside forge; until Continue the world is held back.
//! Continue starts the world.
//!
//! Stage 1 of the editor is the world viewer: benilla's own engine (`benilla-world`) renders the
//! map straight from the client's MPQs, an editor camera flies it, and the VMaNGOS world database
//! populates it with every creature and gameobject spawn, drawn with its real model. The engine boot mirrors
//! `benilla-worldview`, the engine-only viewer that ships with benilla.

use bevy::prelude::*;

mod camera;
mod catalog;
mod config;
mod db;
mod dbc;
mod dbc_table;
mod display_dbc;
mod displays;
mod mpq_write;
mod sound;
mod editing;
mod edits;
mod fps;
mod gameobjects;
mod go_delete;
mod item_delete;
mod go_types;
mod history;
mod item_types;
mod items;
mod live;
mod loading;
mod loot_suggest;
mod mode;
mod models;
mod names;
mod nav;
mod occlusion;
mod play;
mod process;
mod publish;
mod quest_rewards;
mod weapon_damage;
mod weapon_damage_data;
mod creature_delete;
mod list_gossip;
mod lock_edit;
mod lists;
mod creatures;
mod quest_delete;
mod quests;
mod reaction;
mod realmd;
mod record;
mod ring;
mod sandbox;
mod setup;
mod esc;
mod spawn_edit;
mod spawns;
mod state;
mod store;
mod testrealm;
mod web;
mod window_size;

fn main() -> AppExit {
    let args = config::args();
    let cfg = config::load(&args);

    // The engine opens the client's files once, as it boots: the client folder forge.toml
    // names now. Everything else waits for the start menu's Continue ([`setup::Begin`]).
    let data_dir = setup::client_data(&cfg);
    // Until Continue the servers' pieces know of no folders.
    let realmd = realmd::Realmd::new(None, None, process::record_path(&cfg.path));
    let live = live::Live::new(Default::default(), Default::default(), Default::default());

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

    app.insert_resource(play::Play::new(&cfg));
    app.insert_resource(setup::Booted(data_dir));
    app.insert_resource(setup::Start::new(&cfg));
    app.insert_resource(cfg);
    app.insert_resource(realmd);
    app.insert_resource(live);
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
        testrealm::TestRealmPlugin,
    ));
    // Past the 15 a tuple takes.
    app.add_plugins((
        realmd::RealmdPlugin,
        play::PlayPlugin,
        live::LivePlugin,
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
