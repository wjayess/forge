//! The worker thread: one login to the world database, one job at a time.
//!
//! A job is something to run on the worker's thread. The app's [`Db`] sends them through
//! its [`Inbox`]; nearly all are "do this with the [`Session`]", and are dropped while there
//! is none (not connected). The thread's whole life is [`Worker::run`]: wait for a job, run
//! it. What a job found goes back to the app as [`DbEvent`]s.

use super::*;

/// Something to run on the worker's thread.
type Job = Box<dyn FnOnce(&mut Worker) + Send>;

/// The way to the worker: jobs sent here run on its thread one at a time, in the order they
/// were sent. The app has one; so has the session, for the threads it starts.
#[derive(Clone)]
pub struct Inbox(Sender<Job>);

impl Inbox {
    fn send(&self, job: impl FnOnce(&mut Worker) + Send + 'static) {
        let _ = self.0.send(Box::new(job));
    }

    /// Run `job` with the session. While there is none (not connected) it is dropped.
    pub(super) fn ask(&self, job: impl FnOnce(&mut Session) + Send + 'static) {
        self.send(move |worker| {
            if let Some(session) = &mut worker.session {
                job(session);
            }
        });
    }

    /// Log in (again), dropping the session there was.
    pub(super) fn connect(&self, cfg: DatabaseConfig, folder: ChangesFolder) {
        self.send(move |worker| worker.connect(&cfg, folder));
    }

    /// Read a map's spawns for the world view.
    pub(super) fn load_spawns(&self, map: u32, generation: u64) {
        self.send(move |worker| worker.load_spawns(map, generation));
    }
}

/// The worker thread's state.
pub(super) struct Worker {
    jobs: Receiver<Job>,
    inbox: Inbox,
    /// Where answers go.
    tx: Sender<DbEvent>,
    /// The connection, once there is one.
    session: Option<Session>,
}

impl Worker {
    /// Starts the thread; gives the way to it, and where its answers come out.
    pub(super) fn start() -> (Inbox, Receiver<DbEvent>) {
        let (job_tx, jobs) = channel::<Job>();
        let (tx, events) = channel::<DbEvent>();
        let inbox = Inbox(job_tx);
        let worker = Worker { jobs, inbox: inbox.clone(), tx, session: None };
        std::thread::Builder::new().name("forge-db".into()).spawn(move || worker.run()).expect("spawn the database thread");
        (inbox, events)
    }

    fn run(mut self) {
        while let Ok(job) = self.jobs.recv() {
            job(&mut self);
        }
    }

    fn connect(&mut self, cfg: &DatabaseConfig, folder: ChangesFolder) {
        self.session = None;
        match Session::open(cfg, folder, self.tx.clone(), self.inbox.clone()) {
            Ok(mut session) => {
                // What was changed outside forge since it last looked.
                session.scan(false, false);
                self.session = Some(session);
            }
            Err(e) => {
                let _ = self.tx.send(DbEvent::Failed(e));
            }
        }
    }

    /// A map's spawns, to the app. A read that fails means the connection is gone: the
    /// session is dropped, and the app says so.
    fn load_spawns(&mut self, map: u32, generation: u64) {
        let Some(session) = &mut self.session else { return };
        match session.load_spawns(map) {
            Ok(spawns) => session.send(DbEvent::Spawns { map, generation, spawns }),
            Err(e) => {
                self.session = None;
                let _ = self.tx.send(DbEvent::Failed(format!("reading map {map}'s spawns: {e} (disconnected; press Connect to retry)")));
            }
        }
    }
}
