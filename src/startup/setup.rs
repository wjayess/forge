//! The start menu and the folders: forge works only with the client folder, the server folder
//! and its changes folder all found, and a database it may edit.
//!
//! forge always opens on its start menu ([`Start::held`]: nothing is connected, the engine is
//! told there is no world, the view stays black), a popup over the dimmed program
//! (`ui/src/shell/start.tsx`). It checks the three folders and the database, and Continue
//! starts the world behind the loading screen. Settings › Folders is the same folders while
//! forge runs: Apply puts another server or changes folder to use at once.
//!
//! The changes folder holds every change forge makes, a small text file per changed record
//! ([`crate::changes::content`]); the game is made to match it when forge connects. With none chosen
//! forge suggests `changes` beside the client folder.
//!
//! The one thing that takes a restart is another *client* folder: benilla's engine opens the
//! client's MPQs once, as it starts, and a process opens its window system once. forge then
//! saves forge.toml and starts itself again ([`relaunch`]), on the start menu again.
//!
//! - topic `start`: the three folders with their verdicts, the database form, `ready` (the
//!   check of the database and the changes folder: `state`, `note`), `held`, `why` (why Continue or
//!   Apply is greyed, shown in yellow under it), `changed` and `restart` (what Apply would do);
//! - calls `start.set {field, text}`, `start.browse {field}`, `start.reset`,
//!   `start.database {form}`, `start.continue` (Continue, or Apply), `start.quit`.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use bevy::ecs::system::{NonSendMarker, SystemParam};
use bevy::prelude::*;
use serde_json::{json, Value};

use crate::startup::config::{read_server_conf, DatabaseConfig, ForgeConfig};
use crate::db::Db;
use crate::changes::folder::{self, ChangesFolder};
use crate::web::{Topics, WebCalls, WebIn, WebMsgs, WebOut, WebSend};

// ---------------------------------------------------------------------------------------------
// Folder checks, shared with the editor's startup.

/// What a valid server folder holds.
#[derive(Clone, Debug)]
pub struct ServerFiles {
    pub mangosd: PathBuf,
    pub conf: PathBuf,
    /// The login server and its conf, found the same way (optional: forge can do without).
    pub realmd: Option<PathBuf>,
    pub realmd_conf: Option<PathBuf>,
}

/// The two folders' verdicts.
pub struct Validation {
    /// The client's `Data` folder, or why the client folder won't do.
    pub client: Result<PathBuf, String>,
    pub server: Result<ServerFiles, String>,
}

pub fn validate(cfg: &ForgeConfig) -> Validation {
    Validation {
        client: match cfg.client_dir() {
            Some(d) => check_client(&d),
            None => Err("Not set yet.".into()),
        },
        server: match cfg.server_dir() {
            Some(d) => check_server(&d),
            None => Err("Not set yet.".into()),
        },
    }
}

/// `dir/name`, matching `name` case-insensitively (the client ships `Data`, `dbc.MPQ` and the like
/// in mixed case, and macOS and Windows don't care while Linux does).
fn child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        e.file_name()
            .to_str()
            .filter(|n| n.eq_ignore_ascii_case(name))
            .map(|_| e.path())
    })
}

/// A client folder holds `Data/` with the MPQs, `dbc.MPQ` among them.
pub fn check_client(dir: &Path) -> Result<PathBuf, String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder.", dir.display()));
    }
    let Some(data) = child_ci(dir, "Data").filter(|d| d.is_dir()) else {
        return Err(
            "No Data folder in it. Pick the folder that holds the client's Data folder.".into(),
        );
    };
    if child_ci(&data, "dbc.MPQ").is_none() {
        return Err("Its Data folder has no dbc.MPQ, so it isn't a 1.12 client's.".into());
    }
    Ok(data)
}

/// A server folder holds `mangosd` (`mangosd.exe` on Windows) and `mangosd.conf`, directly or in
/// `bin/` and `etc/`.
pub fn check_server(dir: &Path) -> Result<ServerFiles, String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder.", dir.display()));
    }
    let places = [dir.to_path_buf(), dir.join("bin"), dir.join("etc")];
    let find = |names: &[&str]| {
        places
            .iter()
            .flat_map(|p| names.iter().map(move |n| p.join(n)))
            .find(|f| f.is_file())
    };
    let mangosd = find(&["mangosd", "mangosd.exe"]);
    let conf = find(&["mangosd.conf"]);
    match (mangosd, conf) {
        (Some(mangosd), Some(conf)) => Ok(ServerFiles {
            mangosd,
            conf,
            realmd: find(&["realmd", "realmd.exe"]),
            realmd_conf: find(&["realmd.conf"]),
        }),
        (None, Some(_)) => Err("Found mangosd.conf but no mangosd program.".into()),
        (Some(_), None) => Err("Found mangosd but no mangosd.conf.".into()),
        (None, None) => Err("No mangosd or mangosd.conf in it (or in bin/ and etc/).".into()),
    }
}

