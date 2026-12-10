# forge's UI (React)

forge's windows, drawn as a web page over the 3D view. Rust keeps doing everything about the
world, the database and the files; this folder only draws and asks.

Everything forge shows that isn't the 3D world is here: every editor (displays, items,
gameobjects, creatures, quests), the bar at the top and the status bar at the bottom, forge's
own windows (Settings, Find spawn, Changes, Add spawn), the selected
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

A big piece is a folder: its `index.tsx` is the piece itself and opens with a map of the rest
of the folder; `shared.tsx` is what its files have in common. Every file opens with a comment
saying what it holds.

```
src/
  main.tsx            start: windows, keys, the bridge
  bridge.ts           talking to forge: call(), send(), on(), useTopic() (the Bridge)
  mock.ts             forge's stand-in for a plain browser (+ mock-items.ts, mock-gameobjects.ts, mock-creatures.ts, mock-quests.ts, mock-factions.ts, mock-scripts.ts (+ texts), mock-conditions.ts, mock-shell.ts)
  data/record.ts      a record's rows and typed values (int, float, text, setInt, …)
  data/names.ts       names every editor looks ids up in (spells, factions, quests, locks, lists)
  data/targets.ts     every kind of thing an id can name (TARGETS), with its editor's window or
                      none (✏ greyed): a new editor gives its line a window
  data/conditions.ts  every condition and its types (useConditions), and the one place a
                      condition is put in words (Conditions.say): its list, every condition box
  data/locales.ts     the client languages a record can be translated into
  data/classes.ts     class and race bits (Alliance, Horde, "everyone")
  data/questRewards.ts Blizzard's quest rewards: Importance steps, XP, money, "quests like this"
  data/creatureStats.ts a creature's stats as the server works them out (base × multiplier),
                      and Blizzard's usual multipliers by rank and level (CreatureStats)
  data/keys.ts        every key forge has (Settings › Keybinds): a new key goes in this list
  kit/                everything every window is made of
    kit.css           every colour and size (CSS variables at the top). The look is Bronze: warm
                      surfaces, wells for every value and raised buttons, gold for where you are,
                      titles in the game's font (--game-font), warnings orange (--amber)
    gamefont.ts       loadGameFont: the game's own font for titles, asked of forge once
    basics.tsx        Surface, Popover, Help (the ?), Named (a name + its ?), Copy (📋), Cut ("…"), Warn, EditMark (✏),
                      Menu + MenuItem + SubMenu (the bar's dropdowns and their fly-outs)
    boxes.tsx         NumberBox, TextBox, Slider, Choice (+ options(pairs); Option.group = headings), IdBox (name ▾ 📋 ✏), Lookup (made with a Target),
                      MoneyBox (g/s/c), Tags (flags), Check, SearchBox (every search),
                      OneOf (a few choices as buttons, one on: a preview's race)
    layout.tsx        FieldRow, FieldBlock (name above, full width), Section, Other, Tabs + Find a field,
                      useScrollTo (a part just opened scrolled into view while it fills in)
    listbox.tsx       ListBox + Col: anything holding several things (aside: a panel beside
                      the rows, about the `marked` one); past 360 px its rows scroll inside it
    opener.tsx        what an id opens: Target (its editor), ✏ after the name and "✚ New …"
                      pinned at the top of its search (a Lookup made with a Target)
    recordlist.tsx    RecordList: an editor's searchable list on the left (id column, name)
    windows.tsx       the window manager (Windows: defineWindow, openWindow, the leave guard),
                      Window, Modal, Submit, ask() prompts (Prompts), the loading cover
    toasts.tsx        notify("…") (Toasts)
    modelview.tsx     the live 3D preview: <Preview help size under? />, placed by the editor
                      (spec.preview = {help, size}: a column; {help, inline}: in a section)
    body.tsx          a player race's body to show things worn on: <BodyPreview help body onPick />
                      (the view with the race and Male │ Female buttons), lastBody
    gametip.tsx       a tooltip as the game draws one: <GameTip lines foot? /> (its frame from
                      the client's art, its font and colours: TIP), GameIcon, Coins, HelpedTip
                      (a tooltip with its ? left of it, under its icon)
    signal.ts         Signal: "something changed", told to whoever watches (+ useSignal)
    claim.ts          Claim: the one holder of something right now (+ useClaim)
    keyboard/         every key the page handles
      index.ts        what the rest of the page imports (read this first)
      keyboard.ts     Keyboard: one key press offered to each rule in turn
      claims.ts       who a key belongs to right now: Save, Undo first, a list box's rows,
                      the record list, an editor's two halves (useSaveKey, useFocusKeys, …)
      esc.ts          the Esc stack: Esc closes one thing at a time, topmost first (useEsc)
      owner.ts        who owns the keyboard, the page or the world (useKeys, useWorldModal)
      focusedBox.ts   the list box in focus (only it has picked rows)
      menuLines.ts    the lit line of a menu, dropdown or id box (↑ ↓ Enter Space)
      wrap.ts         ↑ ↓ past a list's end go round to its other end (lineAfter)
      page.ts         what's on the page: the typing box, the top layer, PLAIN
  editor/             what every editor is made of
    spec.ts           what an editor is, as data (read this first)
    define.tsx        defineEditor: an editor from one description
    RecordEditor.tsx  draws any spec, from the pieces below
    kept.ts           where an editor was when it closed, and how it opens (opening, useKeep)
    place.ts          where the user is in a record: tab, open Others, scroll (usePlace)
    session.tsx       the record being edited: read, edit, save, revert, leave (useSession)
    trail.ts          ⏴ Back / Forward ⏵ between records opened from each other (useTrail)
    halves.ts         the list half and the contents half, and which has the keys (useHalves)
    Header.tsx        the name line: Save, Revert, ✚ New, the patch picker, the spawn line
    Contents.tsx      the summary, tabs, Find a field and the open tab's sections
    fields.tsx        draws a section's fields (number, text, area, choice, id, …), and Advanced;
                      mainRow(table): row / setRow / rowCtx for the editor's main table;
                      FactionBox; Seconds (a time kept in ms, typed in seconds)
    wizard.tsx        the one-page "✚ New …" wizard: useWizard(key, p) + <Wizard> (its title
                      "New item: 23721 Thunderfury" (wizardTitle), Cancel and ✚ Create are
                      its; an editor gives only its fields and the new one's name)
    links.tsx         ✏ into another editor: openRecord(c, "items", id); <QuestLines>, the
                      "Starts / Ends / … objective" lines of a record's Quests section;
                      <UserLines>, what uses a record (a script's Run by, a text's Used by)
    slots.tsx         repeated column slots as a list box (damage 1–5, stats 1–10, spells 1–5);
                      `by`: listed by a number of each slot's (a set's bonuses by piece count);
                      `aside` / `marked`: an inspector beside the rows (a spell's effects)
    tipdata.ts        what the client knows of a tooltip, asked of forge once: the game's
                      words, spell and set text (useTipData), a set's block (setLines); the
                      spell lines and sets are asked again when forge changes one
    settle.ts         useReading(): "still reading", so a record switches in one go
    delete.tsx        "🗑 Delete …": what goes, what stays, what blocks it; useDeleteBlock
                      (🗑 greyed, its hover saying what blocks it)
    translations.tsx  a record's Translations (language tabs; the locales row made once typed;
                      `column` for a table that names its language columns another way)
    who.tsx           "Who can take it / use it": class and race rows from masks, plus limits
    spawns.tsx        🎯 Go to (GoTo) and the 🎯 N spawns / ✚ Place one line
    order.ts          keepOrder(): a list box's lines stay put when one changes (masks, several tables)
    condition.tsx     ConditionBox: every condition id field (✏ into the Conditions editor with
                      conditionFrom(table, row, column, name): the row it's in, for "Just for")
  lists/              what's edited beside a record and saved with it
    attached.tsx      what every such list shares: its state in the editor's `side`, reading
                      and editing it, Custom │ Shared… (SourceHeader, useTopList), the shared
                      question, listsAttachment, what blocks Save
    loot.tsx          loot rows (LootBox): Suggest, groups, shared drop lists opened under a row
    weapons.tsx       a creature's weapon sets (main / off / ranged, chance with several)
    suffixes.tsx      an item's random suffixes (SuffixesBox): a suffix and its chance per
                      row, its share of the rows the server reads
    source.tsx        what the lock and the text share: Custom │ Shared…, the shared questions,
                      setting their own aside (useSource)
    pages.tsx         readable text in place: a row per page, its languages (PagesBox)
    lock.tsx          a lock in place ("Opened by", Change it for all / Just for)
    gossip/           a gossip menu in place (a gameobject's or a creature's): index.tsx
                      (GossipBox), greetings, options, translations, shared
    trade.tsx         Sells / Teaches (own rows, a shared list, or another creature's rows)
    spells.tsx        a creature's spell list (8 slots: spell, chance, target, timing)
    ai.tsx            a creature's AI events (EventAI: when, how often, what each does)
    text/             the inline text editor (TextEditor): the one way a broadcast text
                      (the words creatures say) is edited, wherever one is shown; rows.ts
                      (a text's rows, new ids), store.ts (texts beside a record,
                      textsAttachment, every text's words: useTextIndex)
    scripts/          a script in place (ScriptBox: Custom │ Shared…, its steps): index.tsx,
                      steps (the list box, the inspector beside it), step (a step's line,
                      `actionName`, and its `Inspector`: `IdSlots` = a pick-by-chance
                      command's slots), lines (a Say step's Lines, each text in the inline
                      text editor), shared (what a step can do, the generic script,
                      spell list and text lookups, the side, scriptsAttachment; ScriptLink and
                      useScriptsRead for a line that opens one)
  editors/            one folder per editor
    <kind>/index.tsx  the window: one defineEditor
    <kind>/shared.tsx what forge sends, the names, the kind's rules
    <kind>/spec.tsx   its tabs, sections and fields, as data
    <kind>/wizard.tsx ✚ New …
    <kind>/<tab>.tsx  what a tab draws that isn't a plain field
    display/          the display editor (the worked example: the smallest)
    item/             + general, stats, contents; tooltip (the record as the game's tooltip
                      lines, its words from editor/tipdata.ts), worn (the item on a race's
                      body: the kit's BodyPreview)
    itemset/          + pieces (the Pieces and Bonuses list boxes), aside (the set's block
                      of a tooltip, the whole set worn); saved to the client's ItemSet table
                      and each piece's own Set together
    suffix/           + parts (the Enchantments box, the suffix on a tooltip, the items that
                      can roll it); a row of the client's ItemRandomProperties table
    enchant/          + parts (the Effects box, what gives it); what an effect's numbers
                      mean is in its shared.tsx; a row of the client's SpellItemEnchantment
                      table
    spell/            + kinds (what each kind of effect and aura is called and which values
                      it has: a new kind is a line there), serverNames (every kind by the
                      server's name, generated), effects (the Effects box: a line per effect
                      and the marked one's values beside them), tooltip (the spell's tooltip
                      as the game writes it, filled in by forge from the edited row); the
                      server's spell_template row, saved to the client's Spell table too
    gameobject/       + interactions (a type's settings from forge's go types), loot, quests
    creature/         + general, drops, interactions, preview
    faction/          + reputation (starting standing), templates (how the world reacts);
                      saved to the server's tables and the client's Faction / FactionTemplate
    quest/            + general, startEnd, requirements, objectives, rewards, more; its
                      wizard is the six-step New quest
    script/           every script of every table (its id is table + id packed: shownId)
    condition/        conditions: + check (a check's fields, from its type; also the wizard's);
                      a save asks for all / just for the field it came from, or uses an
                      identical one
  shell/              forge's own shell (not editors)
    bar.tsx           the bar at the top: Edit ▾, World ▾, Windows ▾ (Editors ⏵, Minimap,
                      Settings…), Help ▾, where the camera is, Changes (N), ▶ ↻ ■
    status.tsx        the status bar at the bottom (and toneClass: ok / warn / amber / bad / weak)
    settings.tsx      Settings, one window: General │ Keybinds │ Folders │ Database │ Servers
    dbform.tsx        the database form (Settings › Database and the start menu share it)
    find.tsx          Find spawn (Ctrl/⌘+F)
    changes/          Changes: index.tsx (the window, and the "can't undo that yet" question),
                      records (the things changed, with Restore), outside (rows changed
                      outside forge), snapshot, updates (VMaNGOS updates), shared
    addspawn.tsx      Add spawn (N)
    servers.tsx       Settings › Servers (login server, server, game)
    card.tsx          the selected spawn's card, top centre
    tool.tsx          the move / turn / place hint, above the status bar
    minimap.tsx       the minimap panel (M), top right; not a window, the world stays usable
                      (forge's overview picture of the map under sharp tiles)
    loading.tsx       the loading screen (the game's art and bar), over everything
    start.tsx         the start menu, a popup at every launch until Continue (StartMenu:
                      the folders and the database), and the three folders themselves
                      (FolderFields), which Settings › Folders shows too
  app/
    windows.ts        every window: one import per editor or shell window
    App.tsx           what's on screen
```

