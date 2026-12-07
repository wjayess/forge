//! The game's own pictures for the page: `<forge>/tex/<path in the MPQs>` answers a BLP
//! texture as a PNG (the minimap's tiles, the loading screen's art and bar); `?s=64` asks for
//! it no larger than 64 px a side (the minimap seen from far up shows a thousand tiles the
//! size of a thumbnail). Decoded by a few threads of forge's own, so a screenful of tiles
//! never holds a frame up, and kept in memory once made ([`Kept`]): the web view keeps nothing
//! it got through forge's protocol, so without that every tile was decoded again each time the
//! minimap opened.

use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use benilla_assets::LockRecover;
use benilla_formats::Chain;
use wry::http::Response;

/// The client's archives, once the engine has opened them.
pub type Archives = Arc<Mutex<Option<Arc<Mutex<Chain>>>>>;

/// How many threads decode pictures.
const WORKERS: usize = 4;

type Job = Box<dyn FnOnce() + Send>;

/// How much of the pictures made is kept (as PNGs): about a thousand full minimap tiles.
const KEEP_BYTES: usize = 96 << 20;

/// A picture asked for: its path and the size it was asked at.
type Asked = (String, Option<u32>);

/// The pictures already made. The archives don't change while forge runs, so one made is
/// good for as long as it is kept; past the limit the oldest go first.
#[derive(Default)]
struct Kept {
    made: HashMap<Asked, Arc<Vec<u8>>>,
    order: VecDeque<Asked>,
    bytes: usize,
}

impl Kept {
    fn get(&self, asked: &Asked) -> Option<Arc<Vec<u8>>> {
        self.made.get(asked).cloned()
    }

    fn put(&mut self, asked: Asked, png: Arc<Vec<u8>>, limit: usize) {
        if self.made.contains_key(&asked) {
            return;
        }
        self.bytes += png.len();
        self.order.push_back(asked.clone());
        self.made.insert(asked, png);
        while self.bytes > limit {
            let Some(old) = self.order.pop_front() else { break };
            if let Some(gone) = self.made.remove(&old) {
                self.bytes -= gone.len();
            }
        }
    }
}

fn kept() -> &'static Mutex<Kept> {
    static KEPT: OnceLock<Mutex<Kept>> = OnceLock::new();
    KEPT.get_or_init(Default::default)
}

/// The decoding threads' queue, started with the first picture asked for.
fn queue() -> &'static Sender<Job> {
    static QUEUE: OnceLock<Sender<Job>> = OnceLock::new();
    QUEUE.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..WORKERS {
            let rx = rx.clone();
            std::thread::spawn(move || loop {
                // One job at a time is taken; the lock is let go before it runs.
                let job = rx.lock_recover().recv();
                match job {
                    Ok(job) => job(),
                    Err(_) => break,
                }
            });
        }
        tx
    })
}

pub(super) fn answer(status: u16, mime: &str, body: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Access-Control-Allow-Origin", "*")
        // The archives don't change while forge runs: a tile panned back into view isn't
        // decoded again.
        .header("Cache-Control", if status == 200 { "max-age=3600" } else { "no-store" })
        .body(Cow::Owned(body))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[][..])))
}

/// `rgba` (w × h) halved until neither side is over `max` (each pixel the mean of four).
fn shrink(mut w: u32, mut h: u32, mut rgba: Vec<u8>, max: u32) -> (u32, u32, Vec<u8>) {
    while (w > max || h > max) && w.is_multiple_of(2) && h.is_multiple_of(2) {
        let (nw, nh) = (w / 2, h / 2);
        let mut out = Vec::with_capacity((nw * nh * 4) as usize);
        for y in 0..nh {
            for x in 0..nw {
                let at = |dx: u32, dy: u32, c: usize| u32::from(rgba[(((y * 2 + dy) * w + x * 2 + dx) * 4) as usize + c]);
                for c in 0..4 {
                    out.push(((at(0, 0, c) + at(1, 0, c) + at(0, 1, c) + at(1, 1, c) + 2) / 4) as u8);
                }
            }
        }
        (w, h, rgba) = (nw, nh, out);
    }
    (w, h, rgba)
}

/// The archives, once they are open.
pub(super) fn chain(archives: &Archives) -> Result<Arc<Mutex<Chain>>, String> {
    archives.lock_recover().clone().ok_or_else(|| "the client's archives aren't open yet".to_string())
}