/// Start forge again with this config: the one thing that needs it is another client folder
/// (the engine opens the client's files once, as it starts).
pub fn relaunch(config_path: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe).arg("--config").arg(config_path).spawn().map(|_| ()).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------
// What the editor needs, checked at launch and by the start menu.

/// Everything the editor works with.
#[derive(Clone)]
pub struct Ready {
    /// The client's `Data` folder.
    pub data_dir: PathBuf,
    pub server: ServerFiles,
    pub folder: ChangesFolder,
}

/// Where the folder's parts are, from forge.toml and the two checked folders
/// (`cfg.server_conf` already read).
pub fn folder_setup(cfg: &ForgeConfig, data_dir: &Path, server: &ServerFiles, root: PathBuf) -> ChangesFolder {
    let conf = match &cfg.server_conf {
        Some(Ok(c)) => Some(c),
        _ => None,
    };
    ChangesFolder {
        root,
        client_data: data_dir.to_path_buf(),
        server_data: cfg.server_data_dir(&server.mangosd, &server.conf),
        applied: cfg.applied_file(),
        characters_db: conf.and_then(|c| c.characters.as_ref()).map_or_else(|| "characters".into(), |d| d.name.clone()),
    }
}

/// The folders, without the database's check: what is found, or the first thing that isn't,
/// as a sentence. Reads mangosd.conf into `cfg.server_conf`.
fn folders(cfg: &mut ForgeConfig) -> Result<Ready, String> {
    let check = validate(cfg);
    let data_dir = check.client.map_err(|e| format!("The client folder: {e}"))?;
    let server = check.server.map_err(|e| format!("The server folder: {e}"))?;
    // The server's own database settings, used unless forge.toml says otherwise.
    cfg.server_conf = Some(read_server_conf(&server.conf));
    let root = cfg.changes_dir().ok_or("Choose the changes folder.")?;
    let folder = folder_setup(cfg, &data_dir, &server, root);
    folder::place_ok(&folder).map_err(|e| format!("The changes folder: {e}"))?;
    Ok(Ready { data_dir, server, folder })
}

/// The client's `Data` folder as forge starts, if there is one: what the engine opens (the
/// start menu checks the rest).
pub fn client_data(cfg: &ForgeConfig) -> Option<PathBuf> {
    validate(cfg).client.ok()
}

// ---------------------------------------------------------------------------------------------
// The start menu, and Settings › Folders.

/// The client's `Data` folder the engine opened as forge started (`None`: there was none).
#[derive(Resource)]
pub struct Booted(pub Option<PathBuf>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    Client,
    Server,
    Changes,
}

impl Which {
    fn named(name: Option<&str>) -> Option<Self> {
        match name? {
            "client" => Some(Self::Client),
            "server" => Some(Self::Server),
            "changes" => Some(Self::Changes),
            _ => None,
        }
    }
}

/// Whether forge can work with what is typed: the database it may edit, its own tables.
#[derive(Clone, PartialEq)]
enum Check {
    /// Nothing to look at: the folders aren't right yet, or they are the ones in use.
    Waiting,
    Checking,
    /// Something is in the way: what.
    Missing(String),
    /// Everything checks out: what the changes folder holds.
    Ready(String),
}

/// What the checking thread says for a version: did forge's login work, and can it work here.
struct Said(u64, bool, Result<String, String>);

/// Seconds between two looks while something is in the way (it may be the database that was
/// off: starting it is enough, nothing needs clicking).
const RECHECK_EVERY: f64 = 2.0;

