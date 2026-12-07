//! The server programs forge runs (mangosd, realmd): started with their conf,
//! console output read on threads into a ring for the Servers window (and a file, if given),
//! stopped politely and killed if they don't go. Whatever forge starts, forge stops when it closes.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Console lines kept for the window.
pub const LOG_LINES: usize = 400;

/// How a program is asked to stop.
#[derive(Clone, Copy, Debug)]
pub enum StopBy {
    /// A command on its console (mangosd's `server shutdown 0`, which saves players).
    Console(&'static str),
    /// SIGTERM on macOS (what Ctrl-C does for it); on Windows, ending the process, as there is no
    /// signal to send a program without a console window. For realmd, which keeps nothing in
    /// memory.
    Terminate,
}

/// A running server program and its console.
pub struct Process {
    child: Child,
    stdin: Option<ChildStdin>,
    stop_by: StopBy,
    /// Set once a line containing the ready text has been printed.
    pub ready: Arc<AtomicBool>,
    log: Arc<Mutex<VecDeque<String>>>,
}

impl Process {
    /// Start a server, `exe -c conf`, in `dir`. Output goes to [`Self::tail`] and, when given,
    /// `console_log`; `ready_text` in a line sets [`Self::ready`].
    pub fn start(
        exe: &Path,
        conf: &Path,
        dir: &Path,
        console_log: Option<&Path>,
        ready_text: Option<&'static str>,
        stop_by: StopBy,
    ) -> std::io::Result<Self> {
        let mut cmd = Command::new(exe);
        cmd.arg("-c").arg(conf);
        Self::spawn(cmd, exe, dir, console_log, ready_text, stop_by)
    }

    /// Start `cmd` (its arguments and environment already set) in `dir`, as [`Self::start`].
    pub fn spawn(
        mut cmd: Command,
        exe: &Path,
        dir: &Path,
        console_log: Option<&Path>,
        ready_text: Option<&'static str>,
        stop_by: StopBy,
    ) -> std::io::Result<Self> {
        cmd.current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window of its own.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let file = match console_log {
            Some(p) => Some(Arc::new(Mutex::new(std::fs::File::create(p)?))),
            None => None,
        };
        let mut child = cmd.spawn()?;
        let ready = Arc::new(AtomicBool::new(false));
        let log = Arc::new(Mutex::new(VecDeque::new()));
        let name = exe
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(out) = child.stdout.take() {
            pump(
                &name,
                out,
                log.clone(),
                file.clone(),
                ready.clone(),
                ready_text,
            );
        }
        if let Some(err) = child.stderr.take() {
            pump(&name, err, log.clone(), file, ready.clone(), ready_text);
        }
        Ok(Self {
            stdin: child.stdin.take(),
            child,
            stop_by,
            ready,
            log,
        })
    }

    /// Ask it to stop.
    pub fn request_stop(&mut self) {
        match self.stop_by {
            StopBy::Console(command) => {
                if let Some(stdin) = self.stdin.as_mut() {
                    let _ = stdin.write_all(command.as_bytes());
                    let _ = stdin.write_all(b"\n");
                    let _ = stdin.flush();
                }
            }
            StopBy::Terminate => {
                #[cfg(unix)]
                {
                    let sent = Command::new("kill")
                        .arg("-TERM")
                        .arg(self.child.id().to_string())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .is_ok_and(|s| s.success());
                    if !sent {
                        let _ = self.child.kill();
                    }
                }
                #[cfg(not(unix))]
                {
                    let _ = self.child.kill();
                }
            }
        }
    }

