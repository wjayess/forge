//! The game's own font for the page: `<forge>/font/name` answers the face the client writes
//! names in ([`UNIT_NAME_FONT`], from the client's archives), which the page sets record
//! names, headings and tabs in (`ui/src/kit/gamefont.ts`). The page asks once, as it starts,
//! which can be before the engine has opened the archives: the answer waits for them on a
//! thread of its own, and gives up after [`WAIT`] (forge has no client folder yet); the page
//! then keeps the next face its style sheet names.

use std::borrow::Cow;
use std::time::{Duration, Instant};

use benilla_assets::LockRecover;
use wry::http::Response;

use super::tex::{answer, chain, Archives};
use crate::world::names::UNIT_NAME_FONT;

/// How long an answer waits for the archives to open.
const WAIT: Duration = Duration::from_secs(20);
/// How often it looks while it waits.
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// Answer `<forge>/font/name` through `respond`, from a thread of its own.
pub fn respond(archives: &Archives, respond: impl FnOnce(Response<Cow<'static, [u8]>>) + Send + 'static) {
    let archives = archives.clone();
    std::thread::spawn(move || {
        respond(match face(&archives) {
            Ok(bytes) => answer(200, "font/ttf", bytes),
            Err(e) => answer(404, "text/plain", e.into_bytes()),
        })
    });
}

/// The font's file, once the archives are open.
fn face(archives: &Archives) -> Result<Vec<u8>, String> {
    let asked = Instant::now();
    let chain = loop {
        match chain(archives) {
            Ok(chain) => break chain,
            Err(e) if asked.elapsed() >= WAIT => return Err(e),
            Err(_) => std::thread::sleep(LOOK_EVERY),
        }
    };
    // The archives are held only for the read: the engine streams the world through them too.
    let mut files = chain.lock_recover();
    files.read_file(UNIT_NAME_FONT).map_err(|e| e.to_string())
}
