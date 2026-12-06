//! The history's file store, and the one way forge writes a file in the sandbox.
//!
//! The store keeps every file version the history needs, named by the SHA-256 of its contents
//! (`store/ab/abcdef…`), so a file that comes back to an earlier state costs nothing and undo can
//! always put the exact bytes back.
//!
//! The sandbox's client and server data are hard links to the real files ([`crate::sandbox`]).
//! Writing *into* a hard link would change the real file too, so every write goes through
//! [`replace_file`]: it writes a new file beside the target and renames it over, which replaces the
//! link instead of writing through it.

use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// The SHA-256 of `bytes`, as lowercase hex.
pub fn hash_bytes(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// The SHA-256 of a file's contents; `None` when it doesn't exist.
pub fn hash_file(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(hash_bytes(&bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 15) as usize] as char);
    }
    out
}

/// Write `bytes` to `target` without ever writing through it: a new file beside it, flushed, then
/// renamed over it (an atomic replace on macOS and on Windows). A hard link at `target` is replaced,
/// so the file it shared data with is left untouched.
pub fn replace_file(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = target.as_os_str().to_owned();
    tmp.push(".forge-tmp");
    let tmp = PathBuf::from(tmp);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, target).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Remove `target` if it exists. Removing a hard link leaves the file it shared data with alone.
pub fn remove_file(target: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(target) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The content-addressed store.
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn path(&self, hash: &str) -> PathBuf {
        let prefix = hash.get(..2).unwrap_or("00");
        self.root.join(prefix).join(hash)
    }

    /// Keep `bytes`; returns their hash. Storing the same contents twice is free.
    #[allow(dead_code)] // The DBC and map editors' writes; tested now.
    pub fn put(&self, bytes: &[u8]) -> std::io::Result<String> {
        let hash = hash_bytes(bytes);
        let path = self.path(&hash);
        if !path.is_file() {
            replace_file(&path, bytes)?;
        }
        Ok(hash)
    }

    /// Keep a file's current contents; `None` when it doesn't exist.
    #[allow(dead_code)] // The DBC and map editors' writes; tested now.
    pub fn put_file(&self, file: &Path) -> std::io::Result<Option<String>> {
        match std::fs::read(file) {
            Ok(bytes) => self.put(&bytes).map(Some),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether something is kept under `hash` (a sandbox folder that was lost takes its
    /// store with it, while the history in the database stays).
    pub fn has(&self, hash: &str) -> bool {
        self.path(hash).is_file()
    }

    /// The contents stored under `hash`, checked against it.
    pub fn get(&self, hash: &str) -> std::io::Result<Vec<u8>> {
        let bytes = std::fs::read(self.path(hash))?;
        if hash_bytes(&bytes) != hash {
            return Err(std::io::Error::other(format!(
                "the store's copy of {hash} is damaged"
            )));
        }
        Ok(bytes)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fresh, empty temp folder for one test.
    pub(crate) fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "forge-test-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn store_round_trips_and_dedupes() {
        let dir = temp_dir("store");
        let store = Store::new(dir.join("store"));
        let a = store.put(b"hello").unwrap();
        let b = store.put(b"hello").unwrap();
        assert_eq!(a, b);
        assert_eq!(
            a,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(store.get(&a).unwrap(), b"hello");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replacing_a_hard_link_leaves_the_original_alone() {
        let dir = temp_dir("link");
        let real = dir.join("real.dbc");
        let link = dir.join("sandbox").join("real.dbc");
        std::fs::write(&real, b"original").unwrap();
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::fs::hard_link(&real, &link).unwrap();

        replace_file(&link, b"edited").unwrap();
        assert_eq!(std::fs::read(&real).unwrap(), b"original");
        assert_eq!(std::fs::read(&link).unwrap(), b"edited");

        // Removing the sandbox's copy never removes the real file.
        remove_file(&link).unwrap();
        assert_eq!(std::fs::read(&real).unwrap(), b"original");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hash_file_of_a_missing_file_is_none() {
        let dir = temp_dir("missing");
        assert_eq!(hash_file(&dir.join("nope")).unwrap(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
