//! Blizzard's weapon damage (choice: copy their process, as the quest rewards do). A
//! weapon's damage per second was a table: weapons of the same quality, hand and item level sit
//! within a few tenths of a DPS of each other (rare two-handers at item level 60: 51.2–51.4,
//! from 11). Speed doesn't change the DPS, only the size of each hit; the low end of a hit is a
//! steady share of the high end per hand (about 53%, two-handers 66%).
//!
//! The numbers are [`crate::records::items::weapon_damage_data`], generated once from the real world DB. Epics
//! and legendaries were tuned by hand more often, so theirs is a median, as the hover says.

use crate::records::items::weapon_damage_data::{DPS, SPREAD};

/// A weapon's hand for the table: 0 one-hand, 1 two-hand, 2 bow/gun/crossbow, 3 thrown,
/// 4 wand. `None`: not a weapon the table covers (ammo, a shield, a held-in-off-hand item).
pub fn hand(inventory_type: i64, subclass: i64) -> Option<u8> {
    match (inventory_type, subclass) {
        (_, 19) => Some(4),
        (17, _) => Some(1),
        (13 | 21 | 22, _) => Some(0),
        (15 | 26, _) => Some(2),
        (25, _) => Some(3),
        _ => None,
    }
}

fn hand_name(h: u8) -> &'static str {
    match h {
        0 => "one-hand",
        1 => "two-hand",
        2 => "bow, gun or crossbow",
        3 => "thrown",
        _ => "wand",
    }
}

fn quality_name(q: u8) -> &'static str {
    crate::records::items::types::QUALITIES.iter().find(|x| x.0 == q as i64).map_or("?", |x| x.1)
}

/// Blizzard's usual DPS for a weapon, and where it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Usual {
    /// Damage per second of all its damage ranges together.
    pub dps: f64,
    pub why: String,
}

/// The usual DPS of a `quality` weapon of `hand` at item level `il`: the table's own cell, else
/// a straight line between the nearest item levels around it, else scaled from the nearest one
/// (DPS grows about in step with item level). `None` without any Blizzard weapon of that
/// quality and hand.
pub fn usual(quality: i64, h: u8, il: i64) -> Option<Usual> {
    if il <= 0 || !(0..=6).contains(&quality) {
        return None;
    }
    let (q, il) = (quality as u8, il as f64);
    let cells: Vec<(f64, f64, u16)> = DPS
        .iter()
        .filter(|c| c.0 == q && c.1 == h)
        .map(|c| (c.2 as f64, c.3 as f64, c.4))
        .collect();
    let what = format!("{} {} weapons", quality_name(q), hand_name(h));
    if let Some(&(_, dps, n)) = cells.iter().find(|c| c.0 == il) {
        let why = if n == 1 {
            format!("Blizzard's one {} weapon of item level {il}", what.trim_end_matches(" weapons"))
        } else {
            format!("the middle of Blizzard's {n} {what} of item level {il}")
        };
        return Some(Usual { dps, why });
    }
    let below = cells.iter().filter(|c| c.0 < il).max_by(|a, b| a.0.total_cmp(&b.0));
    let above = cells.iter().filter(|c| c.0 > il).min_by(|a, b| a.0.total_cmp(&b.0));
    match (below, above) {
        (Some(&(a, da, _)), Some(&(b, db, _))) => Some(Usual {
            dps: da + (db - da) * (il - a) / (b - a),
            why: format!(
                "between Blizzard's {what} of item level {a} ({da:.1}) and {b} ({db:.1})"
            ),
        }),
        (Some(&(k, d, _)), None) | (None, Some(&(k, d, _))) => Some(Usual {
            dps: d * il / k,
            why: format!("scaled from Blizzard's {what} of item level {k} ({d:.1})"),
        }),
        (None, None) => None,
    }
}

/// The first damage range that gives `dps` at `speed` seconds a swing, split low/high as
/// Blizzard's weapons of `hand` are, in whole numbers (at least 1).
pub fn range(dps: f64, speed: f64, h: u8) -> (f64, f64) {
    let spread = SPREAD.get(h as usize).copied().unwrap_or(0.53) as f64;
    let avg = (dps * speed).max(0.0);
    // avg = (low + high) / 2 and low = spread × high.
    let high = (2.0 * avg / (1.0 + spread)).round().max(1.0);
    let low = (high * spread).round().max(1.0).min(high);
    (low, high)
}

/// Far enough from the usual to say so (amber "Unusual").
pub fn unusual(dps: f64, usual: f64) -> bool {
    usual > 0.0 && (dps - usual).abs() / usual > 0.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hands_by_slot_and_kind() {
        assert_eq!(hand(17, 8), Some(1));
        assert_eq!(hand(13, 7), Some(0));
        assert_eq!(hand(26, 19), Some(4));
        assert_eq!(hand(26, 3), Some(2));
        assert_eq!(hand(25, 16), Some(3));
        assert_eq!(hand(14, 6), None);
        assert_eq!(hand(24, 2), None);
    }

    #[test]
    fn the_table_gives_blizzards_dps() {
        // Rare two-handers at 60 sit at 51.2–51.4.
        let u = usual(3, 1, 60).unwrap();
        assert!((u.dps - 51.4).abs() < 0.3, "{u:?}");
        // Between two known levels, on the line between them.
        let cells: Vec<_> = DPS.iter().filter(|c| c.0 == 3 && c.1 == 1).collect();
        let gap = cells.windows(2).find(|w| w[1].2 > w[0].2 + 1).expect("a gap");
        let mid = (gap[0].2 + 1) as i64;
        let u = usual(3, 1, mid).unwrap();
        assert!(u.dps >= gap[0].3 as f64 && u.dps <= gap[1].3 as f64);
        assert!(u.why.starts_with("between"));
        assert!(usual(3, 1, 0).is_none());
    }

    #[test]
    fn a_range_gives_the_dps_back() {
        let (lo, hi) = range(51.4, 3.5, 1);
        let dps = (lo + hi) / 2.0 / 3.5;
        assert!((dps - 51.4).abs() < 0.3, "{lo}–{hi}");
        assert!((lo / hi - SPREAD[1] as f64).abs() < 0.02);
        assert_eq!(range(0.1, 1.0, 0), (1.0, 1.0));
        assert!(unusual(40.0, 51.4) && !unusual(50.0, 51.4));
    }
}
