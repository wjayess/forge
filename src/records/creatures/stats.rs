//! A creature's stats, for the editor's Combat rows. The server works each out as what the
//! creature's class has at its level (`creature_classlevelstats`) times the template's
//! multiplier for it (VMaNGOS `Creature::InitStatsForLevel`), so the page needs two tables:
//! that base, read from the world database, and the multipliers Blizzard usually gave a
//! creature of a rank and level ([`super::stat_data`]), which Suggest puts in.
//!
//! Both go to the page whole ([`data`], the call `creature.stats`); the rules that use them
//! are the page's (`ui/src/data/creatureStats.ts`).

use mysql::prelude::Queryable;
use mysql::Conn;
use serde_json::{json, Value};

use super::stat_data as table;
use crate::changes::history::{q, HistoryError};
use crate::records::record::plain;

/// What a class has at a level, before a creature's multipliers.
type Base = (u8, u8, i64, i64, i64, f32, f32);

/// `{base: [[class, level, health, mana, armor, melee damage, ranged damage]], usual: …}`
/// ([`usual`]).
pub fn data(conn: &mut Conn, world: &str) -> Result<Value, HistoryError> {
    let base: Vec<Base> = conn.query(format!(
        "SELECT `class`, `level`, `health`, `mana`, `armor`, `melee_damage`, `ranged_damage` \
         FROM {}.`creature_classlevelstats` ORDER BY `class`, `level`",
        q(world)
    ))?;
    let base: Vec<Value> = base
        .into_iter()
        .map(|(class, level, health, mana, armor, melee, ranged)| json!([class, level, health, mana, armor, plain(melee), plain(ranged)]))
        .collect();
    Ok(json!({ "base": base, "usual": usual() }))
}

/// `{normal: {health, damage}, elite: {health, damage}, leader: [health, damage]}`: Blizzard's
/// usual multipliers per level, from level 1, as they are typed (Suggest puts them in boxes).
fn usual() -> Value {
    let per_level = |table: &[f32]| table.iter().map(|x| plain(*x)).collect::<Vec<f64>>();
    json!({
        "normal": { "health": per_level(&table::NORMAL_HEALTH), "damage": per_level(&table::NORMAL_DAMAGE) },
        "elite": { "health": per_level(&[table::ELITE_HEALTH; table::LEVELS]), "damage": per_level(&table::ELITE_DAMAGE) },
        "leader": [plain(table::LEADER.0), plain(table::LEADER.1)],
    })
}

#[cfg(test)]
mod tests {
    use super::table::*;

    /// A level's usual health is never under the level before's, and every one is a real
    /// multiplier.
    #[test]
    fn the_usual_tables_are_sound() {
        assert!(NORMAL_HEALTH.windows(2).all(|w| w[0] <= w[1]));
        for table in [&NORMAL_HEALTH, &NORMAL_DAMAGE, &ELITE_DAMAGE] {
            assert!(table.iter().all(|x| *x > 0.0 && x.is_finite()));
        }
        assert!(ELITE_HEALTH > NORMAL_HEALTH[LEVELS - 1] && LEADER.0 > ELITE_HEALTH);
    }

    /// The page gets them as typed: level 21's health × is 1.02, not its 32 bits widened.
    #[test]
    fn the_usual_is_sent_as_typed() {
        let usual = super::usual();
        assert_eq!(usual["normal"]["health"][20].to_string(), "1.02");
        assert_eq!(usual["elite"]["damage"][0].to_string(), "1.7");
        assert_eq!(usual["elite"]["health"].as_array().map(Vec::len), Some(LEVELS));
    }
}