#[derive(Resource)]
pub struct Start {
    /// forge is waiting on the start menu (always, as it opens): nothing is connected and the
    /// world is held back.
    pub held: bool,
    /// forge.toml with the folders as typed, mangosd.conf read from there.
    probe: ForgeConfig,
    /// The folders as typed (relative to forge.toml, as the file has them).
    client: String,
    server: String,
    changes: String,
    /// The folders' verdicts: what was found, or why not (empty = nothing typed).
    client_found: Result<String, String>,
    server_found: Result<String, String>,
    changes_found: Result<String, String>,
    /// The folders are right: what the editor would work with.
    ready: Option<Ready>,
    state: Check,
    /// forge's database login at the settings as typed: `None` = not tried yet.
    db_ok: Option<bool>,
    /// Counts what the check depends on (folders, database): an answer for an older
    /// count is dropped.
    version: u64,
    checked: Option<u64>,
    checking: bool,
    checked_at: f64,
    /// Saving, starting or restarting failed.
    error: Option<String>,
    browse: Option<Which>,
    topics: Topics,
    tx: Sender<Said>,
    rx: std::sync::Mutex<Receiver<Said>>,
}

impl Start {
    /// forge as it opens: on the start menu.
    pub fn new(cfg: &ForgeConfig) -> Self {
        let (tx, rx) = channel();
        let mut start = Self {
            held: true,
            probe: cfg.clone(),
            client: String::new(),
            server: String::new(),
            changes: String::new(),
            client_found: Err(String::new()),
            server_found: Err(String::new()),
            changes_found: Err(String::new()),
            ready: None,
            state: Check::Waiting,
            db_ok: None,
            version: 0,
            checked: None,
            checking: false,
            checked_at: 0.0,
            // Continue writes a forge.toml that couldn't be read afresh.
            error: cfg.error.as_ref().map(|e| format!("forge.toml has an error ({e}); Continue writes it afresh.")),
            browse: None,
            topics: Topics::default(),
            tx,
            rx: std::sync::Mutex::new(rx),
        };
        start.reset(cfg);
        start
    }

    /// The folders as forge.toml has them.
    fn reset(&mut self, cfg: &ForgeConfig) {
        self.client = cfg.config.client.folder.clone();
        self.server = cfg.config.server.folder.clone();
        self.changes = cfg.config.changes.folder.clone();
        self.recheck(cfg);
    }

    /// Something typed differs from what forge.toml has (and forge uses).
    fn changed(&self, cfg: &ForgeConfig) -> bool {
        self.client.trim() != cfg.config.client.folder
            || self.server.trim() != cfg.config.server.folder
            || self.changes.trim() != cfg.config.changes.folder
    }

    /// Work the folders out again from what is typed.
    fn recheck(&mut self, cfg: &ForgeConfig) {
        self.probe = cfg.clone();
        self.probe.config.client.folder = self.client.trim().to_string();
        self.probe.config.server.folder = self.server.trim().to_string();
        // No changes folder chosen yet: one beside the client folder is suggested.
        if self.changes.trim().is_empty() {
            if let Some(beside) = self.probe.client_dir().filter(|d| check_client(d).is_ok()).and_then(|d| d.parent().map(|p| p.join("changes"))) {
                self.changes = cfg.store_path(&beside);
            }
        }
        self.probe.config.changes.folder = self.changes.trim().to_string();
        self.client_found = match self.probe.client_dir() {
            None => Err(String::new()),
            Some(d) => check_client(&d).map(|data| {
                let mpqs = std::fs::read_dir(&data)
                    .map(|rd| rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("mpq"))).count())
                    .unwrap_or(0);
                format!("Client found: {mpqs} MPQs in {}", data.display())
            }),
        };
        self.server_found = match self.probe.server_dir() {
            None => Err(String::new()),
            Some(d) => check_server(&d).map(|files| format!("Server found: {}", files.mangosd.display())),
        };
        self.ready = folders(&mut self.probe).ok();
        self.changes_found = match self.probe.changes_dir() {
            None => Err(String::new()),
            Some(root) => {
                // Judged against the other two folders where they are known.
                let placed = match (validate(&self.probe).client, self.probe.server_dir().map(|d| check_server(&d))) {
                    (Ok(data), Some(Ok(server))) => folder::place_ok(&folder_setup(&self.probe, &data, &server, root.clone())),
                    _ if root.is_file() => Err(format!("{} is a file, not a folder.", root.display())),
                    _ => Ok(()),
                };
                placed.map(|()| match (root.is_dir(), folder::count_files(&root)) {
                    (false, _) => format!("A new folder: forge makes {}", root.display()),
                    (true, 0) => format!("Changes folder found: no changes yet in {}", root.display()),
                    (true, 1) => format!("Changes folder found: 1 changed record in {}", root.display()),
                    (true, n) => format!("Changes folder found: {n} changed records in {}", root.display()),
                })
            }
        };
        self.version += 1;
        self.db_ok = None;
        // While forge runs on these very folders there is nothing to look at.
        let look = self.ready.is_some() && (self.held || self.changed(cfg));
        self.state = if look { Check::Checking } else { Check::Waiting };
    }

    /// What is wrong with the folders, if anything.
    fn why_folders(&self) -> Option<String> {
        let folder = |name: &str, found: &Result<String, String>| match found {
            Ok(_) => None,
            Err(e) if e.is_empty() => Some(format!("Choose the {name} folder.")),
            Err(e) => Some(format!("The {name} folder: {e}")),
        };
        folder("client", &self.client_found)
            .or_else(|| folder("server", &self.server_found))
            .or_else(|| folder("changes", &self.changes_found))
    }

    /// Why Continue is greyed: the first thing in the way, or `None` when nothing is.
    fn why(&self) -> Option<String> {
        self.why_folders().or_else(|| match &self.state {
            Check::Ready(_) => None,
            Check::Waiting | Check::Checking => Some("Checking the database…".into()),
            Check::Missing(e) => Some(e.clone()),
        })
    }
}

