//! A loot row's suggested chance, from how Blizzard's own loot drops the same kind of thing
//! (read once from the real world DB): the item's own usual chance where it already drops,
//! else the usual chance for its quality and kind from creatures of the same rank, else for its
//! quality and kind, else its quality. In a "one of these drops" group: 0 (an equal share).

use std::collections::HashMap;

use mysql::prelude::Queryable;
use mysql::Conn;

/// Usual chances, read by [`read`].
#[derive(Debug, Default)]
pub struct LootStats {
    /// item → (quality, class).
    items: HashMap<u32, (u8, u8)>,
    /// item → (median chance, rows) over every loot table.
    own: HashMap<u32, (f32, u32)>,
    /// (quality, class or ANY, creature rank or ANY) → (median chance, rows).
    usual: HashMap<(u8, u8, u8), (f32, u32)>,
    /// creature entry → rank.
    pub ranks: HashMap<u32, u8>,
}

const ANY: u8 = 255;
/// Rows enough to go by.
const OWN_ENOUGH: u32 = 3;
const USUAL_ENOUGH: u32 = 20;

/// A suggested chance and where it comes from.
pub struct Suggestion {
    pub chance: f64,
    pub why: String,
}

fn median(v: &mut [f32]) -> f32 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// Two significant digits, at least 0.01%.
fn tidy(c: f32) -> f64 {
    let c = f64::from(c).clamp(0.01, 100.0);
    let mag = 10f64.powf(c.log10().floor() - 1.0);
    ((c / mag).round() * mag * 1000.0).round() / 1000.0
}

fn quality_name(q: u8) -> String {
    crate::item_types::QUALITIES
        .iter()
        .find(|x| x.0 == i64::from(q))
        .map_or_else(|| format!("quality {q}"), |x| x.1.to_lowercase())
}

fn rank_name(r: u8) -> &'static str {
    match r {
        1 => "elite",
        2 => "rare elite",
        3 => "boss",
        4 => "rare",
        _ => "normal",
    }
}

impl LootStats {
    /// The suggestion for `item` in a list dropped by creatures of `rank` (None: not a
    /// creature's list, or unknown); `grouped`: the row is in a "one of these" group.
    pub fn suggest(&self, item: u32, rank: Option<u8>, grouped: bool) -> Option<Suggestion> {
        if item == 0 {
            return None;
        }
        if grouped {
            return Some(Suggestion {
                chance: 0.0,
                why: "In a group, 0 = an equal share of what the others leave (as Blizzard's groups mostly do)".into(),
            });
        }
        if let Some(&(c, n)) = self.own.get(&item).filter(|(_, n)| *n >= OWN_ENOUGH) {
            return Some(Suggestion {
                chance: tidy(c),
                why: format!("Its usual chance: it drops from {n} of Blizzard's loot lists, half of them at {}% or more", tidy(c)),
            });
        }
        let &(q, class) = self.items.get(&item)?;
        let kind = crate::item_types::class_name(i64::from(class)).to_lowercase();
        let quality = quality_name(q);
        let mut tries: Vec<((u8, u8, u8), String)> = Vec::new();
        if let Some(r) = rank {
            tries.push(((q, class, r), format!("{quality} {kind} from {} creatures", rank_name(r))));
        }
        tries.push(((q, class, ANY), format!("{quality} {kind}")));
        tries.push(((q, ANY, ANY), format!("{quality} items")));
        for (key, what) in tries {
            if let Some(&(c, n)) = self.usual.get(&key).filter(|(_, n)| *n >= USUAL_ENOUGH) {
                return Some(Suggestion {
                    chance: tidy(c),
                    why: format!("The usual chance for {what} in Blizzard's loot ({n} drops)"),
                });
            }
        }
        None
    }
}