## How the code is written

- **Things that hold state are objects.** A service the whole page shares is a class with
  private state and a few verbs, made once: `Bridge` (bridge.ts), `Windows`, `Prompts`
  (kit/windows.tsx), `Toasts`, `Keyboard`, `EscStack`, `KeyOwner`, `FocusedBox`, `MenuLines`
  (kit/keyboard/). Its verbs are exported bound (`export const { openWindow } = …`), so a
  caller writes `openWindow("items")` and never touches the object.
- **Two small parts they are built from:** `Signal` (something changed; `useSignal` redraws
  on it) and `Claim` (one holder at a time; `useClaim` holds it while a component is up).
  A new "who has this key now" or "tell me when it changes" uses these, never a new module
  variable.
- **What draws is a function.** Components and hooks stay functions, as React wants them;
  a component too big to read is split into hooks that each own one thing (`RecordEditor` is
  `useSession` + `usePlace` + `useTrail` + `useHalves` + `Header` + `Contents`).
- **A new key rule** is one function in `kit/keyboard/keyboard.ts`'s `rules` list: it gets
  the press and says whether it took it.

## Add a field

Find the editor's spec (`editors/display/spec.tsx`), find the section, add a line:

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

An editor is a kind of record described three times, each saying one thing, and three lines to
switch it on. Nothing about windows, keys, saving, undo or the preview is written again;
`display` is the worked example.

