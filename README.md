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

`./build.sh` builds a release and installs it to `WoWServer/tools/forge` (`./build.sh -r` also
starts it). The `forge.toml` there is the one that build uses; it's seeded once and then kept.

## First start

forge opens on its start screen and loads nothing until you give it two folders:

- **Client folder**: the benilla folder that holds `Data/` with the MPQs (e.g. `WoWServer/client`).
- **Server folder**: the VMaNGOS folder with `mangosd` (`mangosd.exe`) and `mangosd.conf`, either
  directly in it or in `bin/` and `etc/` (e.g. `WoWServer/server`).

Paste a path or use **Browse…**. Each folder is checked as you go, and **Continue** saves them to
`forge.toml` and reopens forge into the world. forge re-checks them every launch and shows the start
screen again if one has moved. **Settings › Change folders…** brings it back on purpose.

## Configuration: `forge.toml`

Looked for in this order: `--config <path>`, the `FORGE_CONFIG` environment variable, beside the
executable, the current folder, then this source folder. Folder paths may be relative to the file.

- `[client] folder`, `[server] folder`: set by the start screen.
- `[database]`: with `use_server_conf = true` (the default) forge connects with the server's own
  `mangosd.conf` settings (`WorldDatabase.Info` and `WowPatch`), so it always talks to the database
  your server does, local or remote. Turn it off under **Database › Connection settings…** to enter
  a connection by hand; those settings, password included, are saved in plain text in `forge.toml`.
- `[viewer]`: start map and position, name-label distance, camera speed, and your saved locations.

## Controls

| Input | Action |
|---|---|
| Right mouse (hold) | Look around |
| W A S D | Move |
| E / Space, Q / C | Up, down |
| Shift / Alt | 5× faster / 5× slower |
| Mouse wheel | Change fly speed |
| Left click | Select the spawn under the cursor |
| F | Frame the selected spawn |
| Esc | Clear the selection |

## What's in the window

- **World panel** (left)
  - Navigation: current map, zone, position, facing and ADT tile; *Copy .go xyz*; a map picker
    with X/Y/Z go-to; a box that accepts a pasted `.go xyz x y z map`.
  - Locations: capital cities and GM Island, plus your own saved spots (stored in `forge.toml`).
  - Spawns: show or hide creatures, gameobjects and name labels; how far out models are drawn.
  - Find spawn: search the current map by name, entry or GUID, nearest first; click to fly there.
- **Inspector** (right): the selected spawn's template and spawn fields, with copy buttons.
- **Status bar**: database connection, spawn counts, streaming progress, fly speed, frame rate.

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
- Read-only: nothing is written to the database or to client files yet.
- No TLS for MySQL yet. Before connecting to a server over the internet, add the `rustls-tls`
  feature to the `mysql` dependency and use an SSH tunnel or VPN.

## Next stages

1. Looping emotes.
2. Spawn editing (move, rotate, add, delete), with VMaNGOS-safe writes.
3. Template editors (creatures, gameobjects, quests, items) built for designers rather than tables.
4. Client-side data (DBC) and map edits, kept in step with the server.
