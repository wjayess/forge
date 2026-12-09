//! Rows changed outside forge, and VMaNGOS' own updates: the snapshot's checks, what the
//! Changes window lists (each row with Keep and Discard), and running the server databases'
//! migrations ([`crate::changes::snapshot`], [`crate::changes::updates`]).
//!
//! A check, a new snapshot and an import each run on a thread and a login of their own (they
//! take seconds, and the worker keeps answering meanwhile). The thread hands what it did back
//! through the session's [`Inbox`], so it is dealt with on the worker's thread like any job.

use super::*;
use crate::changes::updates::{self, Logins, Updates};

/// What an import thread did.
struct Import {
    /// Rows were changed outside forge since the last check: nothing was run.
    refused: Option<snapshot::Checked>,
    /// The updates that ran, by id.
    ran: Vec<String>,
    /// The one that failed, and why (the ones after it didn't run).
    failed: Option<String>,
    /// How many rows the updates changed.
    changed: usize,
    /// Those on records forge has changes for (all of them).
    ours: Vec<snapshot::Outside>,
    /// Tables the updates made or reshaped, which weren't compared.
    notes: Vec<String>,
    /// The new snapshot.
    snapshot: Option<(Vec<u8>, snapshot::Info)>,
}

/// The VMaNGOS updates the server's databases haven't had, for the Changes window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdatesState {
    /// The folder they're read from.
    pub folder: Option<String>,
    /// Each update's id, database ("world", "characters"…) and what it says it does, oldest
    /// first.
    pub pending: Vec<(String, &'static str, String)>,
    /// Why they couldn't be listed.
    pub error: String,
    /// "Running update 2 of 5…" while an import runs; empty when none is.
    pub running: String,
}

/// What a snapshot thread read.
enum Scan {
    /// A new snapshot file's bytes.
    Taken(Vec<u8>, snapshot::Info),
    Checked(snapshot::Checked),
}

/// One row changed outside forge that forge doesn't track, for the Changes window.
#[derive(Clone, Debug, PartialEq)]
pub struct OutsideRow {
    /// Names it for [`Db::keep_outside`] and [`Db::discard_outside`].
    pub token: String,
    /// "creature_template 448 / 0".
    pub what: String,
    /// "added", "changed" or "deleted".
    pub how: &'static str,
    /// A changed row's columns.
    pub detail: String,
    /// Changed by a VMaNGOS update forge ran, on a record forge has changes for.
    pub update: bool,
}

/// The rows changed outside forge and the snapshot they were found with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutsideState {
    /// The first [`OUTSIDE_SHOWN`].
    pub rows: Vec<OutsideRow>,
    pub total: usize,
    /// Tables that couldn't be compared, each with why.
    pub notes: Vec<String>,
    /// What a thread is doing now ("Checking…"); empty when none is.
    pub busy: &'static str,
    /// The snapshot file, when there is one.
    pub snapshot: Option<snapshot::Info>,
}

/// How many rows changed outside forge the page is sent.
const OUTSIDE_SHOWN: usize = 200;