1. **forge's side, its rows** (`src/db/kinds/<kind>.rs`): how the database worker lists,
   reads, saves, makes and deletes one.

   ```rust
   pub struct Item;
   impl RecordKind for Item {
       const NAME: &'static str = "item";           // item.load, item.save, item.catalog
       const PLURAL: &'static str = "items";
       type Loaded = ItemRecord;                    // one record as read
       type Catalog = ItemCatalog;                  // every record: the list and the names
       type Save = Attachments;                     // what a save carries besides its rows
       type New = NewItem;                          // what the ✚ New wizard asks for
       fn id(l: &ItemRecord) -> u32 { l.entry }
       fn record(l: &ItemRecord) -> &Record { &l.record }
       fn catalog(s: &mut Session) -> Result<ItemCatalog, HistoryError> { … }
       fn load(s: &mut Session, id: u32) -> Result<ItemRecord, HistoryError> { … }
       fn save(s: &mut Session, before: &ItemRecord, after: &Record, with: &Attachments, label: &str)
           -> Result<Saved, HistoryError> { … }
       fn after_save(s: &mut Session, saved: &Saved, with: &Attachments, label: &str) { … }
       // … next_id, add, after_add; plan_delete, delete, after_delete when it can be deleted
   }
   ```

   and in `db/kinds/mod.rs`: `.with::<Item>()` in `all`. The rows themselves (which tables,
   what a save changes) are the kind's module in `src/records/`.

