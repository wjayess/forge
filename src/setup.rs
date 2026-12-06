//! The start menu and the folders: forge works only with the client folder, the server folder
//! and its sandbox all found (Jacob's rule: forge never runs without its sandbox).
//!
//! forge always opens on its start menu ([`Start::held`]: nothing is connected, the engine is
//! told there is no world, the view stays black), a popup over the dimmed program
//! (`ui/src/shell/start.tsx`). It checks the client and server folders and the sandbox, builds
//! or rebuilds the sandbox, and Continue starts the world behind the loading screen. The
//! sandbox is always `sandbox` beside forge ([`ForgeConfig::sandbox_dir`]): nobody picks it
//! and nothing shows where it is. Settings › Folders is the same two folders while forge
//! runs: Apply puts another server folder to use at once.
//!
//! The one thing that takes a restart is another *client* folder: benilla's engine opens the
//! client's MPQs once, as it starts, and a process opens its window system once. forge then
//! saves forge.toml and starts itself again ([`relaunch`]), on the start menu again.
//!
//! - topic `start`: the two folders with their verdicts, the database form, the sandbox's
//!   state and build progress, `held`, `why` (why Continue or Apply is greyed, shown in
//!   yellow under it), `changed` and `restart` (what Apply would do);
//! - calls `start.set {field, text}`, `start.browse {field}`, `start.reset`,
//!   `start.database {form}`, `start.build`, `start.continue` (Continue, or Apply), `start.quit`.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use bevy::ecs::system::{NonSendMarker, SystemParam};
use bevy::prelude::*;
use serde_json::{json, Value};

use crate::config::{read_server_conf, DatabaseConfig, ForgeConfig};
use crate::db::Db;
use crate::sandbox::{self, Progress, SandboxSetup};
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
    pub sandbox: SandboxSetup,
}

/// Where the sandbox's parts are, from forge.toml and the two checked folders
/// (`cfg.server_conf` already read).
pub fn sandbox_setup(cfg: &ForgeConfig, data_dir: &Path, server: &ServerFiles) -> SandboxSetup {
    let conf = match &cfg.server_conf {
        Some(Ok(c)) => Some(c),
        _ => None,
    };
    let sb = &cfg.config.sandbox;
    SandboxSetup {
        root: cfg.sandbox_dir(),
        client_data: data_dir.to_path_buf(),
        server_data: cfg.server_data_dir(&server.mangosd, &server.conf),
        world_db: sb.world_db.clone(),
        meta_db: sb.meta_db.clone(),
        mangosd: server.mangosd.clone(),
        server_conf: server.conf.clone(),
        characters_source: conf.and_then(|c| c.characters_db.clone()).unwrap_or_else(|| "characters".into()),
        logs_source: conf.and_then(|c| c.logs_db.clone()).unwrap_or_else(|| "logs".into()),
        characters_db: sb.characters_db.clone(),
        logs_db: sb.logs_db.clone(),
        test_realm: sb.test_realm.clone(),
        sql_folder: cfg.publish_sql_dir(),
    }
}

/// The folders, without the sandbox's own check: what is found, or the first thing that
/// isn't, as a sentence. Reads mangosd.conf into `cfg.server_conf`.
fn folders(cfg: &mut ForgeConfig) -> Result<Ready, String> {
    let check = validate(cfg);
    let data_dir = check.client.map_err(|e| format!("The client folder: {e}"))?;
    let server = check.server.map_err(|e| format!("The server folder: {e}"))?;
    // The server's own database settings, used unless forge.toml says otherwise.
    cfg.server_conf = Some(read_server_conf(&server.conf));
    let sandbox = sandbox_setup(cfg, &data_dir, &server);
    Ok(Ready { data_dir, server, sandbox })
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
}

impl Which {
    fn named(name: Option<&str>) -> Option<Self> {
        match name? {
            "client" => Some(Self::Client),
            "server" => Some(Self::Server),
            _ => None,
        }
    }
}