/// Numbers the snapshot and import threads, so an answer for a connection since closed is dropped.
static JOBS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Session {
    /// Keep a row changed outside forge: it becomes one of forge's changes. (A row a VMaNGOS
    /// update changed stays as the update made it: the snapshot has it already.)
    pub(super) fn keep_outside(&mut self, token: &str) {
        if let Some((at, o)) = self.outside_row(token) {
            let what = crate::changes::history::key_text(&o.table, &o.key);
            if self.watch.updated.contains(token) {
                self.outside_done(at);
                self.notice(format!("{what}: kept as the update made it."));
            } else {
                match self.history.keep(&mut self.conn, &o) {
                    Ok(_) => {
                        self.outside_done(at);
                        // The world and the editors were read before it changed.
                        self.everything_changed(false, format!("{what}: kept. It is one of your changes now. Ctrl+Z undoes it."));
                    }
                    Err(e) => self.notice(format!("Not kept. {e}")),
                }
                self.send_history();
            }
        }
        self.send_outside();
        self.send(DbEvent::FolderDone);
    }

    /// Discard a row changed outside forge: it is written back to what the snapshot has (a
    /// row a VMaNGOS update changed: to what it was before the update), a change of forge's
    /// like any other.
    pub(super) fn discard_outside(&mut self, token: &str) {
        if let Some((at, o)) = self.outside_row(token) {
            let what = crate::changes::history::key_text(&o.table, &o.key);
            let update = self.watch.updated.contains(token);
            let written = if update { self.history.discard_update(&mut self.conn, &o) } else { self.history.discard(&mut self.conn, &o) };
            match written {
                Ok(true) => {
                    self.outside_done(at);
                    self.after_latest(match update {
                        true => format!("{what}: put back to before the update. Ctrl+Z undoes it."),
                        false => format!("{what}: discarded. Ctrl+Z undoes it."),
                    });
                }
                Ok(false) => {
                    self.outside_done(at);
                    self.notice(match update {
                        true => format!("{what} is as it was before the update already."),
                        false => format!("{what} is as the snapshot has it already."),
                    });
                }
                Err(e) => self.notice(format!("Not discarded. {e}")),
            }
            self.send_history();
        }
        self.send_outside();
        self.send(DbEvent::FolderDone);
    }

    /// The listed row with this token, and where it is in the list.
    fn outside_row(&self, token: &str) -> Option<(usize, snapshot::Outside)> {
        let at = self.watch.rows.iter().position(|(t, _)| t == token)?;
        Some((at, self.watch.rows[at].1.clone()))
    }

    /// One row changed outside forge was kept or discarded.
    pub(super) fn outside_done(&mut self, at: usize) {
        let (token, _) = self.watch.rows.remove(at);
        self.watch.updated.remove(&token);
        self.watch.total = self.watch.total.saturating_sub(1);
    }

    /// List the VMaNGOS updates the server's databases haven't had (`None`: no folder was
    /// found).
    pub(super) fn updates_in(&mut self, updates: Option<Updates>) {
        self.watch.updates_from = updates;
        self.list_updates();
    }

    /// List the VMaNGOS updates not run yet, from the folder last asked for.
    fn list_updates(&mut self) {
        let running = std::mem::take(&mut self.watch.updates.running);
        self.watch.updates = match &self.watch.updates_from {
            None => UpdatesState {
                error: "The VMaNGOS source's sql/migrations folder wasn't found: pick it.".into(),
                ..Default::default()
            },
            Some(from) => {
                let folder = Some(from.folder.display().to_string());
                match updates::pending(&mut Logins::new(&mut self.conn, from), from) {
                    Ok(list) => UpdatesState { folder, pending: list.into_iter().map(|u| (u.id, u.db.word(), u.what)).collect(), ..Default::default() },
                    Err(error) => UpdatesState { folder, error, ..Default::default() },
                }
            }
        };
        self.watch.updates.running = running;
        self.send(DbEvent::Updates(self.watch.updates.clone()));
    }

    /// Run the VMaNGOS updates not run yet, every database's, on a thread and logins of its own:
    /// the world database is checked against the snapshot first (anything changed outside
    /// forge must be answered before, so an update's rows are never mixed with others), then
    /// each update runs on its database, oldest first, then what they changed in the world is
    /// compared with the snapshot and a new one is taken. The answer comes back as a
    /// [`Session::imported`].
    pub(super) fn import(&mut self, from: Updates) {
        if !self.watch.busy.is_empty() {
            return self.notice("forge is still reading the database: try again in a moment.");
        }
        let waiting = self.watch.total + self.history.clashes().len();
        if waiting > 0 {
            return self.notice(format!(
                "Answer the {waiting} row(s) changed outside forge first (Changes): the update's rows mustn't be mixed with them. Nothing was run."
            ));
        }
        if !self.watch.file.is_file() {
            return self.notice("There's no snapshot yet to compare the update with: take one first (Changes › Snapshot).");
        }
        let tracked = match self.tracked_rows() {
            Ok(t) => t,
            Err(e) => return self.notice(format!("Reading the changes folder: {e}")),
        };
        let ours: HashSet<String> = match self.history.files(&mut self.conn) {
            Ok(files) => files.into_iter().collect(),
            Err(e) => return self.notice(format!("Reading the changes folder: {e}")),
        };
        let job = JOBS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stamp = self.history.stamp();
        let (cfg, world, tag, file, inbox) = (self.cfg.clone(), self.world.clone(), self.watch.tag.clone(), self.watch.file.clone(), self.inbox.clone());
        let started = std::thread::Builder::new().name("forge-import".into()).spawn(move || {
            let run = || -> Result<Import, String> {
                let mut conn = folder::login(&cfg)?;
                let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
                let shape = crate::changes::history::Tables::read(&mut conn, &world).map_err(|e| e.to_string())?;
                let before = snapshot::check(&mut conn, &world, &tag, &bytes, &shape, &tracked, HashSet::new())?;
                let nothing = |refused| Import { refused, ran: Vec::new(), failed: None, changed: 0, ours: Vec::new(), notes: Vec::new(), snapshot: None };
                if before.total > 0 {
                    return Ok(nothing(Some(before)));
                }
                let mut logins = Logins::new(&mut conn, &from);
                let list = updates::pending(&mut logins, &from)?;
                if list.is_empty() {
                    return Ok(nothing(None));
                }
                let (mut ran, mut failed) = (Vec::new(), None);
                for (i, u) in list.iter().enumerate() {
                    let of = list.len();
                    inbox.ask(move |s| s.import_step(job, i, of));
                    if let Err(e) = updates::run(&mut logins, u) {
                        failed = Some(format!("{} ({}): {e}", u.id, u.db.word()));
                        break;
                    }
                    ran.push(u.id.clone());
                }
                drop(logins);
                // What they changed: the rows on records forge has changes for are all kept.
                let shape = crate::changes::history::Tables::read(&mut conn, &world).map_err(|e| e.to_string())?;
                let after = snapshot::check(&mut conn, &world, &tag, &bytes, &shape, &tracked, ours.clone())?;
                let mine: Vec<snapshot::Outside> =
                    after.rows.into_iter().filter(|o| ours.contains(&crate::changes::content::Id::of(&o.table, &o.key).file())).collect();
                let taken = snapshot::take(&mut conn, &world, &tag, &shape, &tracked)?;
                Ok(Import { refused: None, ran, failed, changed: after.total, ours: mine, notes: after.notes, snapshot: Some(taken) })
            };
            let result = run();
            inbox.ask(move |s| s.imported(job, stamp, result));
        });
        if let Err(e) = started {
            return self.notice(format!("The update wasn't run: {e}"));
        }
        self.watch.job = job;
        self.watch.busy = "Running the update…";
        self.watch.updates.running = "Starting…".into();
        self.send(DbEvent::Updates(self.watch.updates.clone()));
        self.send_outside();
    }

    /// How far an import got (from its thread).
    fn import_step(&mut self, job: u64, done: usize, of: usize) {
        if job == self.watch.job && !self.watch.updates.running.is_empty() {
            self.watch.updates.running = format!("Running update {} of {of}…", done + 1);
            self.send(DbEvent::Updates(self.watch.updates.clone()));
        }
    }

    /// An import thread's answer (one for a connection since closed is dropped).
    fn imported(&mut self, job: u64, stamp: u64, result: Result<Import, String>) {
        if job != self.watch.job {
            return;
        }
        self.watch.busy = "";
        self.watch.updates.running.clear();
        let said = match result {
            Err(e) => format!("The update wasn't run: {e}"),
            Ok(Import { refused: Some(found), .. }) => {
                let n = found.total;
                self.found_outside(found);
                format!("{n} row(s) were changed outside forge since the last check: answer them first (Changes). Nothing was run.")
            }
            Ok(Import { ran, failed: None, .. }) if ran.is_empty() => "There are no new updates to run.".to_string(),
            Ok(imp) => {
                let mut parts = vec![format!(
                    "Ran {} VMaNGOS update{}: {} row{} changed",
                    imp.ran.len(),
                    if imp.ran.len() == 1 { "" } else { "s" },
                    imp.changed,
                    if imp.changed == 1 { "" } else { "s" }
                )];
                // forge wrote meanwhile: the new snapshot may hold some of it as if it weren't
                // forge's, so it is taken again below.
                let again = self.history.stamp() != stamp;
                if let Some((bytes, info)) = imp.snapshot.filter(|_| !again) {
                    match crate::changes::store::replace_file(&self.watch.file, &bytes) {
                        Ok(()) => self.watch.info = Some(info),
                        Err(e) => parts.push(format!("the new snapshot wasn't saved ({}: {e})", self.watch.file.display())),
                    }
                }
                self.watch.rows = imp.ours.into_iter().map(|o| (History::key_hash(&crate::changes::content::Id::of(&o.table, &o.key), &o.key), o)).collect();
                self.watch.updated = self.watch.rows.iter().map(|(t, _)| t.clone()).collect();
                self.watch.total = self.watch.rows.len();
                self.watch.notes = imp.notes;
                if self.watch.total > 0 {
                    parts.push(format!("{} on records you changed", self.watch.total));
                }
                // Columns forge changed that the update changed too are clashes.
                match self.history.sync(&mut self.conn) {
                    Ok(done) if done.clashes > 0 => parts.push(format!("{} over your own changes", done.clashes)),
                    Ok(_) => {}
                    Err(e) => parts.push(format!("the changes folder wasn't checked ({e})")),
                }
                let mut text = parts.join(", ");
                text.push('.');
                if self.watch.total > 0 || !self.history.clashes().is_empty() {
                    text.push_str(" Changes lists them: Keep takes the update's, Discard puts yours back.");
                }
                if let Some(f) = imp.failed {
                    text.push_str(&format!(" Stopped at update {f}: the ones before it ran, the rest didn't."));
                }
                self.send(DbEvent::Wrote);
                self.send_history();
                self.everything_changed(false, text);
                if again {
                    self.scan(true, false);
                }
                String::new()
            }
        };
        if !said.is_empty() {
            self.notice(said);
        }
        self.list_updates();
        self.send_outside();
    }

    /// A check's rows become the list of rows changed outside forge, after the ones a VMaNGOS
    /// update changed (still listed: the snapshot has them as the update left them).
    pub(super) fn found_outside(&mut self, found: snapshot::Checked) {
        let updated = &self.watch.updated;
        let mut rows: Vec<(String, snapshot::Outside)> = self.watch.rows.drain(..).filter(|(t, _)| updated.contains(t)).collect();
        let kept = rows.len();
        rows.extend(found.rows.into_iter().map(|o| (History::key_hash(&crate::changes::content::Id::of(&o.table, &o.key), &o.key), o)));
        self.watch.rows = rows;
        self.watch.total = kept + found.total;
        self.watch.notes = found.notes;
        self.watch.info = Some(found.info);
    }

    pub(super) fn send_outside(&self) {
        let w = &self.watch;
        let rows = w
            .rows
            .iter()
            .take(OUTSIDE_SHOWN)
            .map(|(token, o)| OutsideRow {
                token: token.clone(),
                what: crate::changes::history::key_text(&o.table, &o.key),
                how: o.how(),
                detail: o.detail(),
                update: w.updated.contains(token),
            })
            .collect();
        self.send(DbEvent::Outside(OutsideState { rows, total: w.total, notes: w.notes.clone(), busy: w.busy, snapshot: w.info }));
    }

    /// The rows forge tracks, for a snapshot thread.
    pub(super) fn tracked_rows(&mut self) -> Result<Vec<snapshot::Tracked>, String> {
        let rows = self.history.tracked(&mut self.conn).map_err(|e| e.to_string())?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, key, change)| Some(snapshot::Tracked { table: id.table, key, change: change? }))
            .collect())
    }

    /// Start reading the world database against the snapshot, on a thread and a login of its own
    /// (it takes seconds, and the worker keeps answering meanwhile). `fresh`, or no snapshot yet:
    /// a new snapshot is taken instead. `asked`: the user pressed the button, so finding
    /// nothing is said too. The answer comes back as [`Session::scanned`].
    pub(super) fn scan(&mut self, fresh: bool, asked: bool) {
        if !self.watch.busy.is_empty() {
            return;
        }
        let tracked = match self.tracked_rows() {
            Ok(t) => t,
            Err(e) => {
                self.notice(format!("Reading the changes folder: {e}"));
                return;
            }
        };
        let fresh = fresh || !self.watch.file.is_file();
        let job = JOBS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stamp = self.history.stamp();
        let (cfg, world, tag, file, inbox) = (self.cfg.clone(), self.world.clone(), self.watch.tag.clone(), self.watch.file.clone(), self.inbox.clone());
        let started = std::thread::Builder::new().name("forge-snapshot".into()).spawn(move || {
            let read = || -> Result<Scan, String> {
                let mut conn = folder::login(&cfg)?;
                let shape = crate::changes::history::Tables::read(&mut conn, &world).map_err(|e| e.to_string())?;
                if fresh {
                    let (bytes, info) = snapshot::take(&mut conn, &world, &tag, &shape, &tracked)?;
                    return Ok(Scan::Taken(bytes, info));
                }
                let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
                snapshot::check(&mut conn, &world, &tag, &bytes, &shape, &tracked, HashSet::new()).map(Scan::Checked)
            };
            let result = read();
            inbox.ask(move |s| s.scanned(job, stamp, asked, result));
        });
        if let Err(e) = started {
            self.notice(format!("The world database wasn't read: {e}"));
            return;
        }
        self.watch.job = job;
        self.watch.busy = if fresh { "Taking a snapshot…" } else { "Checking…" };
        self.send_outside();
    }

    /// A snapshot thread's answer (one for a connection since closed is dropped).
    fn scanned(&mut self, job: u64, stamp: u64, asked: bool, result: Result<Scan, String>) {
        if job != self.watch.job {
            return;
        }
        let rows = |n: usize| if n == 1 { "1 row was".to_string() } else { format!("{n} rows were") };
        self.watch.busy = "";
        match result {
            Err(e) => {
                self.notice(format!(
                    "Changes made outside forge weren't looked for: {e}. If the snapshot can't be used, take a new one (Changes)."
                ));
            }
            Ok(Scan::Taken(bytes, info)) => {
                // forge wrote to the game while it was read: some rows may be in as forge left
                // them, so it is read again.
                if self.history.stamp() != stamp {
                    self.scan(true, asked);
                    return;
                }
                let said = match crate::changes::store::replace_file(&self.watch.file, &bytes) {
                    Ok(()) => {
                        self.watch.info = Some(info);
                        // New snapshot accepts everything; one taken again after an update keeps
                        // the update's rows listed.
                        if asked {
                            self.watch.updated.clear();
                        }
                        let updated = &self.watch.updated;
                        self.watch.rows.retain(|(t, _)| updated.contains(t));
                        self.watch.total = self.watch.rows.len();
                        self.watch.notes.clear();
                        if !asked {
                            return self.send_outside();
                        }
                        format!("Snapshot taken: {} rows in {} tables.", info.rows, info.tables)
                    }
                    Err(e) => format!("The snapshot wasn't saved: {}: {e}", self.watch.file.display()),
                };
                self.notice(said);
            }
            Ok(Scan::Checked(found)) => {
                // forge wrote while the thread read: what it found may be forge's own, so it reads
                // again.
                if self.history.stamp() != stamp {
                    self.scan(false, asked);
                    return;
                }
                self.found_outside(found);
                if self.watch.total > 0 {
                    let said = format!("{} changed outside forge: Changes shows what to do.", rows(self.watch.total));
                    if asked {
                        // The world and the editors show the database as it is now.
                        self.everything_changed(false, said);
                    } else {
                        self.notice(said);
                    }
                } else if asked && self.watch.notes.is_empty() {
                    self.notice("Nothing was changed outside forge.");
                }
            }
        }
        self.send_outside();
    }
}