pub struct StartPlugin;

impl Plugin for StartPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (drive, browse).chain().after(WebIn).before(WebSend));
        app.world_mut().resource_mut::<WebCalls>().0.push("start");
    }
}

/// The system folder picker, on the main thread as macOS requires.
fn browse(_main_thread: NonSendMarker, mut start: ResMut<Start>, cfg: Res<ForgeConfig>) {
    let Some(which) = start.browse.take() else {
        return;
    };
    let (title, current) = match which {
        Which::Client => ("Select the benilla client folder (the one with Data in it)", &start.client),
        Which::Server => ("Select the VMaNGOS server folder (mangosd and mangosd.conf)", &start.server),
        Which::Changes => ("Select the changes folder (forge keeps every change in it)", &start.changes),
    };
    let from = cfg.resolve(current).filter(|p| p.is_dir()).unwrap_or_else(|| cfg.base_dir());
    let picked = rfd::FileDialog::new().set_title(title).set_directory(from).pick_folder();
    if let Some(dir) = picked {
        let text = cfg.store_path(&dir);
        match which {
            Which::Client => start.client = text,
            Which::Server => start.server = text,
            Which::Changes => start.changes = text,
        }
        start.recheck(&cfg);
    }
}

fn form_json(f: &DatabaseConfig) -> Value {
    json!({
        "use_server_conf": f.use_server_conf, "host": f.host, "port": f.port, "world_db": f.world_db,
        "patch": f.patch, "user": f.user, "password": f.password, "auto_connect": f.auto_connect,
    })
}

/// The same folder, however it is written.
fn same_dir(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Everything that starts working with the folders: the servers' paths, the database, the
/// world itself.
#[derive(SystemParam)]
pub struct Begin<'w, 's> {
    commands: Commands<'w, 's>,
    db: ResMut<'w, Db>,
    world: ResMut<'w, benilla_world::schedule::WorldLive>,
    loading: ResMut<'w, crate::world::loading::Loading>,
    realmd: ResMut<'w, crate::servers::realmd::Realmd>,
    play: ResMut<'w, crate::servers::play::Play>,
}

impl Begin<'_, '_> {
    /// A server or game forge started is running (its paths can't change under it): which.
    fn running(&self) -> Option<&'static str> {
        use crate::servers::play::{PlayState, WorldState};
        use crate::servers::realmd::LoginState;
        if matches!(self.play.world, WorldState::Starting | WorldState::Running | WorldState::Stopping) {
            Some("the server")
        } else if matches!(self.realmd.state, LoginState::Starting | LoginState::Running | LoginState::Stopping) {
            Some("the login server")
        } else if matches!(self.play.state, PlayState::Waiting | PlayState::Running) {
            Some("the game")
        } else {
            None
        }
    }

    /// Put the folders to use: the servers' paths and the database connection. `first`: forge
    /// was held on the start menu, so the world starts too, behind the loading screen.
    fn start(&mut self, cfg: &ForgeConfig, ready: &Ready, first: bool) {
        self.commands.insert_resource(ready.folder.clone());
        *self.realmd = crate::servers::realmd::Realmd::new(ready.server.realmd.clone(), ready.server.realmd_conf.clone(), crate::servers::process::record_path(&cfg.path));
        *self.play = crate::servers::play::Play::new(
            ready.server.mangosd.clone(),
            ready.server.conf.clone(),
            ready.data_dir.clone(),
            crate::servers::play::find_game(cfg),
        );
        self.db.folder = Some(ready.folder.clone());
        self.db.connect(cfg.effective_db());
        if first {
            self.world.0 = true;
            self.loading.start();
        }
    }
}

