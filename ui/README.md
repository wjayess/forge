# forge's UI (React)

forge's windows, drawn as a web page over the 3D view. Rust keeps doing everything about the
world, the database and the files; this folder only draws and asks.

Everything forge shows that isn't the 3D world is here: every editor (displays, items,
gameobjects, creatures, quests), the bar at the top and the status bar at the bottom, forge's
own windows (Settings, Find spawn, History, Add spawn, Publish), the selected
spawn's card, the minimap, the loading screen and the start menu. forge has no egui left.

## Working on it

| Want | Do |
|---|---|
| Build forge with the page inside | `./build.sh` in `src/forge` (into `target/release`) (or any `cargo build`: `build.rs` runs `npm run build` when a file here is newer than `dist/`) |
| See edits at once, inside forge | `npm run dev` here, then start forge with `FORGE_UI_DEV=1` |
| Work on it without forge | `npm run dev`, open http://localhost:5173 in a browser: `src/mock.ts` (and the `mock-*.ts` beside it) stand in for forge with a few made-up records and windows; http://localhost:5173/#start shows the start menu |
| Check the types | `npm run check` |

Node is only needed to build. The built page is embedded in forge's binary; nothing else is
installed or started on the machine forge runs on (macOS uses its own WebKit, Windows its own
WebView2).

## Where things are

```
src/
  main.tsx            start: windows, keys, the bridge
  bridge.ts           talking to forge: call(), send(), useTopic()
  mock.ts             forge's stand-in for a plain browser (+ mock-items.ts, mock-gameobjects.ts, mock-creatures.ts, mock-quests.ts, mock-shell.ts)
  data/record.ts      a record's rows and typed values (int, float, text, setInt, …)
  data/names.ts       names every editor looks ids up in (spells, factions, quests, locks, lists)
  data/classes.ts     class and race bits (Alliance, Horde, "everyone")
  data/questRewards.ts Blizzard's quest rewards: Importance steps, XP, money, "quests like this"
  data/keys.ts        every key forge has (Settings › Keybinds): a new key goes in this list
  kit/                everything every window is made of
    kit.css           every colour and size (CSS variables at the top)
    basics.tsx        Surface, Popover, Help (the ?), Copy (📋), Cut ("…"), Warn, EditMark (✏),
                      Menu + MenuItem + SubMenu (the bar's dropdowns and their fly-outs)
    boxes.tsx         NumberBox, TextBox, Slider, Choice, IdBox (🔍), NextFreeId, Lookup,
                      MoneyBox (g/s/c), Tags (flags), Check, SearchBox (every search)
    layout.tsx        FieldRow, Section, Other, Tabs + Find a field, ListBox, RecordList
    windows.tsx       the window manager: openWindow, Modal, ask() prompts, the loading cover
    layers.ts         Esc, Tab, copy / paste / undo keys, who owns the keyboard (useKeys)
    modelview.tsx     the live 3D preview: <Preview help size under? />, placed by the editor
                      (spec.preview = {help, size}: a column; {help, inline}: in a section)
    toasts.tsx        notify("…")
  editor/
    spec.ts           what an editor is, as data (read this first)
    define.tsx        defineEditor: an editor from one description
    RecordEditor.tsx  draws any spec
    fields.tsx        draws a section's fields (number, text, area, choice, id, …), and Advanced
    slots.tsx         repeated column slots as a list box (damage 1–5, stats 1–10, spells 1–5)
    settle.ts         useReading(): "still reading", so a record switches in one go
    delete.tsx        "🗑 Delete …": what goes, what stays, what blocks it
    translations.tsx  a record's Translations (language tabs; the locales row made once typed)
    who.tsx           "Who can take it / use it": class and race rows from masks, plus limits
    spawns.tsx        🎯 Go to (GoTo) and the 🎯 N spawns / ✚ Place one line
    order.ts          keepOrder(): a list box's lines stay put when one changes (masks, several tables)
  lists/              what's edited beside a record and saved with it
    loot.tsx          loot lists in place (Custom │ Shared…, the shared question, Suggest,
                      shared drop lists opened under a row); SourceHeader + useTopList, the
                      header and loading every list box beside a record shares
    weapons.tsx       a creature's weapon sets (main / off / ranged, chance with several)
    lock.tsx          a lock in place ("Opened by", Change it for all / Just for)
    gossip.tsx        a gossip menu in place (greetings, options, translations; a gameobject's
                      or a creature's)
    trade.tsx         Sells / Teaches (own rows, a shared list, or another creature's rows)
    spells.tsx        a creature's spell list (8 slots: spell, chance, target, timing)
    ai.tsx            a creature's AI events (EventAI: when, how often, which scripts)
  editors/
    display.tsx       the display editor: one defineEditor
    item.tsx          the item editor
    gameobject.tsx    the gameobject editor (a type's settings drawn from forge's go_types)
    creature.tsx      the creature editor
    quest.tsx         the quest editor and its six-step New quest wizard
  shell/              forge's own shell (not editors)
    bar.tsx           the bar at the top: Edit ▾, World ▾, Windows ▾ (Editors ⏵, Minimap,
                      Settings…), Help ▾, where the camera is, Publish, ▶ Sandbox ▶ Live
    status.tsx        the status bar at the bottom (and toneClass: ok / warn / amber / bad / weak)
    settings.tsx      Settings, one window: General │ Keybinds │ Folders │ Database │ Sandbox │
                      Servers
    dbform.tsx        the database form (Settings › Database and the start menu share it)
    find.tsx          Find spawn (Ctrl/⌘+F)
    history.tsx       History (undo / redo / unpublish) and the "can't undo that yet" question
    addspawn.tsx      Add spawn (N)
    servers.tsx       Settings › Servers (login server, test realm, real server, the games) and
                      ▶ Sandbox's "restart first?" question
    publish.tsx       Publish (what the real server doesn't have yet)
    card.tsx          the selected spawn's card, top centre
    tool.tsx          the move / turn / place hint, above the status bar
    minimap.tsx       the minimap panel (M), top right; not a window, the world stays usable
                      (forge's overview picture of the map under sharp tiles)
    loading.tsx       the loading screen (the game's art and bar), over everything
    start.tsx         the start menu, a popup at every launch until Continue (StartMenu:
                      the folders, the sandbox's Build / Rebuild…), and the two folders
                      themselves (FolderFields), which Settings › Folders shows too
  app/
    windows.ts        every window: one import per editor or shell window
    App.tsx           what's on screen
```

