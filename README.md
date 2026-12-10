# forge

An all-in-one world editor for a **VMaNGOS** server and the **benilla** client (WoW 1.12.1),
built from scratch in Rust on top of benilla's own world engine.

- **The world, as the game draws it.** Fly the world exactly as benilla renders it (terrain,
  buildings, doodads, water, sky and lighting, streamed straight from the client's MPQs),
  populated with every creature and gameobject spawn from your VMaNGOS world database, drawn
  with its real model. Add, move, turn and delete spawns in place.
- **Editors built for designers, not tables.** Creatures, gameobjects, items, quests and
  creature displays, each with everything about the record in one window: its loot, gossip,
  vendor lists, locks, spells, AI events and the scripts they run are edited right there.
  An item shows its tooltip as the game writes it, and how it looks worn, as you edit.
- **Changes you can read.** Every edit is written to the server and kept as a small text file
  in a folder of your own: back it up, put it in git, carry it to another computer.
- **Play.** One button starts the servers and the game on what you just made.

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
- **Changes folder**: where your changes are kept (e.g. `WoWServer/changes`; forge suggests it
  and makes it). forge edits your server directly, and every change is also a small text file
  here: one per changed record, holding only what differs and what it was before. It is the
  one thing to back up or copy to another computer: each time forge opens, it makes the
  database match the folder.

forge logs in to the database as your server does (the login in `mangosd.conf`; see
`[database]` below), so there is no MySQL user or database to make for it. The start menu
says what is missing.

Paste a path or use **Browse…**. Everything is checked as you go; while something is missing
**Continue** is greyed and an orange line under it says why. Continue saves `forge.toml` and
loads the world right there, behind the loading screen. (Only a client folder other than the one
forge started with makes it start itself again, once: the game's files are opened as it boots.)
The folders can be changed any time under **Settings › Folders**: Browse…, then **Apply**.

## Configuration: `forge.toml`

Beside the executable; forge makes it, with the defaults, when there is none (`--config <path>`
or the `FORGE_CONFIG` environment variable name another file). Folder paths may be relative to
the file.

- `[client] folder`, `[server] folder`, `[changes] folder`: set by the start menu and
  Settings › Folders.
- `[database]`: with `use_server_conf = true` (the default) forge connects with the server's own
  `mangosd.conf` settings (`WorldDatabase.Info`, login included, and `WowPatch`), so it always talks
  to the database your server does, local or remote. Turn it off under **Settings › Database** (or on the start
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
| Ctrl/⌘+F | Find spawn (every map, with its map and zone) |
| Ctrl/⌘+Z (+Shift) | Undo (redo) |
| Esc | Cancel a move, close what's open, clear the selection |

## What's in the window

One bar at the top, the world under it, a status bar at the bottom:

- **Edit ▾**: Undo, Redo (the changes made since forge opened).
- **World ▾**: add / snap / delete a spawn; Find spawn, a box for a position (`x y z [map]`),
  the cities and your saved places; what's shown (creatures, gameobjects, names).
- **Windows ▾**: Editors ⏵ (Creatures, Gameobjects, Items, Item sets, Random suffixes,
  Enchantments, Spells, Quests, Displays, Factions, Scripts, Conditions),
  Minimap, Settings… (General, Keybinds, Folders, Database, Servers). In any editor, an id
  that names a record (an item, a creature, a faction…) has ✏ to open it in its editor, and
  its search ends with "✚ New …". Readable text (a book, a letter, a plaque) is edited in
  place, page by page; a faction is saved to the server and the client together. A script
  (what an AI event, a quest, a gossip line, a spell list's spell or an object's event does)
  is a list of steps edited beside what runs it; Scripts lists every one. Every text (a Say
  step's line, a gossip greeting or option) is edited right where it's shown, the same way
  everywhere: pick one by its words or make one, then its words, how it's said, its
  emotes and translations. A
  condition (the check a loot row, a gossip line, an AI event, a script step or a quest
  names) shows what it checks in words wherever it is named; Conditions edits each, shows
  what names it, and on a change to one others name too asks whether it's for all of them or
  just the one you came from. An item set (its pieces, and what wearing several gives) is
  saved to the client's table and to each piece together, and shows how the whole set
  looks worn. An item's random suffixes ("of the Owl") are a list in the item editor, each
  with its chance; Random suffixes edits a suffix itself: its name and the enchantments it
  gives. Enchantments edits what one does ("+3 Intellect": a stat, a spell, weapon damage,
  armor or a resistance) and its tooltip line. Spells edits a spell: its name, description
  and icon, how it is cast (cast time, cooldown, range, duration, cost), and its effects,
  each kind with its values named (damage, a heal, an aura, a summon…); its tooltip is
  shown as the game writes it, and Save writes the server's row and the client's together.
  Not yet in it: a spell's flags, requirements and procs (they are on Advanced), and
  deleting one.
- **Help ▾**: Controls… (every key, in Settings › Keybinds).
- Then where the camera is (click for map, zone, position, facing and tile, each copyable),
  **Changes** and the ▶ ↻ ■ buttons.
- **Changes**: every thing you changed (a creature, a spawn, an item…), the one changed last
  first, with the date of its last change and **Restore** (all of its changes); ⏵ shows its
  changes, newest first, each with "N rows affected", when, the rows it wrote (each column
  with what it was and is now) and its own **Restore** (an older change takes the same
  columns from later ones; you are told which first), and rows somebody changed outside forge
  (SQL run by hand, a GM command, a VMaNGOS update), each with **Keep** (it becomes one of
  your changes) or **Discard** (it is written back). Ctrl/⌘+Z undoes a Keep or Discard and
  puts the row back on that list.
  forge finds those with a snapshot of the database, kept beside `forge.toml`: it checks
  each time it connects and when you press **Check** (on a record you changed too, the
  other columns); **New snapshot** accepts everything as it is now. **VMaNGOS updates**:
  **Import** runs the updates from the VMaNGOS source's `sql/migrations` that haven't run
  yet, each on its database (world, characters, logon, logs), then lists only the world
  rows they changed on records you changed (Keep or Discard each); the rest is accepted. The changes folder is plain text files: keep its history with your own git if
  you want one.
- **▶ Play**: starts the login server and the server if they're off, then the game.
  **↻ Restart**: restarts the server and the game, and puts you back on the character you
  were on; it turns orange when the server has yet to read something you changed (it reads
  the world when it starts). **■ Stop**: closes the game and stops both servers. With the
  game's account and password under Settings › Servers, Play and Restart log in by
  themselves.
- The selected spawn's card (top centre) names it and opens its template in its editor.
- **Status bar**: database, servers, spawn counts, streaming progress, fly speed, frame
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
- Edits go straight to the server forge is pointed at: use it on a development server. Client
  table edits (displays, locks, factions, item sets, suffixes, enchantments, spells) reach
  the game as `client/Data/patch-F.MPQ`.
- No TLS for MySQL yet. Before connecting to a server over the internet, add the `rustls-tls`
  feature to the `mysql` dependency and use an SSH tunnel or VPN.

## Next stages

1. Looping emotes in the world view.
2. Editors for the client's other tables (DBC) and for maps, kept in step with the server.
3. Sending changes to a live server, and the server handing changed client rows to benilla
   at login (today client-table edits reach the game as `patch-F.MPQ`).
4. Windows: the web view's Windows side is written but not yet tried.

## Where the code is

- `src/` is forge itself (Rust: the world, the database, the files). `src/main.rs` opens
  with a map of it: what each folder is for, how an edit travels from a click to the
  database, and where to add things. Every folder's `mod.rs` and every file starts by saying
  what it holds.
- `ui/` is everything drawn over the world (React: the bar, every window and editor).
  `ui/README.md` is its guide: where things are, how to add a field, an editor or a window.
- Tests: `cargo test --release`. The ones that write to a database run only with
  `FORGE_TEST_DB=<user>:<password>@<host>:<port>` (a login allowed to create and drop
  databases named `forge_test_…`; they touch no other) and pass empty without it. See
  `src/testing.rs`.
