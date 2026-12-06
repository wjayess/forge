# forge

An all-in-one world editor for a **VMaNGOS** server and the **benilla** client (WoW 1.12.1),
built from scratch in Rust on top of benilla's own world engine.

**Stage 1: world viewer.** Fly the world exactly as benilla renders it (terrain, buildings,
doodads, water, sky and lighting, streamed straight from the client's MPQs), populated with every
creature and gameobject spawn from your VMaNGOS world database, drawn with its real model.

## Layout

```
WoWServer/
├── client/Data/        ← the MPQs forge reads (read-only)
└── src/
    ├── benilla/        ← forge links benilla's engine crates from here (unmodified)
    └── forge/          ← this project
```

forge depends on `../benilla/crates/benilla-world` (and `-assets`, `-formats`) by path, so it always
renders with whatever benilla you have checked out. Nothing in benilla is changed.

## Build and run

Same command on macOS and Windows, from `WoWServer/src/forge`:

```
cargo run --release
```

The first build takes a while (it compiles Bevy and benilla's engine). The toolchain is pinned to
benilla's (`rust-toolchain.toml`), so the one you build benilla with builds forge too.

`./build.sh` is the same build (`cargo build --release`, into `target/release`);
`./build.sh -r` also starts it. forge is the one file `target/release/forge` (`forge.exe`):
copy it anywhere and run it. It keeps its `forge.toml` beside itself and makes one the first
time it runs there. The build also builds the page in `ui/` with npm (see `ui/README.md`), so
Node is needed to build, never to run.

## First start

forge always opens with its start menu up, a popup over the dimmed program, and loads no world
until it has three things:

- **Client folder**: the benilla folder that holds `Data/` with the MPQs (e.g. `WoWServer/client`).
- **Server folder**: the VMaNGOS folder with `mangosd` (`mangosd.exe`) and `mangosd.conf`, either
  directly in it or in `bin/` and `etc/` (e.g. `WoWServer/server`).
- **The sandbox**: forge's copy of the world database and of the game's data (hard links,
  kept in a `sandbox` folder beside forge, on its own). forge edits only the sandbox, never the
  real server or client, so it doesn't run without one. **Build the sandbox** makes it (a
  minute or so the first time); **Rebuild…** copies the real ones again and makes your changes
  again on top. forge has to sit on the same drive as the client and server, outside their
  folders.

Paste a path or use **Browse…**. Everything is checked as you go; while something is missing
**Continue** is greyed and a yellow line under it says why. Continue saves `forge.toml` and
loads the world right there, behind the loading screen. (Only a client folder other than the one
forge started with makes it start itself again, once: the game's files are opened as it boots.)
The folders can be changed any time under **Settings › Folders**: Browse…, then **Apply**.

## Configuration: `forge.toml`

Beside the executable; forge makes it, with the defaults, when there is none (`--config <path>`
or the `FORGE_CONFIG` environment variable name another file). Folder paths may be relative to
the file.

- `[client] folder`, `[server] folder`: set by the start menu and Settings › Folders.
- `[database]`: with `use_server_conf = true` (the default) forge connects with the server's own
  `mangosd.conf` settings (`WorldDatabase.Info` and `WowPatch`), so it always talks to the database
  your server does, local or remote. Turn it off under **Settings › Database** (or on the start
  menu) to enter a connection by hand; those settings, password included, are saved in plain text in `forge.toml`.
- `[viewer]`: start map and position, name-label distance, camera speed, and your saved locations.

## Controls

All of them are listed in forge too: **Help ▾ › Controls…** (Settings › Keybinds).

| Input | Action |
|---|---|
| Right mouse (hold) | Look around |
| W A S D | Move |
| E / Space, Q / C | Up, down |
| Shift / Alt | 5× faster / 5× slower |
| Mouse wheel | Change fly speed |
| Left click | Select the spawn under the cursor |
| F | Frame the selected spawn |
| Tab | Select the spawn nearest the middle of the view |
| G / R / B | Move / turn (it faces the cursor) / snap the selected spawn to the ground |
| N / Del | Add a spawn / delete the selected one |
| M | Minimap |
| Ctrl/⌘+F | Find spawn |
| Ctrl/⌘+Z (+Shift) | Undo (redo) |
| Esc | Put back a move, close what's open, clear the selection |

## What's in the window

One bar at the top, the world under it, a status bar at the bottom:

- **Edit ▾**: Undo, Redo, History….
- **World ▾**: add / snap / delete a spawn; Find spawn, a box for a position (`x y z [map]`),
  the cities and your saved places; what's shown (creatures, gameobjects, names).
- **Windows ▾**: Editors ⏵ (Creatures, Gameobjects, Items, Quests, Displays), Minimap,
  Settings… (General, Keybinds, Folders, Database, Sandbox, Servers).
- **Help ▾**: Controls… (every key, in Settings › Keybinds).
- Then where the camera is (click for map, zone, position, facing and tile, each copyable),
  **Publish**, **▶ Sandbox** and **▶ Live**.
- The selected spawn's card (top centre) names it and opens its template in its editor.
- **Status bar**: database, sandbox, servers, spawn counts, streaming progress, fly speed, frame
  rate.

## Current limits

- Spawns within the model distance (default 250 yd) are drawn with their models, as the client
  draws them:
  - creatures and gameobjects play their idle; NPCs sit, sleep or kneel by their `stand_state`;
  - humanoid NPCs wear their hair, beard and armour shape, with a baked body texture or one
    composited from their pieces;
  - weapons and shields from `creature_equip_template`, in hand or on the back and hip by the
    sheath state; helms and shoulders; the permanent glows of items like Sulfuras;
  - mounts, with the rider in the saddle;
  - every model's particles, ribbon trails, lights and glow cards (the quest `!`).
  Farther spawns show nothing. A display with no model (some invisible triggers) shows a marker:
  an amber capsule for creatures, a teal cube for gameobjects.
- Not drawn: looping emotes (`emote_state`), and weapon enchant glows, which 1.12 NPCs don't
  have.
- Every edit goes to the sandbox; the real server and client change only through Publish.
- No TLS for MySQL yet. Before connecting to a server over the internet, add the `rustls-tls`
  feature to the `mysql` dependency and use an SSH tunnel or VPN.

## Next stages

1. Looping emotes.
2. Spawn editing (move, rotate, add, delete), with VMaNGOS-safe writes.
3. Template editors (creatures, gameobjects, quests, items) built for designers rather than tables.
4. Client-side data (DBC) and map edits, kept in step with the server.
