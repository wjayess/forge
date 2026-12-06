//! Blizzard's quest reward tables (Jacob's design: copy Blizzard's process). The rules that read
//! them are the page's (`ui/src/data/questRewards.ts`); forge sends the tables in the quest
//! editor's catalog (`web/quest.rs`).
//!
//! Blizzard's quest XP is one of 7 steps of a per-level amount (10, 25, 50, 75, 100, 125, 150%):
//! 99% of the game's quests sit exactly on one. The step was a designer's pick (the quest's
//! contents don't predict it; its place in a story does: chain-start breadcrumbs 10%, finales
//! 100–150%), so the editor has the designer pick the step, and everything else follows from
//! Blizzard's own numbers ([`data`], generated from the real world DB):
//! - XP = `XP[level][step]`;
//! - money instead of XP at max level (patch 1.10) = `MAX_LEVEL_MONEY[level][step]`;
//! - money is None or a multiple of the level's usual amount (`USUAL_MONEY`);
//! - "Blizzard quests like this": how Blizzard's quests of the same shape (talk only / delivers
//!   / objectives, place in a chain, quest type) were rewarded (`SHAPES`).

pub(crate) mod data {
    include!("quest_reward_data.rs");
}

#[cfg(test)]
mod tests {
    use super::data;

    /// The page reads a step back from a stored XP: each level's steps must differ (level 1's
    /// 10% and 25% share a value, as Blizzard's do).
    #[test]
    fn every_step_has_its_own_xp() {
        assert_eq!(data::XP.len(), 60);
        assert_eq!(data::XP[59][4], 6600);
        for (l, steps) in data::XP.iter().enumerate().skip(1) {
            assert!(steps.windows(2).all(|w| w[0] < w[1]), "level {}", l + 1);
        }
    }
}
