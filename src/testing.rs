//! What forge's tests share (compiled only for `cargo test`).
//!
//! Most tests need nothing from here. The ones that write to a database or to disk do:
//!
//! - [`temp_dir`]: a fresh, empty folder for one test.
//! - [`test_db`]: a login that may create and drop databases named `forge_test_…`
//!   (`FORGE_TEST_DB=<user>:<password>@<host>:<port>`). A test that needs one starts with
//!   `let Some(mut conn) = test_db() else { return };`, so without the variable it passes
//!   empty. Such a test makes its own `forge_test_…` databases and never touches another.
//! - [`real_db`]: a real world database, **read only**
//!   (`FORGE_REAL_DB=<user>:<password>@<host>:<port>/<world>`), for the `#[ignore]`d tests
//!   that time or check forge against Blizzard's data.

use std::path::PathBuf;

use mysql::{Conn, OptsBuilder};

/// A fresh, empty temp folder for one test.
pub(crate) fn temp_dir(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("forge-test-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The test login from `FORGE_TEST_DB`, or `None` when it isn't set (the test then skips).
pub(crate) fn test_db() -> Option<Conn> {
    let spec = std::env::var("FORGE_TEST_DB").ok()?;
    let (conn, _) = connect(&spec, "FORGE_TEST_DB");
    Some(conn)
}

/// The real world database from `FORGE_REAL_DB` and its name, or `None` when it isn't set.
/// Only ever read from.
pub(crate) fn real_db() -> Option<(Conn, String)> {
    let spec = std::env::var("FORGE_REAL_DB").ok()?;
    let (conn, world) = connect(&spec, "FORGE_REAL_DB");
    Some((conn, world.unwrap_or_else(|| panic!("FORGE_REAL_DB must end with /<world database>"))))
}

/// Logs in with `<user>:<password>@<host>:<port>[/<database>]`. A variable that is set but
/// wrong fails the test loudly rather than skipping it.
fn connect(spec: &str, var: &str) -> (Conn, Option<String>) {
    let shape = || panic!("{var} must be <user>:<password>@<host>:<port>");
    let (login, rest) = spec.split_once('@').unwrap_or_else(shape);
    let (user, pass) = login.split_once(':').unwrap_or_else(shape);
    let (addr, database) = match rest.split_once('/') {
        Some((addr, database)) => (addr, Some(database.to_string())),
        None => (rest, None),
    };
    let (host, port) = addr.split_once(':').unwrap_or_else(shape);
    let opts = OptsBuilder::new()
        .ip_or_hostname(Some(host))
        .tcp_port(port.parse().unwrap_or_else(|_| panic!("{var}: the port must be a number")))
        .user(Some(user))
        .pass(Some(pass));
    let conn = Conn::new(opts).unwrap_or_else(|e| panic!("{var} is set but the login failed: {e}"));
    (conn, database)
}
