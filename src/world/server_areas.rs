//! Which area a position is in, as the server finds it: from its map files
//! (`<data>/maps/MMMYYXX.map`, VMaNGOS' `GridMap`), so any spawn on any map can be named
//! without loading the client's terrain. The files hold each area's explore flag
//! (`AreaTable.ExploreFlag`), not its id: [`area_of_flag`] turns one into the other.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const GRID: f32 = 533.333_3;
/// `MAP_AREA_NO_AREA`: the whole grid is one area (`gridArea`).
const NO_AREA: u16 = 0x0001;

/// One grid's areas: one for all of it, or 16 × 16.
enum Grid {
    One(u16),
    Cells(Box<[u16; 256]>),
}

/// The server's map files read so far (each is read once).
#[derive(Default)]
pub struct ServerAreas {
    grids: HashMap<(u32, u32, u32), Option<Grid>>,
}

impl ServerAreas {
    /// The area's explore flag at (x, y) on `map` (`None`: no map file there, or flag 0).
    pub fn flag(&mut self, data: &Path, map: u32, x: f32, y: f32) -> Option<u32> {
        // `TerrainInfo::GetGrid`: the file's x comes from y and its y from x.
        let fx = 32.0 - x / GRID;
        let fy = 32.0 - y / GRID;
        if !(0.0..64.0).contains(&fx) || !(0.0..64.0).contains(&fy) {
            return None;
        }
        let (gx, gy) = (fy as u32, fx as u32);
        let grid = self.grids.entry((map, gx, gy)).or_insert_with(|| read(&file(data, map, gx, gy)));
        let id = match grid.as_ref()? {
            Grid::One(a) => *a,
            // `GridMap::getArea`.
            Grid::Cells(cells) => {
                let lx = ((16.0 * fx) as i32 & 15) as usize;
                let ly = ((16.0 * fy) as i32 & 15) as usize;
                cells[lx * 16 + ly]
            }
        };
        (id != 0).then_some(id as u32)
    }
}

/// The area with this explore flag, as VMaNGOS finds it (`AreaEntry::GetByAreaFlagAndMap`):
/// the first on `map`, else the last on any map (1.12's table repeats some flags).
pub fn area_of_flag(areas: &benilla_formats::AreaTableCatalog, flag: u32, map: u32) -> Option<u32> {
    let mut other = None;
    for (id, row) in areas.rows_in_order() {
        if row.explore_flag == flag {
            if row.map_id == map {
                return Some(id);
            }
            other = Some(id);
        }
    }
    other
}

/// `maps/%03u%02u%02u.map` with (map, gy, gx).
fn file(data: &Path, map: u32, gx: u32, gy: u32) -> PathBuf {
    data.join("maps").join(format!("{map:03}{gy:02}{gx:02}.map"))
}

fn read(path: &Path) -> Option<Grid> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 16];
    f.read_exact(&mut head).ok()?;
    if &head[0..4] != b"MAPS" {
        return None;
    }
    let offset = u32::from_le_bytes(head[8..12].try_into().ok()?);
    f.seek(SeekFrom::Start(offset as u64)).ok()?;
    let mut area = [0u8; 8];
    f.read_exact(&mut area).ok()?;
    if &area[0..4] != b"AREA" {
        return None;
    }
    let flags = u16::from_le_bytes([area[4], area[5]]);
    let whole = u16::from_le_bytes([area[6], area[7]]);
    if flags & NO_AREA != 0 {
        return Some(Grid::One(whole));
    }
    let mut bytes = [0u8; 512];
    f.read_exact(&mut bytes).ok()?;
    let mut cells = Box::new([0u16; 256]);
    for (i, c) in cells.iter_mut().enumerate() {
        *c = u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]]);
    }
    Some(Grid::Cells(cells))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the real server's files (`FORGE_TEST_SERVER_DATA=<server>/data`): Goldshire's
    /// inn has Goldshire's flag (548, area 87), Everlook Everlook's (841, area 2255).
    #[test]
    fn real_spots_are_in_their_areas() {
        let Ok(data) = std::env::var("FORGE_TEST_SERVER_DATA") else { return };
        let mut a = ServerAreas::default();
        assert_eq!(a.flag(Path::new(&data), 0, -9464.0, 62.0), Some(548));
        assert_eq!(a.flag(Path::new(&data), 1, 6723.0, -4649.0), Some(841));
    }
}