/// The sandbox at the folders as typed.
#[derive(Clone, PartialEq)]
enum SandboxCheck {
    /// Nothing to look for: the folders aren't right yet, or they are the ones in use.
    Waiting,
    Checking,
    /// Not there (or not reachable): why.
    Missing(String),
    Building,
    Ready(String),
}

/// What the checking and building threads say.
enum Said {
    /// For a version: did forge's login work, how many entries the history holds, and is
    /// the sandbox there.
    Checked(u64, bool, u64, Result<String, String>),
    Progress(Progress),
    Built(Result<(), String>),
}

/// Seconds between two looks for a sandbox that isn't there (it may be the database that was
/// off: starting it is enough, nothing needs clicking).
const RECHECK_EVERY: f64 = 2.0;

#[derive(Resource)]
pub struct Start {
    /// forge is waiting on the start menu (always, as it opens): nothing is connected and the
    /// world is held back.
    pub held: bool,
    /// forge.toml with the folders as typed, mangosd.conf read from there.
    probe: ForgeConfig,
    /// The two folders as typed (relative to forge.toml, as the file has them).
    client: String,
    server: String,
    /// The two folders' verdicts: what was found, or why not (empty = nothing typed).
    client_found: Result<String, String>,
    server_found: Result<String, String>,
    /// Both folders are right: what the editor would work with.
    ready: Option<Ready>,
    state: SandboxCheck,
    progress: Option<Progress>,
    /// Why the last build failed: said until the next build or another folder (the checks
    /// every couple of seconds would otherwise put "not built yet" over it).
    build_error: Option<String>,
    /// forge's database login at the settings as typed: `None` = not tried yet.
    db_ok: Option<bool>,
    /// Entries in the sandbox's history when last looked: Start over is offered for a
    /// missing sandbox only when there is something to forget.
    history: u64,
    /// Counts what the sandbox check depends on (folders, database): an answer for an older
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
            client_found: Err(String::new()),
            server_found: Err(String::new()),
            ready: None,
            state: SandboxCheck::Waiting,
            progress: None,
            build_error: None,
            db_ok: None,
            history: 0,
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
        self.recheck(cfg);
    }

    /// Something typed differs from what forge.toml has (and forge uses).
    fn changed(&self, cfg: &ForgeConfig) -> bool {
        self.client.trim() != cfg.config.client.folder || self.server.trim() != cfg.config.server.folder
    }

    /// Work the folders out again from what is typed.
    fn recheck(&mut self, cfg: &ForgeConfig) {
        self.probe = cfg.clone();
        self.probe.config.client.folder = self.client.trim().to_string();
        self.probe.config.server.folder = self.server.trim().to_string();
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
        self.version += 1;
        self.build_error = None;
        self.db_ok = None;
        if self.state != SandboxCheck::Building {
            // While forge runs on these very folders the Sandbox tab says how its sandbox is.
            let look = self.ready.is_some() && (self.held || self.changed(cfg));
            self.state = if look { SandboxCheck::Checking } else { SandboxCheck::Waiting };
        }
    }

    /// What is wrong with the two folders, if anything.
    fn why_folders(&self) -> Option<String> {
        let folder = |name: &str, found: &Result<String, String>| match found {
            Ok(_) => None,
            Err(e) if e.is_empty() => Some(format!("Choose the {name} folder.")),
            Err(e) => Some(format!("The {name} folder: {e}")),
        };
        folder("client", &self.client_found).or_else(|| folder("server", &self.server_found))
    }

    /// Why Continue is greyed: the first thing in the way, or `None` when nothing is.
    fn why(&self) -> Option<String> {
        self.why_folders().or_else(|| match &self.state {
            SandboxCheck::Ready(_) => None,
            SandboxCheck::Waiting | SandboxCheck::Checking => Some("Looking for the sandbox…".into()),
            SandboxCheck::Building => Some("The sandbox is being built…".into()),
            SandboxCheck::Missing(e) => Some(self.build_error.clone().unwrap_or_else(|| e.clone())),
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
    };
    let from = cfg.resolve(current).filter(|p| p.is_dir()).unwrap_or_else(|| cfg.base_dir());
    let picked = rfd::FileDialog::new().set_title(title).set_directory(from).pick_folder();
    if let Some(dir) = picked {
        let text = cfg.store_path(&dir);
        match which {
            Which::Client => start.client = text,
            Which::Server => start.server = text,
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
    loading: ResMut<'w, crate::loading::Loading>,
    realmd: ResMut<'w, crate::realmd::Realmd>,
    live: ResMut<'w, crate::live::Live>,
    play: ResMut<'w, crate::play::Play>,
    realm: Res<'w, crate::testrealm::TestRealm>,
}

impl Begin<'_, '_> {
    /// A server or game forge started is running (its paths can't change under it): which.
    fn running(&self) -> Option<&'static str> {
        use crate::live::WorldState;
        use crate::play::PlayState;
        use crate::realmd::LoginState;
        let game = |s: &PlayState| matches!(s, PlayState::Waiting | PlayState::Running);
        if self.realm.busy() {
            Some("the test realm")
        } else if matches!(self.live.world, WorldState::Starting | WorldState::Running | WorldState::Stopping) {
            Some("the real server")
        } else if matches!(self.realmd.state, LoginState::Starting | LoginState::Running | LoginState::Stopping) {
            Some("the login server")
        } else if game(&self.play.state) || game(&self.live.state) {
            Some("the game")
        } else {
            None
        }
    }

    /// Put the folders to use: the servers' paths and the database connection. `first`: forge
    /// was held on the start menu, so the world starts too, behind the loading screen.
    fn start(&mut self, cfg: &ForgeConfig, ready: &Ready, first: bool) {
        self.commands.insert_resource(ready.sandbox.clone());
        *self.realmd = crate::realmd::Realmd::new(ready.server.realmd.clone(), ready.server.realmd_conf.clone(), crate::process::record_path(&cfg.path));
        *self.live = crate::live::Live::new(ready.server.mangosd.clone(), ready.server.conf.clone(), ready.data_dir.clone());
        *self.play = crate::play::Play::new(cfg);
        self.db.setup = Some(ready.sandbox.clone());
        self.db.sql_folder = Some(cfg.publish_sql_dir());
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
    for (which, text) in [(Which::Client, st.client.clone()), (Which::Server, st.server.clone())] {
        let dir = cfg.resolve(&text).ok_or("A folder isn't set.")?;
        let stored = cfg.store_path(&dir);
        match which {
            Which::Client => cfg.config.client.folder = stored,
            _ => cfg.config.server.folder = stored,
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
    if cfg.config.database != st.probe.config.database
        || cfg.config.sandbox.db_user != st.probe.config.sandbox.db_user
        || cfg.config.sandbox.db_password != st.probe.config.sandbox.db_password
    {
        st.recheck(&cfg);
    }

    // ── What the threads said ──
    let said: Vec<Said> = st.rx.lock().unwrap_or_else(|e| e.into_inner()).try_iter().collect();
    for s in said {
        match s {
            Said::Checked(version, db_ok, history, result) => {
                st.checking = false;
                if version == st.version {
                    st.db_ok = Some(db_ok);
                    st.history = history;
                }
                if version == st.version && matches!(st.state, SandboxCheck::Checking | SandboxCheck::Missing(_)) {
                    st.checked = Some(version);
                    st.state = match result {
                        Ok(built) => SandboxCheck::Ready(built),
                        Err(e) => SandboxCheck::Missing(e),
                    };
                }
            }
            Said::Progress(p) => st.progress = Some(p),
            Said::Built(result) => {
                st.progress = None;
                st.state = match result {
                    // Looked at again, as a launch would.
                    Ok(()) => SandboxCheck::Checking,
                    Err(e) => {
                        let e = format!("Building the sandbox failed: {e}");
                        st.build_error = Some(e.clone());
                        SandboxCheck::Missing(e)
                    }
                };
                // Nothing is known about the new sandbox until it is looked at again.
                st.checked = None;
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
                }
                cfg.config.sandbox.db_user = text("user", &base.user);
                // A password is kept as typed (spaces and all).
                cfg.config.sandbox.db_password = v["password"].as_str().unwrap_or(&base.password).to_string();
                st.recheck(&cfg);
                Ok(())
            }
            "start.build" if !st.held => Err("The sandbox forge runs on is built under Settings › Sandbox.".to_string()),
            // Build it, or build it again: the history's changes are made again on top
            // (`fresh` = Start over: the history is cleared instead).
            "start.build" => match (&st.ready, &st.state) {
                (_, SandboxCheck::Building) => Err("It is being built.".to_string()),
                (None, _) => Err("Choose the client and server folders first.".to_string()),
                (Some(ready), _) => {
                    st.state = SandboxCheck::Building;
                    st.progress = None;
                    st.build_error = None;
                    let (db, setup, tx) = (st.probe.effective_db(), ready.sandbox.clone(), st.tx.clone());
                    let fresh = c.args["fresh"].as_bool().unwrap_or(false);
                    std::thread::spawn(move || {
                        let built = sandbox::login(&db).and_then(|mut conn| {
                            sandbox::ensure_meta(&mut conn, &db, &setup)?;
                            let progress = tx.clone();
                            sandbox::build(&mut conn, &db.world_db, &setup, fresh, move |p| {
                                let _ = progress.send(Said::Progress(p));
                            })
                            .map(|_| ())
                        });
                        let _ = tx.send(Said::Built(built));
                    });
                    Ok(())
                }
            },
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

    // ── Look for the sandbox: when what it depends on changed, and every couple of seconds
    // while it isn't there ──
    let now = time.elapsed_secs_f64();
    let wanted = match &st.state {
        SandboxCheck::Checking => st.checked != Some(st.version),
        SandboxCheck::Missing(_) => st.checked != Some(st.version) || now - st.checked_at > RECHECK_EVERY,
        _ => false,
    };
    if let (Some(ready), false, true) = (&st.ready, st.checking, wanted) {
        st.checking = true;
        st.checked_at = now;
        let (db, setup, tx, version) = (st.probe.effective_db(), ready.sandbox.clone(), st.tx.clone(), st.version);
        std::thread::spawn(move || {
            let (ok, history, result) = match sandbox::login(&db) {
                Ok(mut conn) => {
                    // `check` makes the history's tables when they are missing.
                    let result = sandbox::check(&db, &setup);
                    (true, sandbox::history_size(&mut conn, &setup), result)
                }
                Err(e) => (false, 0, Err(format!("The database isn't reachable: {e}"))),
            };
            let _ = tx.send(Said::Checked(version, ok, history, result));
        });
    }

    // ── The page ──
    let found = |text: &str, found: &Result<String, String>| {
        json!({ "text": text, "ok": found.is_ok(), "note": found.as_ref().map_or_else(|e| e.clone(), |m| m.clone()) })
    };
    let (state, note) = match &st.state {
        SandboxCheck::Waiting => ("waiting", String::new()),
        SandboxCheck::Checking => ("checking", "Looking for the sandbox…".to_string()),
        SandboxCheck::Missing(e) => ("missing", st.build_error.clone().unwrap_or_else(|| e.clone())),
        SandboxCheck::Building => ("building", "Building the sandbox…".to_string()),
        SandboxCheck::Ready(built) => ("ready", format!("Built {built}")),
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
        "sandbox": {
            "state": state,
            "note": note,
            "history": st.history,
            "progress": st.progress.as_ref().map(|p| json!({ "stage": p.stage, "done": p.done, "total": p.total })),
        },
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
        assert!(Which::named(Some("sandbox")).is_none());
        assert!(Which::named(Some("other")).is_none() && Which::named(None).is_none());
    }

    #[test]
    fn a_folder_is_the_same_however_it_is_written() {
        let here = std::env::temp_dir();
        assert!(same_dir(&here, &here.join(".")));
        assert!(!same_dir(&here, &here.join("forge-no-such-folder")));
    }
}