/// The texture at `path` (as the MPQs name it, `/` or `\`) as RGBA, no larger than `max`.
pub(super) fn rgba(chain: &Mutex<Chain>, path: &str, max: Option<u32>) -> Result<(u32, u32, Vec<u8>), String> {
    let name = path.replace('/', "\\");
    // The archives are held only for the read: the engine streams the world through them too.
    let blp = chain.lock_recover().read(&name).map_err(|e| format!("{e:#}"))?;
    let (w, h, rgba) = benilla_formats::blp_to_rgba(&blp).map_err(|e| format!("{e:#}"))?;
    Ok(match max {
        Some(max) => shrink(w, h, rgba, max.max(1)),
        None => (w, h, rgba),
    })
}

/// `rgba` (w × h) as a PNG.
pub(super) fn encode(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(rgba.len() / 2);
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    drop(writer);
    Ok(out)
}

/// The texture at `path` as a PNG, no larger than `max`.
fn png(archives: &Archives, path: &str, max: Option<u32>) -> Result<Vec<u8>, String> {
    let chain = chain(archives)?;
    let (w, h, rgba) = rgba(&chain, path, max)?;
    encode(w, h, &rgba)
}

/// Answer `<forge>/tex/<path>[?s=N]` through `respond`, from one of the decoding threads.
pub fn respond(archives: &Archives, path: &str, query: &str, respond: impl FnOnce(Response<Cow<'static, [u8]>>) + Send + 'static) {
    let archives = archives.clone();
    // The page writes the path with `encodeURI`: spaces and the like come as %XX.
    let path = percent_decode(path);
    let max = query.split('&').find_map(|kv| kv.strip_prefix("s=")).and_then(|v| v.parse::<u32>().ok());
    let asked = (path, max);
    // One made before is answered at once.
    if let Some(png) = kept().lock_recover().get(&asked) {
        return respond(answer(200, "image/png", png.to_vec()));
    }
    let job: Job = Box::new(move || {
        respond(match png(&archives, &asked.0, max) {
            Ok(bytes) => {
                let bytes = Arc::new(bytes);
                kept().lock_recover().put(asked, bytes.clone(), KEEP_BYTES);
                answer(200, "image/png", bytes.to_vec())
            }
            Err(e) => answer(404, "text/plain", e.into_bytes()),
        })
    });
    // The threads are gone only when forge is closing.
    let _ = queue().send(job);
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
        match (b[i], b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push(hi * 16 + lo);
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_path_comes_back_as_typed() {
        assert_eq!(super::percent_decode("Interface/Glues/Loading%20Screens/a%2Bb.blp"), "Interface/Glues/Loading Screens/a+b.blp");
        assert_eq!(super::percent_decode("100%"), "100%");
    }

    #[test]
    fn the_oldest_pictures_go_first_past_the_limit() {
        use std::sync::Arc;
        let mut kept = super::Kept::default();
        let asked = |n: u32| (format!("tile{n}"), Some(64));
        for n in 0..3 {
            kept.put(asked(n), Arc::new(vec![0; 40]), 100);
        }
        // 120 bytes don't fit in 100: the first made is let go.
        assert!(kept.get(&asked(0)).is_none());
        assert!(kept.get(&asked(1)).is_some() && kept.get(&asked(2)).is_some());
        assert_eq!(kept.bytes, 80);
        // One already kept isn't counted twice.
        kept.put(asked(2), Arc::new(vec![0; 40]), 100);
        assert_eq!((kept.bytes, kept.order.len()), (80, 2));
    }

    #[test]
    fn a_picture_is_halved_to_fit() {
        // 4 × 2, every pixel 8 except one of 0: the mean of its four is 6.
        let mut rgba = vec![8u8; 4 * 2 * 4];
        rgba[..4].fill(0);
        let (w, h, out) = super::shrink(4, 2, rgba.clone(), 2);
        assert_eq!((w, h, out.len()), (2, 1, 8));
        assert_eq!((out[0], out[4]), (6, 8));
        // Already small enough, or an odd side: left as it is.
        assert_eq!(super::shrink(4, 2, rgba.clone(), 4).2, rgba);
        assert_eq!(super::shrink(3, 1, vec![1; 12], 1).0, 3);
    }
}