/// Read the usual chances from `world` (Blizzard's data: the real world DB).
pub fn read(conn: &mut Conn, world: &str, patch: u32) -> mysql::Result<LootStats> {
    let w = format!("`{}`", world.replace('`', ""));
    let mut stats = LootStats::default();
    // Effective rows: by entry then patch, the last one wins.
    let items: Vec<(u32, u8, u8)> = conn.exec(
        format!("SELECT `entry`, `quality`, `class` FROM {w}.`item_template` WHERE `patch` <= ? ORDER BY `entry`, `patch`"),
        (patch,),
    )?;
    for (e, q, c) in items {
        stats.items.insert(e, (q, c));
    }
    let creatures: Vec<(u32, u8, u32)> = conn.exec(
        format!(
            "SELECT `entry`, `rank`, `loot_id` FROM {w}.`creature_template` WHERE `patch` <= ? \
             ORDER BY `entry`, `patch`"
        ),
        (patch,),
    )?;
    let mut loot_rank: HashMap<u32, u8> = HashMap::new();
    for (e, r, loot) in creatures {
        stats.ranks.insert(e, r);
        if loot > 0 {
            let x = loot_rank.entry(loot).or_insert(r);
            *x = (*x).max(r);
        }
    }
    let mut own: HashMap<u32, Vec<f32>> = HashMap::new();
    let mut usual: HashMap<(u8, u8, u8), Vec<f32>> = HashMap::new();
    for table in [
        "creature_loot_template",
        "gameobject_loot_template",
        "reference_loot_template",
        "item_loot_template",
        "pickpocketing_loot_template",
        "skinning_loot_template",
    ] {
        let rows: Vec<(u32, u32, f32)> = conn.query(format!(
            "SELECT `entry`, `item`, `ChanceOrQuestChance` FROM {w}.`{table}` \
             WHERE `mincountOrRef` > 0 AND `groupid` = 0 AND `ChanceOrQuestChance` <> 0"
        ))?;
        let creature = table == "creature_loot_template";
        for (entry, item, chance) in rows {
            let c = chance.abs();
            own.entry(item).or_default().push(c);
            let Some(&(q, class)) = stats.items.get(&item) else { continue };
            for key in [(q, class, ANY), (q, ANY, ANY)] {
                usual.entry(key).or_default().push(c);
            }
            if let Some(&r) = loot_rank.get(&entry).filter(|_| creature) {
                usual.entry((q, class, r)).or_default().push(c);
            }
        }
    }
    stats.own = own.into_iter().map(|(k, mut v)| (k, (median(&mut v), v.len() as u32))).collect();
    stats.usual = usual.into_iter().map(|(k, mut v)| (k, (median(&mut v), v.len() as u32))).collect();
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_come_from_the_closest_evidence() {
        let mut s = LootStats::default();
        s.items.insert(1, (2, 4)); // an uncommon armor piece
        s.items.insert(2, (0, 15));
        s.own.insert(2, (31.2, 12));
        s.usual.insert((2, 4, 3), (1.7, 40));
        s.usual.insert((2, 4, ANY), (0.02, 900));
        assert_eq!(s.suggest(2, Some(0), false).unwrap().chance, 31.0);
        assert_eq!(s.suggest(1, Some(3), false).unwrap().chance, 1.7);
        assert_eq!(s.suggest(1, Some(0), false).unwrap().chance, 0.02);
        assert_eq!(s.suggest(1, None, true).unwrap().chance, 0.0);
        assert!(s.suggest(9, None, false).is_none());
        assert_eq!(tidy(0.1288), 0.13);
        assert_eq!(tidy(0.001), 0.01);
    }

    /// Reads the real world DB's chances and prints a few suggestions and the time it took.
    /// `FORGE_TEST_DB=… cargo test --release real_loot_stats -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_loot_stats() {
        let Ok(spec) = std::env::var("FORGE_TEST_DB") else { return };
        let (login, addr) = spec.split_once('@').unwrap();
        let (user, pass) = login.split_once(':').unwrap();
        let (host, port) = addr.split_once(':').unwrap();
        let mut c = Conn::new(
            mysql::OptsBuilder::new()
                .ip_or_hostname(Some(host))
                .tcp_port(port.parse().unwrap())
                .user(Some(user))
                .pass(Some(pass)),
        )
        .unwrap();
        let t = std::time::Instant::now();
        let s = read(&mut c, "mangos", 10).unwrap();
        println!("read in {:?}", t.elapsed());
        // Linen Cloth, a green from a normal mob and from a boss, a quest item, Ironfoe.
        for (item, rank) in [(2589u32, Some(0u8)), (15210, Some(0)), (15210, Some(3)), (752, Some(0)), (11684, Some(3))] {
            match s.suggest(item, rank, false) {
                Some(x) => println!("{item} rank {rank:?}: {}% · {}", x.chance, x.why),
                None => println!("{item}: none"),
            }
        }
    }
}
