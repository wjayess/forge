//! A plain reader for the client's `.dbc` tables (WDBC: a header, fixed-size records of 4-byte
//! fields, then a string block), for the editors' name lookups. benilla's own reader is private
//! to its crate; this one only needs ids, numbers and strings.

use anyhow::{bail, Context, Result};

use benilla_formats::Chain;

pub struct Dbc {
    records: usize,
    fields: usize,
    record_size: usize,
    data: Vec<u8>,
    strings_at: usize,
}

impl Dbc {
    pub fn parse(bytes: Vec<u8>) -> Result<Self> {
        if bytes.len() < 20 || &bytes[0..4] != b"WDBC" {
            bail!("not a WDBC file");
        }
        let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
        let (records, fields, record_size, string_size) = (word(4), word(8), word(12), word(16));
        let strings_at = 20 + records * record_size;
        if bytes.len() < strings_at + string_size || record_size < fields * 4 {
            bail!("truncated WDBC file");
        }
        Ok(Self {
            records,
            fields,
            record_size,
            data: bytes,
            strings_at,
        })
    }

    pub fn open(chain: &mut Chain, path: &str) -> Result<Self> {
        let bytes = chain.read_file(path).with_context(|| format!("reading {path}"))?;
        Self::parse(bytes).with_context(|| format!("parsing {path}"))
    }

    pub fn len(&self) -> usize {
        self.records
    }

    pub fn u32(&self, record: usize, field: usize) -> u32 {
        if record >= self.records || field >= self.fields {
            return 0;
        }
        let at = 20 + record * self.record_size + field * 4;
        u32::from_le_bytes(self.data[at..at + 4].try_into().unwrap())
    }

    /// The string a field points at in the string block.
    pub fn str(&self, record: usize, field: usize) -> &str {
        let off = self.strings_at + self.u32(record, field) as usize;
        let Some(rest) = self.data.get(off..) else {
            return "";
        };
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        std::str::from_utf8(&rest[..end]).unwrap_or("")
    }

    /// (id in field 0, the string in `name_field`) for every record.
    pub fn names(&self, name_field: usize) -> Vec<(u32, String)> {
        (0..self.records)
            .map(|r| (self.u32(r, 0), self.str(r, name_field).to_string()))
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The client's `Data` folder from `FORGE_TEST_DATA`, to check field positions against the
    /// real tables.
    pub(crate) fn chain() -> Option<Chain> {
        let dir = std::env::var("FORGE_TEST_DATA").ok()?;
        Some(Chain::open(std::path::Path::new(&dir)).expect("FORGE_TEST_DATA must be a Data folder"))
    }

    #[test]
    fn reads_a_small_table() {
        let mut b = b"WDBC".to_vec();
        for v in [2u32, 2, 8, 6] {
            b.extend(v.to_le_bytes());
        }
        for v in [7u32, 1, 9, 4] {
            b.extend(v.to_le_bytes());
        }
        b.extend(b"\0ab\0c\0");
        let d = Dbc::parse(b).unwrap();
        assert_eq!(d.names(1), vec![(7, "ab".into()), (9, "c".into())]);
        assert!(Dbc::parse(b"WDBC".to_vec()).is_err());
    }

    /// The name fields forge uses, against the real 1.12.1 tables (skipped without
    /// `FORGE_TEST_DATA`).
    #[test]
    fn name_fields_match_the_client() {
        let Some(mut c) = chain() else { return };
        for (path, id, field, name) in [
            ("DBFilesClient\\Spell.dbc", 133u32, 120, "Fireball"),
            ("DBFilesClient\\Spell.dbc", 133, 129, "Rank 1"),
            ("DBFilesClient\\Faction.dbc", 72, 19, "Stormwind"),
            ("DBFilesClient\\AreaTable.dbc", 12, 11, "Elwynn Forest"),
            ("DBFilesClient\\QuestSort.dbc", 1, 1, "Epic"),
            ("DBFilesClient\\QuestInfo.dbc", 1, 1, "Elite"),
            ("DBFilesClient\\SkillLine.dbc", 164, 3, "Blacksmithing"),
            ("DBFilesClient\\ItemSet.dbc", 1, 1, "The Gladiator"),
        ] {
            let d = Dbc::open(&mut c, path).unwrap();
            let r = (0..d.len()).find(|&r| d.u32(r, 0) == id).unwrap();
            assert_eq!(d.str(r, field), name, "{path}");
        }
        // What opens locks: lock type names, a skill lock and a key lock.
        let d = Dbc::open(&mut c, "DBFilesClient\\LockType.dbc").unwrap();
        let types = d.names(crate::client::catalog::LOCK_TYPE_NAME);
        assert!(types.contains(&(2, "Herbalism".to_string())), "{types:?}");
        let d = Dbc::open(&mut c, "DBFilesClient\\Lock.dbc").unwrap();
        let locks = crate::client::catalog::lock_cases(&d);
        assert_eq!(locks.get(&9), Some(&vec![crate::client::catalog::LockCase::Skill(2, 50)]));
        assert_eq!(locks.get(&499), Some(&vec![crate::client::catalog::LockCase::Item(9472)]));
        // Template 11 is Stormwind's (faction 72).
        let d = Dbc::open(&mut c, "DBFilesClient\\FactionTemplate.dbc").unwrap();
        let r = (0..d.len()).find(|&r| d.u32(r, 0) == 11).unwrap();
        assert_eq!(d.u32(r, crate::client::catalog::FACTION_TEMPLATE_FACTION), 72);
    }
}