    /// The exit status, once it has exited.
    pub fn exited(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// The operating system's id for it.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Stop, waiting up to `wait`, then kill. Blocks; for forge's exit.
    pub fn stop_blocking(&mut self, wait: Duration) {
        self.request_stop();
        let until = Instant::now() + wait;
        while Instant::now() < until {
            if self.exited().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        self.kill();
    }

    /// The last `ERROR:` line it printed, without colour codes (why a server quit at startup).
    pub fn last_error(&self) -> Option<String> {
        let log = self.log.lock().unwrap_or_else(|p| p.into_inner());
        last_error(log.iter())
    }

    /// The last `n` console lines, as plain text (the servers colour theirs).
    pub fn tail(&self, n: usize) -> Vec<String> {
        let log = self.log.lock().unwrap_or_else(|p| p.into_inner());
        log.iter().rev().take(n).rev().map(|l| plain(l)).collect()
    }
}

/// The text of the last line with `ERROR:` in it, ANSI colour codes taken out.
pub fn last_error<'a>(lines: impl DoubleEndedIterator<Item = &'a String>) -> Option<String> {
    lines.rev().find_map(|l| {
        let plain = strip_ansi(l);
        let (_, rest) = plain.split_once("ERROR:")?;
        let rest = rest.trim();
        (!rest.is_empty()).then(|| rest.to_string())
    })
}

/// `line` as it reads: no colour codes, and no other control characters (a page draws each
/// as a box).
fn plain(line: &str) -> String {
    strip_ansi(line).chars().filter(|c| !c.is_control() || *c == '\t').collect()
}

/// `line` without ANSI escape sequences (ESC [ … letter).
fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.clone().next() == Some('[') {
                chars.next();
                for d in chars.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Read a console stream on its own thread: lines to the window's ring and the log file.
fn pump(
    name: &str,
    stream: impl Read + Send + 'static,
    log: Arc<Mutex<VecDeque<String>>>,
    file: Option<Arc<Mutex<std::fs::File>>>,
    ready: Arc<AtomicBool>,
    ready_text: Option<&'static str>,
) {
    std::thread::Builder::new()
        .name(format!("forge-{name}-console"))
        .spawn(move || {
            let mut reader = BufReader::new(stream);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let line = String::from_utf8_lossy(&buf)
                    .trim_end_matches(['\r', '\n'])
                    .trim_start_matches("mangos>")
                    .to_string();
                if ready_text.is_some_and(|t| line.contains(t)) {
                    ready.store(true, Ordering::Relaxed);
                }
                if let Some(Ok(mut f)) = file.as_ref().map(|f| f.lock()) {
                    let _ = writeln!(f, "{line}");
                }
                let mut log = log.lock().unwrap_or_else(|p| p.into_inner());
                log.push_back(line);
                while log.len() > LOG_LINES {
                    log.pop_front();
                }
            }
        })
        .expect("spawn a console reader");
}

// ---------------------------------------------------------------------------------------------
// Leftovers: servers an earlier forge started and couldn't stop (it crashed, or was killed).

/// `forge-servers.txt`, beside forge.toml: one `name pid exe` line per server forge has running.
/// Beside forge.toml, so it is there whatever folders are in use.
pub fn record_path(config: &Path) -> std::path::PathBuf {
    config.with_file_name("forge-servers.txt")
}

fn read_records(file: &Path) -> Vec<(String, u32, String)> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut parts = l.splitn(3, ' ');
            let name = parts.next()?.to_string();
            let pid = parts.next()?.parse().ok()?;
            Some((name, pid, parts.next().unwrap_or_default().to_string()))
        })
        .collect()
}

fn write_records(file: &Path, records: &[(String, u32, String)]) {
    let text: String = records
        .iter()
        .map(|(n, p, e)| format!("{n} {p} {e}\n"))
        .collect();
    let result = if text.is_empty() {
        crate::changes::store::remove_file(file)
    } else {
        crate::changes::store::replace_file(file, text.as_bytes())
    };
    if let Err(e) = result {
        bevy::log::warn!("forge: {}: {e}", file.display());
    }
}

/// Note that forge started `name` as `pid`.
pub fn remember(file: &Path, name: &str, pid: u32, exe: &Path) {
    let mut records = read_records(file);
    records.retain(|(n, _, _)| n != name);
    records.push((name.to_string(), pid, exe.display().to_string()));
    write_records(file, &records);
}

/// `name` isn't running any more (or isn't forge's).
pub fn forget(file: &Path, name: &str) {
    let mut records = read_records(file);
    let before = records.len();
    records.retain(|(n, _, _)| n != name);
    if records.len() != before {
        write_records(file, &records);
    }
}

