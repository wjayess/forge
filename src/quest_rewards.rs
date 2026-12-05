//! Quest rewards as Blizzard set them (Jacob's design: copy Blizzard's process).
//!
//! Blizzard's quest XP is one of 7 steps of a per-level amount (10, 25, 50, 75, 100, 125, 150%):
//! 99% of the game's quests sit exactly on one. The step was a designer's pick (the quest's
//! contents don't predict it; its place in a story does: chain-start breadcrumbs 10%, finales
//! 100–150%), so the editor has the designer pick the step, and everything else follows from
//! Blizzard's own numbers ([`data`], generated from the real world DB):
//! - XP = `XP[level][step]`;
//! - money instead of XP at max level (patch 1.10) = `MAX_LEVEL_MONEY[level][step]`;
//! - money is None or a multiple of the level's usual amount (`USUAL_MONEY`);
//! - "Blizzard quests like this" ([`like`]): how Blizzard's quests of the same shape (talk only
//!   / delivers / objectives, place in a chain, quest type) were rewarded.
//!
//! A stored value that isn't on these tables is "Unusual" and kept until a step is picked.

mod data {
    include!("quest_reward_data.rs");
}

use crate::history::Row;
use crate::record::int;

/// The steps: 0 = no XP, then 10% … 150% (index into the tables + 1).
pub const STEPS: [(&str, &str); 8] = [
    ("No XP", "gives no XP"),
    ("Breadcrumb", "10%: sends the player on (talk to someone, a chain's first step)"),
    ("Errand", "25%: a small step in a chain"),
    ("Minor", "50%: a side step"),
    ("Notable", "75%"),
    ("Normal", "100%: a full quest"),
    ("Major", "125%: a big one, a group or dungeon quest"),
    ("Finale", "150%: a chain's end, an elite or dungeon finale"),
];
pub const PERCENT: [&str; 8] = ["", "10%", "25%", "50%", "75%", "100%", "125%", "150%"];

/// "Normal (100%)".
pub fn step_name(step: usize) -> String {
    match step {
        0 => STEPS[0].0.to_string(),
        s => format!("{} ({})", STEPS[s].0, PERCENT[s]),
    }
}

/// The tables' row for a quest level (1–60; above 60 uses 60). `None` for levels the tables
/// can't price (0, or -1 = the player's level).
fn level_row(level: i64) -> Option<usize> {
    (level >= 1).then(|| (level.min(60) - 1) as usize)
}

/// The XP for a level and step.
pub fn xp(level: i64, step: usize) -> Option<i64> {
    match step {
        0 => Some(0),
        s => level_row(level).map(|l| i64::from(data::XP[l][s - 1])),
    }
}

/// The step a stored XP is on; `None` = unusual (not one of the level's values).
pub fn step_of(level: i64, xp: i64) -> Option<usize> {
    if xp <= 0 {
        return Some(0);
    }
    let l = level_row(level)?;
    data::XP[l].iter().position(|&v| i64::from(v) == xp).map(|k| k + 1)
}

/// The money paid instead of XP at max level, for a level and step.
pub fn max_level_money(level: i64, step: usize) -> Option<i64> {
    match step {
        0 => Some(0),
        s => level_row(level).map(|l| i64::from(data::MAX_LEVEL_MONEY[l][s - 1])),
    }
}

/// The money choices: none, or a multiple of the level's usual amount.
pub const MONEY: [(&str, f64); 5] = [("None", 0.0), ("½×", 0.5), ("1×", 1.0), ("2×", 2.0), ("3×", 3.0)];

/// Rounded the way Blizzard's amounts are (5 copper, or 50 past 10s).
fn round_money(c: f64) -> i64 {
    let q = if c < 1000.0 { 5.0 } else { 50.0 };
    ((c / q).round() * q).max(q) as i64
}

/// The usual money reward of a level's quests (those that give money).
pub fn usual_money(level: i64) -> Option<i64> {
    level_row(level).map(|l| i64::from(data::USUAL_MONEY[l]))
}

/// The money for a choice ([`MONEY`]).
pub fn money(level: i64, choice: usize) -> Option<i64> {
    match choice {
        0 => Some(0),
        c => usual_money(level).map(|u| round_money(u as f64 * MONEY[c].1)),
    }
}

/// The choice a stored money reward is; `None` = unusual. Money to pay (negative) is none.
pub fn money_choice(level: i64, money_now: i64) -> Option<usize> {
    if money_now <= 0 {
        return Some(0);
    }
    (1..MONEY.len()).find(|&c| money(level, c) == Some(money_now))
}

/// What a quest is like, for "Blizzard quests like this".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// 0 talk only, 1 delivers an item, 2 has objectives.
    pub kind: u8,
    /// 0 standalone, 1 chain start, 2 middle, 3 end.
    pub pos: u8,
    /// `quest_template.Type`.
    pub typ: u8,
}

impl Shape {
    /// A quest's shape: its objectives (`explore`: it has area triggers to explore), and
    /// whether another quest leads to it (`led_to`: some quest's NextQuestInChain is it).
    pub fn of(q: &Row, explore: bool, led_to: bool) -> Shape {
        let any = |col: &str, n: usize| (1..=n).any(|i| int(q, &format!("{col}{i}")) != 0);
        let objectives = any("ReqCreatureOrGOId", 4) || any("ReqItemId", 4) || explore;
        let kind = if objectives {
            2
        } else if any("ReqSourceId", 4) {
            1
        } else {
            0
        };
        let before = led_to || int(q, "PrevQuestId") != 0;
        let after = int(q, "NextQuestInChain") > 0;
        let pos = match (before, after) {
            (false, false) => 0,
            (false, true) => 1,
            (true, true) => 2,
            (true, false) => 3,
        };
        Shape { kind, pos, typ: int(q, "Type").clamp(0, 255) as u8 }
    }
}