/// What Continue or Apply did.
enum Applied {
    /// forge works with the folders now.
    Started,
    /// Another client folder: forge is starting itself again.
    Restarting,
}

/// Continue (held) or Apply (Settings › Folders): save the folders and put them to use.
fn apply(st: &mut Start, cfg: &mut ForgeConfig, booted: &Booted, begin: &mut Begin) -> Result<Applied, String> {
    if let Some(why) = if st.held { st.why() } else { st.why_folders() } {
        return Err(why);
    }
    let ready = st.ready.clone().ok_or("The folders aren't right yet.")?;
    let restart = !booted.0.as_deref().is_some_and(|d| same_dir(d, &ready.data_dir));
    if !st.held && !restart {
        if let Some(what) = begin.running() {
            return Err(format!("Stop {what} first (Settings › Servers): it runs from the folders in use."));
        }
    }
    // Stored as forge.toml keeps them (relative to it where they can be).
    for (which, text) in [(Which::Client, st.client.clone()), (Which::Server, st.server.clone()), (Which::Changes, st.changes.clone())] {
        let dir = cfg.resolve(&text).ok_or("A folder isn't set.")?;
        let stored = cfg.store_path(&dir);
        match which {
            Which::Client => cfg.config.client.folder = stored,
            Which::Server => cfg.config.server.folder = stored,
            Which::Changes => cfg.config.changes.folder = stored,
        }
    }
    cfg.server_conf = st.probe.server_conf.clone();
    cfg.save()?;
    // A forge.toml that couldn't be read has just been written afresh.
    cfg.error = None;
    if restart {
        relaunch(&cfg.path).map_err(|e| format!("Couldn't restart forge: {e}"))?;
        return Ok(Applied::Restarting);
    }
    begin.start(cfg, &ready, st.held);
    st.held = false;
    st.reset(cfg);
    Ok(Applied::Started)
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut start: ResMut<Start>,
    mut cfg: ResMut<ForgeConfig>,
    booted: Res<Booted>,
    mut begin: Begin,
    msgs: Res<WebMsgs>,
    mut out: ResMut<WebOut>,
    time: Res<Time<Real>>,
    mut exit: MessageWriter<AppExit>,
) {
    let st = &mut *start;
    st.topics.begin(&msgs);
    // The database settings changed elsewhere (Settings › Database): look again with them.
    if cfg.config.database != st.probe.config.database {
        st.recheck(&cfg);
    }

    // ── What the threads said ──
    let said: Vec<Said> = st.rx.lock().unwrap_or_else(|e| e.into_inner()).try_iter().collect();
    for s in said {
        match s {
            Said(version, db_ok, result) => {
                st.checking = false;
                if version == st.version {
                    st.db_ok = Some(db_ok);
                }
                if version == st.version && matches!(st.state, Check::Checking | Check::Missing(_)) {
                    st.checked = Some(version);
                    st.state = match result {
                        Ok(holds) => Check::Ready(holds),
                        Err(e) => Check::Missing(e),
                    };
                }
            }
        }
    }

    // ── The page's calls ──
    for c in msgs.calls("start.") {
        let result = match c.name {
            "start.set" => match Which::named(c.args["field"].as_str()) {
                Some(which) => {
                    let text = c.args["text"].as_str().unwrap_or("").to_string();
                    match which {
                        Which::Client => st.client = text,
                        Which::Server => st.server = text,
                        Which::Changes => st.changes = text,
                    }
                    st.recheck(&cfg);
                    Ok(())
                }
                None => Err("which folder?".to_string()),
            },
            "start.browse" => {
                st.browse = Which::named(c.args["field"].as_str());
                Ok(())
            }
            // Settings › Folders opens on the folders in use, whatever was typed last time.
            "start.reset" if !st.held => {
                st.error = None;
                st.reset(&cfg);
                Ok(())
            }
            "start.reset" => Ok(()),
            "start.database" if !st.held => Err("The connection is under Settings › Database.".to_string()),
            "start.database" => {
                let v = &c.args["form"];
                let base = cfg.effective_db();
                let text = |k: &str, d: &str| v[k].as_str().unwrap_or(d).trim().to_string();
                let db = &mut cfg.config.database;
                db.use_server_conf = v["use_server_conf"].as_bool().unwrap_or(db.use_server_conf);
                if !db.use_server_conf {
                    db.host = text("host", &base.host);
                    db.port = v["port"].as_u64().map_or(base.port, |p| p.clamp(1, 65535) as u16);
                    db.world_db = text("world_db", &base.world_db);
                    db.patch = v["patch"].as_u64().map_or(base.patch, |p| p.min(10) as u32);
                    db.user = text("user", &base.user);
                    // A password is kept as typed (spaces and all).
                    db.password = v["password"].as_str().unwrap_or(&base.password).to_string();
                }
                st.recheck(&cfg);
                Ok(())
            }
            "start.continue" => {
                let done = apply(st, &mut cfg, &booted, &mut begin);
                st.error = done.as_ref().err().cloned();
                done.map(|applied| {
                    if matches!(applied, Applied::Restarting) {
                        exit.write(AppExit::Success);
                    }
                })
            }
            "start.quit" => {
                exit.write(AppExit::Success);
                Ok(())
            }
            other => Err(format!("forge has no \"{other}\"")),
        };
        out.reply(c.id, result.map(|()| Value::Null));
    }

    // ── Check the database and the changes folder: when what they depend on changed, and every
    // couple of seconds while something is in the way ──
    let now = time.elapsed_secs_f64();
    let wanted = match &st.state {
        Check::Checking => st.checked != Some(st.version),
        Check::Missing(_) => st.checked != Some(st.version) || now - st.checked_at > RECHECK_EVERY,
        _ => false,
    };
    if let (Some(ready), false, true) = (&st.ready, st.checking, wanted) {
        st.checking = true;
        st.checked_at = now;
        let (db, folder, tx, version) = (st.probe.effective_db(), ready.folder.clone(), st.tx.clone(), st.version);
        std::thread::spawn(move || {
            let ok = folder::login(&db).is_ok();
            let _ = tx.send(Said(version, ok, folder::check(&db, &folder)));
        });
    }

    // ── The page ──
    let found = |text: &str, found: &Result<String, String>| {
        json!({ "text": text, "ok": found.is_ok(), "note": found.as_ref().map_or_else(|e| e.clone(), |m| m.clone()) })
    };
    let (state, note) = match &st.state {
        Check::Waiting => ("waiting", String::new()),
        Check::Checking => ("checking", "Checking the database…".to_string()),
        Check::Missing(e) => ("missing", e.clone()),
        Check::Ready(holds) => ("ready", holds.clone()),
    };
    let (conf, conf_error) = match &st.probe.server_conf {
        Some(Ok(conf)) => (Some(form_json(&st.probe.config.database.with_server_conf(conf))), None),
        Some(Err(e)) => (None, Some(e.clone())),
        None => (None, None),
    };
    let changed = st.changed(&cfg);
    // Another client folder is the one change that takes a restart.
    let restart = st.ready.as_ref().is_some_and(|r| !booted.0.as_deref().is_some_and(|d| same_dir(d, &r.data_dir)));
    let why = if st.held {
        st.why()
    } else {
        st.why_folders().or_else(|| (changed && !restart).then(|| begin.running()).flatten().map(|what| format!("Stop {what} first (Settings › Servers): it runs from the folders in use.")))
    };
    let value = json!({
        "held": st.held,
        "config": cfg.path.display().to_string(),
        "client": found(&st.client, &st.client_found),
        "server": found(&st.server, &st.server_found),
        "changes": found(&st.changes, &st.changes_found),
        "ready": { "state": state, "note": note },
        "database": { "form": form_json(&st.probe.effective_db()), "conf": conf, "conf_error": conf_error, "ok": st.db_ok },
        "why": why,
        "changed": changed,
        "restart": restart && (st.held || changed),
        "error": st.error,
    });
    st.topics.set(&mut out, "start", value);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_found_by_its_name() {
        assert!(Which::named(Some("server")) == Some(Which::Server));
        assert!(Which::named(Some("changes")) == Some(Which::Changes));
        assert!(Which::named(Some("other")).is_none() && Which::named(None).is_none());
    }

    #[test]
    fn a_folder_is_the_same_however_it_is_written() {
        let here = std::env::temp_dir();
        assert!(same_dir(&here, &here.join(".")));
        assert!(!same_dir(&here, &here.join("forge-no-such-folder")));
    }
}