/// The pid an earlier forge left `name` running as, if that process is still `exe`.
pub fn leftover(file: &Path, name: &str, exe: &Path) -> Option<u32> {
    let (_, pid, _) = read_records(file).into_iter().find(|(n, _, _)| n == name)?;
    if pid_runs(pid, exe) {
        Some(pid)
    } else {
        forget(file, name);
        None
    }
}

/// A helper command (ps, kill, tasklist), with no window of its own on Windows.
fn helper(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.stdin(Stdio::null()).stderr(Stdio::null());
    cmd
}

/// Whether process `pid` exists and is the program `exe` (a reused pid is someone else's).
pub fn pid_runs(pid: u32, exe: &Path) -> bool {
    let Some(name) = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return false;
    };
    #[cfg(unix)]
    let out = helper("ps")
        .args(["-o", "command=", "-p", &pid.to_string()])
        .output();
    #[cfg(not(unix))]
    let out = helper("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .output();
    let Ok(out) = out else { return false };
    let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
    // ps: "/path/realmd -c …" (or "/bin/sh /path/script …"); tasklist: "\"realmd.exe\",…".
    #[cfg(unix)]
    let programs: Vec<String> = text
        .split_whitespace()
        .take(2)
        .map(str::to_string)
        .collect();
    #[cfg(not(unix))]
    let programs: Vec<String> = text
        .split(',')
        .take(1)
        .map(|p| p.trim().trim_matches('"').to_string())
        .collect();
    out.status.success()
        && programs.iter().any(|p| {
            Path::new(p).file_name().is_some_and(|f| {
                let f = f.to_string_lossy();
                f == name || f == format!("{name}.exe")
            })
        })
}

/// Ask process `pid` to stop: SIGTERM on macOS, ending it on Windows (for realmd, which keeps
/// nothing in memory).
pub fn terminate_pid(pid: u32) {
    #[cfg(unix)]
    let _ = helper("kill").args(["-TERM", &pid.to_string()]).status();
    #[cfg(not(unix))]
    let _ = helper("taskkill")
        .args(["/PID", &pid.to_string(), "/F"])
        .stdout(Stdio::null())
        .status();
}

pub fn kill_pid(pid: u32) {
    #[cfg(unix)]
    let _ = helper("kill").args(["-KILL", &pid.to_string()]).status();
    #[cfg(not(unix))]
    terminate_pid(pid);
}