/// How Blizzard rewarded quests of a shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Like {
    /// Quests per step (no XP, 10% … 150%).
    pub steps: [u32; 8],
    /// Of them, those giving money.
    pub money: u32,
    pub quests: u32,
    /// What "like this" came to mean: "talk-only quests that start a chain".
    pub what: String,
}

impl Like {
    /// The step most of them used.
    pub fn usual_step(&self) -> usize {
        (0..8).max_by_key(|&s| (self.steps[s], s == 5)).unwrap_or(5)
    }

    /// "Breadcrumb 49% · Errand 19% · Minor 15%": the three most used steps.
    pub fn top(&self) -> String {
        let mut s: Vec<usize> = (0..8).filter(|&s| self.steps[s] > 0).collect();
        s.sort_by_key(|&s| std::cmp::Reverse(self.steps[s]));
        s.iter()
            .take(3)
            .map(|&s| format!("{} {}%", STEPS[s].0, self.steps[s] * 100 / self.quests.max(1)))
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// Enough quests to go by.
const ENOUGH: u32 = 15;

fn kind_words(kind: u8) -> &'static str {
    match kind {
        0 => "talk-only",
        1 => "delivery",
        _ => "objective",
    }
}

fn pos_words(pos: u8) -> &'static str {
    match pos {
        0 => "standalone",
        1 => "chain-start",
        2 => "mid-chain",
        _ => "chain-end",
    }
}

fn type_words(typ: u8) -> &'static str {
    match typ {
        1 => "elite ",
        21 => "life ",
        41 => "PvP ",
        62 => "raid ",
        81 => "dungeon ",
        82 => "world event ",
        83 => "legendary ",
        84 => "escort ",
        _ => "",
    }
}

/// Blizzard's quests like this one: the same kind, place in a chain and type; with too few of
/// those, the same kind and place; then the same kind.
pub fn like(shape: Shape) -> Like {
    let sum = |f: &dyn Fn(&(u8, u8, u8, [u16; 8], u16)) -> bool| {
        let mut steps = [0u32; 8];
        let mut money = 0;
        for c in data::SHAPES.iter().filter(|c| f(c)) {
            for (s, n) in c.3.iter().enumerate() {
                steps[s] += u32::from(*n);
            }
            money += u32::from(c.4);
        }
        (steps, money, steps.iter().sum::<u32>())
    };
    let (k, p, t) = (shape.kind, shape.pos, shape.typ);
    let tries: [(Box<dyn Fn(&(u8, u8, u8, [u16; 8], u16)) -> bool>, String); 3] = [
        (
            Box::new(move |c| c.0 == k && c.1 == p && c.2 == t),
            format!("{} {}{} quests", pos_words(p), type_words(t), kind_words(k)),
        ),
        (Box::new(move |c| c.0 == k && c.1 == p), format!("{} {} quests", pos_words(p), kind_words(k))),
        (Box::new(move |c| c.0 == k), format!("{} quests", kind_words(k))),
    ];
    let mut last = None;
    for (f, what) in tries {
        let (steps, money, quests) = sum(&*f);
        let found = Like { steps, money, quests, what };
        if quests >= ENOUGH {
            return found;
        }
        last = Some(found);
    }
    last.unwrap_or(Like { steps: [0; 8], money: 0, quests: 0, what: String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mysql::Value;

    #[test]
    fn steps_read_back_from_blizzards_numbers() {
        assert_eq!(xp(60, 5), Some(6600));
        assert_eq!(step_of(60, 6600), Some(5));
        assert_eq!(step_of(30, 2450), Some(5));
        assert_eq!(step_of(10, 85), Some(1));
        assert_eq!(step_of(60, 1900), None);
        assert_eq!(step_of(-1, 500), None);
        assert_eq!(step_of(5, 0), Some(0));
        assert_eq!(max_level_money(60, 5), Some(39600));
        // Every step of every level reads back as itself (level 1's 10% and 25% share a value).
        for l in 2..=60 {
            for s in 1..=7 {
                assert_eq!(step_of(l, xp(l, s).unwrap()), Some(s), "level {l} step {s}");
            }
        }
        for l in 1..=60 {
            for c in 0..MONEY.len() {
                assert_eq!(money_choice(l, money(l, c).unwrap()), Some(c), "level {l} money {c}");
            }
        }
    }

    #[test]
    fn a_talk_only_chain_start_is_mostly_a_breadcrumb() {
        let row = |cols: &[(&str, i64)]| -> Row {
            cols.iter().map(|(c, v)| (c.to_string(), Value::Int(*v))).collect()
        };
        let q = row(&[("NextQuestInChain", 77), ("PrevQuestId", 0), ("Type", 0)]);
        let shape = Shape::of(&q, false, false);
        assert_eq!(shape, Shape { kind: 0, pos: 1, typ: 0 });
        let l = like(shape);
        assert!(l.quests >= ENOUGH);
        assert_eq!(l.usual_step(), 1, "{}", l.top());
        let q = row(&[("ReqCreatureOrGOId1", 6), ("Type", 62)]);
        assert_eq!(like(Shape::of(&q, false, false)).usual_step(), 5);
    }
}