## Add a field

Find the editor's spec (`editors/display.tsx`), find the section, add a line:

```ts
{ kind: "int", col: "BloodLevel", rare: true, label: "Blood",
  help: "How much blood it sprays when hit." },
```

That is all of it. The line gives the field its box, its ?, its place in "Find a field", its
Tab stop, and (with `rare`) its place under Other. Kinds: `int`, `decimal`, `text`, `choice`
(a dropdown), `id` (number + 🔍 + 📋 + name), `slider`, `custom` (draw it yourself), and
`heading`. `note` puts read-only text after the box; `under` a second line below it.

A column the page doesn't know still shows under Advanced, which lists every column forge
sent.

## Add an editor

An editor is two descriptions, one on each side, and two lines to switch it on. Nothing about
windows, keys, saving, undo or the preview is written again; `display` is the worked example.

1. **forge's side** (`src/web/<kind>.rs`): say where the data comes from and goes.

   ```rust
   pub struct Item;
   impl Kind for Item {
       const KEY: &'static str = "item";            // item.load, item.save, item.catalog
       type Loaded = ItemRecord;                    // what Db hands back for one record
       fn id(l: &Self::Loaded) -> u32 { l.entry }
       fn record(l: &Self::Loaded) -> &Record { &l.record }
       fn ask_catalog(db: &mut Db) { … }            // the list and the names
       fn catalog_stamp(db: &Db) -> usize { … }     // changes when the catalog does
       fn catalog(db: &Db) -> Value { … }
       fn load(db: &mut Db, id: u32) { … }
       fn take_loaded(db: &mut Db) -> Option<Result<Box<Self::Loaded>, String>> { db.item.take() }
       fn save(db: &mut Db, before: &Self::Loaded, after: Record, args: &Value, label: String)
           -> Result<(), String> { … }
       fn take_saved(db: &mut Db) -> Option<bool> { db.item_saved.take() }
       // … next id and ✚ New the same way; `extra` and `preview` are optional
   }
   ```

   and in `web/mod.rs`: `editor::add::<item::Item>(app);`