/// Whether something is listening on TCP `port` at `ip` or on all addresses. Checked by trying to
/// take the port ourselves, not by connecting, so the server doesn't log a connection every few
/// seconds. Both are tried: on macOS a bind to 127.0.0.1 succeeds beside a server on 0.0.0.0.
pub fn port_in_use(ip: &str, port: u16) -> bool {
    let taken = |ip: &str| {
        std::net::TcpListener::bind((ip, port))
            .is_err_and(|e| e.kind() == std::io::ErrorKind::AddrInUse)
    };
    (!ip.is_empty() && ip != "0.0.0.0" && taken(ip)) || taken("0.0.0.0")
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn script(dir: &Path, body: &str) -> std::path::PathBuf {
        let exe = dir.join("server");
        std::fs::write(&exe, format!("#!/bin/sh\n{body}")).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        exe
    }

    #[test]
    fn console_lines_come_out_plain() {
        assert_eq!(plain("\u{1b}[1;31mERROR:\u{1b}[0m no realm\r"), "ERROR: no realm");
        assert_eq!(plain("a\tb\u{7}"), "a\tb");
    }

    fn wait_ready(p: &Process) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while !p.ready.load(Ordering::Relaxed) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        p.ready.load(Ordering::Relaxed)
    }

    /// A stand-in mangosd: prints the ready line, then waits for the shutdown command.
    #[test]
    fn a_server_starts_and_stops_on_its_console() {
        let dir = crate::testing::temp_dir("fake-mangosd");
        let exe = script(
            &dir,
            "echo \"config: $2\"\necho 'World initialized.'\n\
             while read line; do echo \"got: $line\"; [ \"$line\" = 'server shutdown 0' ] && exit 0; done\n",
        );
        let conf = dir.join("mangosd.conf");
        std::fs::write(&conf, "").unwrap();
        let log = dir.join("console.log");
        let mut p = Process::start(
            &exe,
            &conf,
            &dir,
            Some(&log),
            Some("World initialized."),
            StopBy::Console("server shutdown 0"),
        )
        .unwrap();
        assert!(wait_ready(&p), "saw the ready line");
        p.stop_blocking(Duration::from_secs(5));
        assert!(
            p.exited().is_some_and(|s| s.success()),
            "stopped cleanly, not killed"
        );
        let log = std::fs::read_to_string(log).unwrap();
        assert!(log.contains("got: server shutdown 0"), "{log}");
        assert!(log.contains(&conf.display().to_string()), "{log}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A stand-in realmd: no console; stops on SIGTERM.
    #[test]
    fn a_server_stops_on_terminate() {
        let dir = crate::testing::temp_dir("fake-realmd");
        let exe = script(
            &dir,
            "trap 'echo stopping; exit 0' TERM\necho up\nwhile true; do sleep 0.05; done\n",
        );
        let conf = dir.join("realmd.conf");
        std::fs::write(&conf, "").unwrap();
        let mut p = Process::start(&exe, &conf, &dir, None, Some("up"), StopBy::Terminate).unwrap();
        assert!(wait_ready(&p));
        p.stop_blocking(Duration::from_secs(5));
        assert!(
            p.exited().is_some_and(|s| s.success()),
            "stopped by its trap, not killed"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_leftover_is_found_only_while_it_runs() {
        let dir = crate::testing::temp_dir("leftover");
        let file = dir.join("forge-servers.txt");
        let exe = script(&dir, "echo up\nwhile true; do sleep 0.05; done\n");
        let conf = dir.join("x.conf");
        std::fs::write(&conf, "").unwrap();
        let mut p = Process::start(&exe, &conf, &dir, None, Some("up"), StopBy::Terminate).unwrap();
        remember(&file, "realmd", p.pid(), &exe);
        assert_eq!(leftover(&file, "realmd", &exe), Some(p.pid()));
        // Another program's name doesn't match the pid.
        assert_eq!(leftover(&file, "realmd", Path::new("/x/mangosd")), None);
        // …and that dropped the record.
        remember(&file, "realmd", p.pid(), &exe);
        terminate_pid(p.pid());
        let until = Instant::now() + Duration::from_secs(5);
        while p.exited().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(p.exited().is_some());
        assert_eq!(leftover(&file, "realmd", &exe), None);
        assert!(!file.exists(), "the last record gone takes the file");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_taken_port_is_seen() {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(port_in_use("127.0.0.1", port));
        drop(l);
        // A port just let go reads as free. Another test or program may take that very port
        // at once, so a few are tried: one of them stays free.
        let free_again = (0..5).any(|_| {
            let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = l.local_addr().unwrap().port();
            drop(l);
            !port_in_use("127.0.0.1", port)
        });
        assert!(free_again);
        // A server on all addresses (as realmd's BindIP "0.0.0.0") is seen from any address.
        let l = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(port_in_use("127.0.0.1", port));
        assert!(port_in_use("0.0.0.0", port));
    }
}

#[cfg(test)]
mod error_tests {
    use super::*;

    #[test]
    fn the_last_error_line_without_colours() {
        let lines: Vec<String> = [
            "\u{1b}[0mLoading Creature class level stats...\u{1b}[0m",
            "\u{1b}[32mERROR: Missing creature CLS data for `class` = 0 used in creature_template!\u{1b}[0m",
            "\u{1b}[32mERROR: Missing creature CLS data for `class` = 0 and `level` = 1!\u{1b}[0m",
            "",
            "Wait 5 secs for continue.",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            last_error(lines.iter()).as_deref(),
            Some("Missing creature CLS data for `class` = 0 and `level` = 1!")
        );
        assert_eq!(last_error(lines[..1].iter()), None);
    }
}