2. **forge's side, what the page hears** (`src/web/<kind>.rs`): the same type, as JSON.

   ```rust
   impl Kind for Item {
       fn catalog_json(db: &Db) -> Value { … }      // the list and the names
       fn extra(l: &ItemRecord) -> Value { … }      // what comes with a record (optional)
       fn to_save(before: &ItemRecord, after: &Record, args: &Value, sh: &Shared)
           -> Result<Attachments, String> { … }     // the page's save call → Save
       fn to_new(args: &Value, open: Option<&ItemRecord>) -> Result<NewItem, String> { … }
       // optional: preview (a live model), finish_plan, ALSO (calls of its own)
   }
   ```

   and in `web/mod.rs`: `editor::add::<Item>(app);`

3. **The page's side** (`src/editors/<kind>/`): say what the window shows.

   ```ts
   export const ItemEditor = defineEditor({
     window: "items",                       // openWindow("items", { id })
     key: "item",                           // the same NAME
     names: (catalog) => …,                 // lookups made from the catalog
     items: (n) => n.items,                 // the list on the left (and the state: (n, st))
     spec: (n) => ({
       title: "Item editor", noun: "item", plural: "items",
       tabs: [ … sections … fields … ],
       parse, name, summary, blocker, label,
     }),
   });
   ```

   and in `app/windows.ts`: `import "../editors/item";`, and its line in `data/targets.ts`
   (`item: { window: "items", thing: "item" }`), so every id naming one has ✏ and "✚ New
   item…"

   Optional in the spec: a tab's or section's `when` (shown only while it says so),
   `onChange` (rules that follow an edit), `beforeSave` (a question
   before saving), `preview`, `wizard`, `patches` (one row per patch: a picker, and the save
   says which `row`), `canDelete` (forge's `plan_delete` / `delete`), `attachments`.

   Start it as one file; once it outgrows a screen or two it is a folder as the others are
   (`index.tsx` the `defineEditor`, `spec.tsx` the fields, `shared.tsx`, `wizard.tsx`, a
   file per tab with pieces of its own).

   **Attachments** are what's edited beside the record and saved with it in the same
   change: `listsAttachment("item")` (`lists/attached.tsx`: its loot lists, drawn by `<LootBox>`),
   `lockAttachment("item", "lock_id")` (its lock, `<LockBox>`), `pagesAttachment("item",
   "page_text")` (its readable text, `<PagesBox>`). Their state lives in the
   editor's `c.side` (cleared when the record is read again); they add to "unsaved", to what
   blocks Save, and to the save call. A gameobject's or creature's lists use the same boxes
   with their own `me` and columns; forge's side is `src/web/lists.rs` (`to_saves`) and
   `src/web/names.rs` (`lock_save`). `useState` in the definition holds what the window
   remembers while it's open (an answer given before saving, who opened it).

Everything else comes with it: the searchable list, the header with Save / Revert / ✚ New, the
summary, tabs, Find a field, Other, Advanced, the unsaved-changes question, Ctrl/⌘+Z, the
re-read after an undo, the loading cover, the live preview. **A fix to any of those belongs in
`kit/`, `editor/`, `src/web/editor.rs` or `src/db/kind.rs`, never in one editor's files**, so
every editor gets it.

## Talking to forge

Calls every editor can use: `list.load {kind, id}`, `list.index {kind}`, `list.name`,
`loot.suggest {item, rank, grouped}`, `lock.load {id}`, `app.zone` (the camera's zone), `quest.drops {items}`, `spawn.count|goto|place {kind, entry}` (`spec.spawns` draws the
🎯 / ✚ Place one buttons). Topics: `names.dbc`, `names.quests`, `names.creatures`,
`names.items`, `names.factions` (`[template, name, reaction, colour, faction]`), `names.go_displays`, `lock.catalog`, `list.names` (hooks in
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
  larger than 64 px): the minimap's tiles, the loading screen, an item's icon, the
  tooltip's frame and coins.
- A section's `aside` (a preview, a tooltip) sits top right beside everything else the
  section draws (its fields, its Other, its `after`), and goes under them when the window
  leaves them too little room (`.with-aside`).
- The game's own font comes from `<forge>/font/name` (`kit/gamefont.ts` → `--game-font`):
  record names, headings, tabs and window titles. It has one weight, so never bold it;
  outside forge (`npm run dev`) a look-alike face shows.
- It doesn't behave like a web page: no right-click menu (except under `npm run dev`, for
  Inspect Element), no autocorrect, spell check or smart quotes in boxes (`PLAIN` on every
  typing box).
