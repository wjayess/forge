//! Writes a small MPQ archive (format 1, the 1.12 client's): forge's client patch, `patch-F.MPQ`
//! in the sandbox's `client/Data` (later in the chain than `patch.MPQ` and `patch-2.MPQ`, so its
//! files win). The client and benilla read DBCs and terrain only from archives, so a changed DBC
//! has to travel this way.
//!
//! Files are stored whole (no compression, no sectors), plus a `(listfile)`. The hash and block
//! tables are encrypted with Storm's keys, as every reader expects. benilla's reader is read-only
//! and keeps its crypto private, so the hash and the encryption are repeated here (byte-exact
//! with Storm; the test reads an archive back through benilla's chain).

/// The archive file's name in `Data`.
pub const PATCH_NAME: &str = "patch-F.MPQ";

const FLAG_EXISTS: u32 = 0x8000_0000;
const HASH_TABLE_OFFSET: u32 = 0x000;
const HASH_NAME_A: u32 = 0x100;
const HASH_NAME_B: u32 = 0x200;
const HASH_FILE_KEY: u32 = 0x300;

const fn crypt_table() -> [u32; 0x500] {
    let mut table = [0u32; 0x500];
    let mut seed: u32 = 0x0010_0001;
    let mut i1 = 0;
    while i1 < 0x100 {
        let mut i2 = 0;
        while i2 < 5 {
            seed = (seed.wrapping_mul(125).wrapping_add(3)) % 0x2A_AAAB;
            let t1 = (seed & 0xFFFF) << 0x10;
            seed = (seed.wrapping_mul(125).wrapping_add(3)) % 0x2A_AAAB;
            table[i1 + i2 * 0x100] = t1 | (seed & 0xFFFF);
            i2 += 1;
        }
        i1 += 1;
    }
    table
}

static TABLE: [u32; 0x500] = crypt_table();

/// Storm's string hash (`/` reads as `\`, ASCII upper-cased).
fn hash(name: &str, kind: u32) -> u32 {
    let (mut s1, mut s2): (u32, u32) = (0x7FED_7FED, 0xEEEE_EEEE);
    for &b in name.as_bytes() {
        let ch = if b == b'/' { b'\\' } else { b.to_ascii_uppercase() } as u32;
        s1 = TABLE[(kind + ch) as usize] ^ s1.wrapping_add(s2);
        s2 = ch
            .wrapping_add(s1)
            .wrapping_add(s2)
            .wrapping_add(s2 << 5)
            .wrapping_add(3);
    }
    s1
}

fn encrypt(data: &mut [u32], mut key: u32) {
    let mut seed: u32 = 0xEEEE_EEEE;
    for v in data.iter_mut() {
        seed = seed.wrapping_add(TABLE[0x400 + (key & 0xFF) as usize]);
        let plain = *v;
        *v = plain ^ key.wrapping_add(seed);
        key = (!key << 0x15).wrapping_add(0x1111_1111) | (key >> 0x0B);
        seed = plain
            .wrapping_add(seed)
            .wrapping_add(seed << 5)
            .wrapping_add(3);
    }
}

/// An archive holding `files` (internal path with `\`, bytes), sorted by path so the same files
/// always make the same bytes (the history names file versions by their hash).
pub fn archive(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut files: Vec<(String, &[u8])> = files
        .iter()
        .map(|(n, b)| (n.replace('/', "\\"), b.as_slice()))
        .collect();
    files.sort_by_key(|(n, _)| n.to_ascii_lowercase());
    files.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    let listfile: String = files.iter().map(|(n, _)| format!("{n}\r\n")).collect();
    files.push(("(listfile)".into(), listfile.as_bytes()));

    let hash_size = (files.len() * 2).next_power_of_two().max(16);
    let mut out = vec![0u8; 32];
    let mut blocks: Vec<u32> = Vec::with_capacity(files.len() * 4);
    for (_, bytes) in &files {
        let pos = out.len() as u32;
        out.extend_from_slice(bytes);
        let size = bytes.len() as u32;
        blocks.extend_from_slice(&[pos, size, size, FLAG_EXISTS]);
    }
    let mut hashes: Vec<u32> = vec![0xFFFF_FFFF; hash_size * 4];
    for (i, (name, _)) in files.iter().enumerate() {
        let mut slot = hash(name, HASH_TABLE_OFFSET) as usize & (hash_size - 1);
        while hashes[slot * 4 + 3] != 0xFFFF_FFFF {
            slot = (slot + 1) & (hash_size - 1);
        }
        // name A, name B, locale 0 (neutral) | platform 0, block index.
        hashes[slot * 4..slot * 4 + 4].copy_from_slice(&[
            hash(name, HASH_NAME_A),
            hash(name, HASH_NAME_B),
            0,
            i as u32,
        ]);
    }
    encrypt(&mut hashes, hash("(hash table)", HASH_FILE_KEY));
    encrypt(&mut blocks, hash("(block table)", HASH_FILE_KEY));
    let hash_pos = out.len() as u32;
    out.extend(hashes.iter().flat_map(|w| w.to_le_bytes()));
    let block_pos = out.len() as u32;
    out.extend(blocks.iter().flat_map(|w| w.to_le_bytes()));

    let header: [u32; 8] = [
        0x1A51_504D, // "MPQ\x1A"
        32,          // header size
        out.len() as u32,
        0,     // format version 0 | sector size shift 0 (u16s), fixed below
        hash_pos,
        block_pos,
        hash_size as u32,
        files.len() as u32,
    ];
    for (i, w) in header.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    // Sector size 512 << 3 = 4 KiB, as Blizzard's archives (unused: nothing is sectored).
    out[14..16].copy_from_slice(&3u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benilla_reads_what_forge_writes() {
        let dir = std::env::temp_dir().join(format!("forge-mpq-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(PATCH_NAME);
        let dbc = b"WDBC some bytes".to_vec();
        let files: Vec<(String, Vec<u8>)> = (0..40)
            .map(|i| (format!("DBFilesClient\\Test{i}.dbc"), vec![i as u8; i * 7]))
            .chain([("DBFilesClient/CreatureDisplayInfo.dbc".to_string(), dbc.clone())])
            .collect();
        let bytes = archive(&files);
        assert_eq!(archive(&files), bytes, "the same files make the same archive");
        std::fs::write(&path, &bytes).unwrap();

        let mut chain = benilla_formats::Chain::open(&path).unwrap();
        assert_eq!(
            chain.read_file("dbfilesclient\\creaturedisplayinfo.dbc").unwrap(),
            dbc
        );
        for i in 0..40 {
            let name = format!("DBFilesClient\\Test{i}.dbc");
            assert_eq!(chain.read_file(&name).unwrap(), vec![i as u8; i * 7]);
        }
        let list = String::from_utf8(chain.read_file("(listfile)").unwrap()).unwrap();
        assert!(list.contains("DBFilesClient\\CreatureDisplayInfo.dbc\r\n"));
        assert!(!chain.contains("DBFilesClient\\Missing.dbc"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_hash_matches_storm() {
        // Known Storm values: the hash table's key.
        assert_eq!(hash("(hash table)", HASH_FILE_KEY), 0xC3AF_3770);
        assert_eq!(hash("(block table)", HASH_FILE_KEY), 0xEC83_B3A3);
    }
}