2. **The page's side** (`src/editors/<kind>.tsx`): say what the window shows.

   ```ts
   export const ItemEditor = defineEditor({
     window: "items",                       // openWindow("items", { id })
     key: "item",                           // the same KEY
     names: (catalog) => …,                 // lookups made from the catalog
     items: (n) => n.items,                 // the list on the left
     spec: (n) => ({
       title: "Item editor", noun: "item", plural: "items",
       tabs: [ … sections … fields … ],
       parse, name, summary, blocker, label,
     }),
   });
   ```

   and in `app/windows.ts`: `import "../editors/item";`

   Optional in the spec: `onChange` (rules that follow an edit), `beforeSave` (a question
   before saving), `preview`, `wizard`, `patches` (one row per patch: a picker, and the save
   says which `row`), `canDelete` (forge's `plan_delete` / `delete`), `attachments`.

   **Attachments** are what's edited beside the record and saved with it in the same history
   entry: `listsAttachment("item")` (its loot lists, drawn by `<LootBox>`),
   `lockAttachment("item", "lock_id")` (its lock, `<LockBox>`). Their state lives in the
   editor's `c.side` (cleared when the record is read again); they add to "unsaved", to what
   blocks Save, and to the save call. A gameobject's or creature's lists use the same boxes
   with their own `me` and columns; forge's side is `src/web/lists.rs` (`to_saves`) and
   `src/web/names.rs` (`lock_save`). `useState` in the definition holds what the window
   remembers while it's open (an answer given before saving, who opened it).

Everything else comes with it: the searchable list, the header with Save / Revert / ✚ New, the
summary, tabs, Find a field, Other, Advanced, the unsaved-changes question, Ctrl/⌘+Z, the
re-read after an undo, the loading cover, the live preview. **A fix to any of those belongs in
`kit/`, `editor/` or `src/web/editor.rs`, never in one editor's file**, so every editor gets it.

## Talking to forge

Calls every editor can use: `list.load {kind, id}`, `list.index {kind}`, `list.name`,
`loot.suggest {item, rank, grouped}`, `lock.load {id}`, `app.zone` (the camera's zone), `quest.drops {items}`, `spawn.count|goto|place {kind, entry}` (`spec.spawns` draws the
🎯 / ✚ Place one buttons). Topics: `names.dbc`, `names.quests`, `names.creatures`,
`names.items`, `names.factions`, `names.go_displays`, `lock.catalog`, `list.names` (hooks in
`data/names.ts`).

```ts
const rec = await call("display.load", { id: 11 });   // ask, get an answer (or a thrown error)
const app = useTopic<AppState>("app");                 // a value forge keeps current
send({ t: "preview.spin", on: true });                 // tell, no answer
```

Values in a record carry their database type (`{u: 5}`, `{i: -1}`, `{f: 1.5}`, `{s: "x"}`,
`null`), so what goes back is exactly what came, changed only where it was edited. Use the
helpers in `data/record.ts` rather than touching them by hand.

## Rules the kit keeps for you

- Esc closes one thing at a time, topmost first (`useEsc`); a focused box lets go first.
- Tab moves between the typing boxes of the topmost window only.
- One window at a time (`openWindow`); a window with unsaved changes asks first
  (`useLeaveGuard`).
- A modal dims what's under it, takes its clicks and its keyboard.
- No selectable text (inputs excepted); 📋 turns into ✔ for 1.5 s.
- The world gets no clicks or keys while a window is open; where nothing is drawn, clicks go
  to the world.
- The model preview is a canvas in the page: forge draws the model, the page fetches each
  picture (`<forge>/preview`) and paints it, so it scrolls and sits under prompts like
  anything else. A changed look replaces the picture in place.
- The game's own pictures come as PNGs from `<forge>/tex/<path in the MPQs>` (`?s=64` = no
  larger than 64 px): the minimap's tiles, the loading screen.
- It doesn't behave like a web page: no right-click menu (except under `npm run dev`, for
  Inspect Element), no autocorrect, spell check or smart quotes in boxes (`PLAIN` on every
  typing box).
- Copy, cut, paste and select all in boxes are done by the kit through forge's clipboard (the
  web view has no Edit menu of its own). Ctrl/⌘+Z in a box undoes typing; outside a box it is
  forge's Undo (Shift: Redo). In an editor with unsaved changes the first press reverts them
  (a toast says so); the next one undoes the last saved change.
- The keyboard belongs to the page while a window is open, a box is typed in or a bar menu
  is open, and to the world otherwise (`countWindow`, `useKeys`, the "keys" message). forge lets go of every held key at
  each hand-over, and the page keeps keys it doesn't use from reaching the world.
- The dimming behind a window starts under the bar and ends over the status bar
  (`--menu-h`, `--status-h` in `kit.css`).
- A bar dropdown is the kit's `Menu` (its lines `MenuItem`: label, keys, why it's off); any
  click anywhere closes it.
- Every search is `SearchBox`: 🔍 │ "Search…", the glass inside the box; where it sits says
  what it searches.
- Editors are all one size (75% × 85% of forge's window, at least 900 wide). A list box never
  grows past its room: its header wraps, its fill column gives way first, anything still too
  wide is cut at the edge. A row is picked by clicking it anywhere that isn't a field;
  Shift+click picks a range, ⌘/Ctrl+click adds or drops one, and - removes every picked row
  (`onRemove` gets their indexes, highest first).
- Switching records dims the editor at once with "Loading…" (no bar) until the record and
  every part that reads something of its own (`useReading`: lists, the lock, a weapon's DPS)
  are in. Anything new that fetches after the record arrives should call `useReading` while
  it waits.
- After an undo or redo an editor reads again the record it is opening (so a new record
  opens), lets go of one that's gone (a toast), and forge sends its list again.
- An editor reopens exactly where it was: the record, tab, open "Other"s and scroll; if nothing
  changed since it shows at once (`kept`), else under "Loading…". Another record (the list,
  ✏, ⏴ ⏵, new) starts on the first tab at the top. ⏴ Back / Forward ⏵ (the last 5)
  follow records opened from each other with ✏; a pick in the list starts afresh.
- forge can open a window too (`{t:"open", window, props}`: its menus), and says things to the user with `{t:"toast", text}`.
- Loads and saves run one at a time on forge's side (`web/editor.rs`), each with its own
  answer, so a record added, undone or deleted while another is being read can't cross wires.
- A window that isn't an editor is `defineWindow("name", Component)` in `shell/`, drawn with
  `<Window title width height>`; forge opens it with `web.open("name")` and keeps its topic
  current (`src/web/shell.rs`).
- Shared lists (loot, disenchant, the lock) are Custom │ Shared…; Custom on a shared one asks
  "Take its rows" or "Start empty". A shared one says
  "Shared with N others" (who, on hover). Id boxes open their search when clicked.