- Copy, cut, paste and select all in boxes are done by the kit through forge's clipboard (the
  web view has no Edit menu of its own). Ctrl/⌘+Z in a box undoes typing; outside a box it is
  forge's Undo (Shift: Redo). In an editor with unsaved changes the first press reverts them
  (a toast says so); the next one undoes the last saved change.
- The keyboard belongs to the page while a window is open, a box is typed in or a bar menu
  is open, and to the world otherwise (`useWorldModal`, `useKeys`, the "keys" message). forge lets go of every held key at
  each hand-over, and the page keeps keys it doesn't use from reaching the world.
- The dimming behind a window starts under the bar and ends over the status bar
  (`--menu-h`, `--status-h` in `kit.css`).
- A bar dropdown is the kit's `Menu` (its lines `MenuItem`: label, keys, why it's off); any
  click anywhere closes it.
- Every search is `SearchBox`: 🔍 │ "Search…", the glass inside the box; where it sits says
  what it searches.
- Editors are all one size (75% × 85% of forge's window, at least 900 wide). A list box
  grows with its rows up to `--lb-most` (360 px), then its rows scroll inside it: headings on
  top, the rows fading out at an edge with more past it, "N more below ⏷" in the footer; the
  wheel scrolls them only while the box has the focus (clicked or tabbed into), else the
  window behind. A list box never grows past its room: its header wraps, its fill column gives way first, anything still too
  wide is cut at the edge. A row is picked by clicking it anywhere that isn't a field;
  Shift+click picks a range, ⌘/Ctrl+click adds or drops one, and - removes every picked row
  (`onRemove` gets their indexes, highest first).
- Switching records holds clicks at once, and past 0.5 s dims the editor with "Loading…",
  until the record and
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
