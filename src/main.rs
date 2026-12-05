//! forge: an all-in-one world editor for a VMaNGOS server and the benilla client.
//!
//! forge starts by checking the client and server folders in `forge.toml`. Until both are set and
//! valid it shows only its start screen ([`setup`]); once they are, it boots the editor.
//!
//! Stage 1 of the editor is the world viewer: benilla's own engine (`benilla-world`) renders the
//! map straight from the client's MPQs, an editor camera flies it, and the VMaNGOS world database
//! populates it with every creature and gameobject spawn, drawn with its real model. The engine boot mirrors
//! `benilla-worldview`, the engine-only viewer that ships with benilla.

use bevy::prelude::*;

mod camera;
mod catalog;
mod config;
mod copy;
mod db;
mod dbc;
mod dbc_table;
mod display_dbc;
mod displays;
mod display_editor;
mod display_wizard;
mod mpq_write;
mod sound;
mod editing;
mod edits;
mod facets;
mod fields;
mod fonts;
mod fps;
mod gameobjects;
mod go_delete;
mod help;
mod item_delete;
mod go_editor;
mod go_types;
mod go_wizard;
mod history;
mod item_editor;
mod item_types;
mod item_wizard;
mod items;
mod live;
mod loading;
mod loot_suggest;
mod minimap;
mod mode;
mod models;
mod names;
mod nav;
mod occlusion;
mod picker;
mod play;
mod process;
mod publish;
mod quest_editor;
mod quest_rewards;
mod weapon_damage;
mod weapon_damage_data;
mod creature_editor;
mod creature_drops;
mod creature_delete;
mod creature_lists;
mod list_editor;
mod list_ai;
mod list_gossip;
mod list_spells;
mod listbox;
mod lock_edit;
mod edit_cover;
mod editor_shell;
mod lists;
mod creature_wizard;
mod creatures;
mod table;
mod tabbing;
mod quest_wizard;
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
mod ui;
mod window_size;
mod windows;

fn main() -> AppExit {
    let args = config::args();
    let mut cfg = config::load(&args);

    let check = setup::validate(&cfg);
    let (data_dir, server) = match (check.client, check.server) {
        (Ok(data), Ok(server)) if !args.setup && cfg.error.is_none() => (data, server),
        _ => return setup::run(cfg),
    };

    // The server's own database settings, used unless forge.toml says otherwise.
    cfg.server_conf = Some(config::read_server_conf(&server.conf));

    // The sandbox forge edits instead of the real server ([`sandbox`]).
    let sandbox = sandbox::SandboxSetup {
        root: cfg.sandbox_dir(),
        client_data: data_dir.clone(),
        server_data: cfg.server_data_dir(&server.mangosd, &server.conf),
        world_db: cfg.config.sandbox.world_db.clone(),
        meta_db: cfg.config.sandbox.meta_db.clone(),
        mangosd: server.mangosd.clone(),
        server_conf: server.conf.clone(),
        characters_source: match &cfg.server_conf {
            Some(Ok(c)) => c.characters_db.clone(),
            _ => None,
        }
        .unwrap_or_else(|| "characters".into()),
        logs_source: match &cfg.server_conf {
            Some(Ok(c)) => c.logs_db.clone(),
            _ => None,
        }
        .unwrap_or_else(|| "logs".into()),
        characters_db: cfg.config.sandbox.characters_db.clone(),
        logs_db: cfg.config.sandbox.logs_db.clone(),
        test_realm: cfg.config.sandbox.test_realm.clone(),
        sql_folder: cfg.publish_sql_dir(),
    };

    let live = live::Live::new(server.mangosd.clone(), server.conf.clone(), data_dir.clone());
    let realmd = realmd::Realmd::new(
        server.realmd,
        server.realmd_conf,
        process::record_path(&cfg.path),
    );

    run_editor(cfg, data_dir, sandbox, realmd, live)
}

fn run_editor(
    cfg: config::ForgeConfig,
    data_dir: std::path::PathBuf,
    sandbox: sandbox::SandboxSetup,
    realmd: realmd::Realmd,
    live: live::Live,
) -> AppExit {
    // The engine resolves the client install from `$WOW_DATA` in more than one place, and seeds
    // its starting map from `$WOW_MAP`. Set both before anything reads them (single-threaded here).
    // Where the last session ended, else the configured start.
    let resume = state::load(&cfg);
    let start_map = resume.map_or(cfg.config.viewer.start_map, |v| v.map);
    std::env::set_var("WOW_DATA", &data_dir);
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
    if let Err(e) = benilla_assets::register_mpq_source(&mut app, &data_dir) {
        eprintln!("forge: mpq:// source unavailable ({e:#})");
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
        ..default()
    }))
    .add_plugins(benilla_world::thread_qos::ThreadQosPlugin)
    .add_plugins(benilla_world::bgwin::BgWinPlugin)
    // macOS Cmd+Q goes through the window close, so shutdown systems run (no-op elsewhere).
    .add_plugins(benilla_world::mac_quit::MacQuitPlugin);

    // The engine: terrain, WMOs, doodads, water, sky, lighting and streaming, exactly as the
    // client composes them.
    app.add_plugins(benilla_world::world_plugins::WorldPlugins);
    // The engine waits to be told there is a world; the viewer's always is.
    app.insert_resource(benilla_world::schedule::WorldLive(true));

    app.insert_resource(play::Play::new(&cfg));
    app.insert_resource(cfg);
    app.insert_resource(sandbox);
    app.insert_resource(realmd);
    app.insert_resource(live);
    app.init_resource::<windows::Windows>();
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
        minimap::MinimapPlugin,
        spawns::SpawnsPlugin,
        state::StatePlugin,
        models::ModelsPlugin,
        reaction::ReactionPlugin,
        ring::RingPlugin,
        names::NamesPlugin,
        ui::UiPlugin,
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
        picker::PickerPlugin,
        catalog::CatalogPlugin,
        quest_editor::QuestEditorPlugin,
        creature_editor::CreatureEditorPlugin,
        go_editor::GoEditorPlugin,
        item_editor::ItemEditorPlugin,
        sound::SoundPlugin,
        display_editor::DisplayEditorPlugin,
    ));
    app.init_resource::<publish::PublishUi>();

    // After `AssetPlugin`: the loaders go into the live `AssetServer`, as in the client.
    benilla_assets::register_asset_loaders(&mut app);

    app.run()
}
