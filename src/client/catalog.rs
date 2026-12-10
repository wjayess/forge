//! Names for the ids the editors show: spells, factions, zones, maps, quest categories and
//! types, emotes, skills, sounds, flight paths, mail templates, random suffixes, pet spell
//! lists, blood, spell focuses, languages, auction houses and page looks from the client's tables ([`crate::client::dbc`]), read once at startup, and
//! [`Lookup`], the id ↔ name list every id field searches.

use std::collections::HashMap;

use bevy::prelude::*;

use benilla_assets::{AssetSet, LockRecover, WorldAssets};
use benilla_formats::Chain;

use crate::client::dbc::Dbc;

pub struct CatalogPlugin;

impl Plugin for CatalogPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Catalogs>()
            .add_systems(Startup, load_catalogs.after(AssetSet::Open));
    }
}

/// Ids and names, by id (the page does the searching).
#[derive(Clone, Debug, Default)]
pub struct Lookup {
    list: Vec<(u32, String)>,
    at: HashMap<u32, usize>,
}

impl Lookup {
    pub fn new(mut list: Vec<(u32, String)>) -> Self {
        list.sort_by_key(|(id, _)| *id);
        list.dedup_by_key(|(id, _)| *id);
        let at = list.iter().enumerate().map(|(i, (id, _))| (*id, i)).collect();
        Self { list, at }
    }

    pub fn name(&self, id: u32) -> Option<&str> {
        self.at.get(&id).map(|&i| self.list[i].1.as_str())
    }

    pub fn all(&self) -> &[(u32, String)] {
        &self.list
    }
}

/// The client tables' names.
#[derive(Resource, Default)]
pub struct Catalogs {
    pub spells: Lookup,
    pub factions: Lookup,
    /// `FactionTemplate.dbc`: template id → its faction's name (what `creature_template.faction`
    /// holds).
    pub faction_templates: Lookup,
    pub zones: Lookup,
    pub quest_sorts: Lookup,
    pub quest_types: Lookup,
    pub emotes: Lookup,
    pub skills: Lookup,
    /// `ItemSet.dbc`: set id → its name.
    pub item_sets: Lookup,
    /// `LockType.dbc`: what a lock's skill case needs (Lockpicking, Herbalism, Mining…).
    pub lock_types: Lookup,
    pub maps: Lookup,
    /// `SoundEntries.dbc`: its name ("FrostImpact").
    pub sounds: Lookup,
    /// `TaxiPath.dbc`: "From → To" by its two `TaxiNodes`.
    pub taxi_paths: Lookup,
    /// `MailTemplate.dbc`: its subject.
    pub mails: Lookup,
    /// `ItemRandomProperties.dbc`: "of the Bear".
    /// `ItemRandomProperties.dbc`: a random suffix by its name and what it gives.
    pub suffixes: Lookup,
    /// `SpellItemEnchantment.dbc`: an enchantment by what it gives ("+3 Intellect").
    pub enchants: Lookup,
    /// `ItemVisuals.dbc`: a weapon's glow by the models it is made of ("BlueGlow_Med").
    pub glows: Lookup,
    /// `CreatureSpellData.dbc`: its spells' names (a pet's action bar).
    pub pet_spells: Lookup,
    /// `SpellCastTimes.dbc`: a cast time as it reads ("Instant", "1.5 s").
    pub cast_times: Lookup,
    /// `SpellDuration.dbc`: how long a spell lasts ("30 s", "Until cancelled").
    pub durations: Lookup,
    /// `SpellRange.dbc`: a range by its name and yards ("Medium Range (30 yd)").
    pub ranges: Lookup,
    /// `SpellRadius.dbc`: a radius in yards ("8 yd").
    pub radii: Lookup,
    /// `SpellIcon.dbc`: an icon by its file ("Spell_Fire_Fireball").
    pub spell_icons: Lookup,
    /// `UnitBloodLevels.dbc`: the colour of the blood it splats ("Red").
    pub bloods: Lookup,
    pub spell_focus: Lookup,
    pub languages: Lookup,
    pub auction_houses: Lookup,
    /// `PageTextMaterial.dbc`: what a page looks like (Parchment, Stone…).
    pub page_looks: Lookup,
    /// `Lock.dbc`: lock id → its cases (any one of them opens it).
    pub locks: HashMap<u32, Vec<LockCase>>,
}

/// One way to open a lock (`Lock.dbc` case k: `Type[k]`, `Index[k]`, `Skill[k]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockCase {
    /// `LOCK_KEY_ITEM`: carrying this item.
    Item(u32),
    /// `LOCK_KEY_SKILL`: a `LockType` (Index) at this skill value (Skill; 0 = none needed).
    Skill(u32, u32),
}

/// `Lock.dbc`: `Type[8]` from field 1, `Index[8]` from 9, `Skill[8]` from 17.
pub(crate) const LOCK_TYPE: usize = 1;
pub(crate) const LOCK_INDEX: usize = 9;
pub(crate) const LOCK_SKILL: usize = 17;
/// `LockType.dbc`: the (English) name.
pub(crate) const LOCK_TYPE_NAME: usize = 1;

impl Catalogs {
    /// What opens lock `id`, in words ("Herbalism 150", "Key: Shadowforge Key", joined by
    /// " or "); `None` when Lock.dbc doesn't have it. `items` names keys.
    pub fn lock_text(&self, id: u32, items: &Lookup) -> Option<String> {
        let cases = self.locks.get(&id)?;
        let words: Vec<String> = cases
            .iter()
            .map(|c| match *c {
                LockCase::Item(i) => match items.name(i) {
                    Some(n) => format!("Key: {n}"),
                    None => format!("Key: item {i}"),
                },
                LockCase::Skill(t, v) => {
                    // "(DND)" marks the client's internal names.
                    let n = self.lock_types.name(t).map_or_else(
                        || format!("lock type {t}"),
                        |n| n.trim_end_matches(" (DND)").to_string(),
                    );
                    if v > 0 { format!("{n} {v}") } else { n }
                }
            })
            .collect();
        Some(if words.is_empty() { "no way to open it".to_string() } else { words.join(" or ") })
    }
}

/// Every lock's cases, from Lock.dbc.
pub(crate) fn lock_cases(d: &Dbc) -> HashMap<u32, Vec<LockCase>> {
    (0..d.len())
        .map(|r| {
            let cases = (0..8)
                .filter_map(|k| match d.u32(r, LOCK_TYPE + k) {
                    1 => Some(LockCase::Item(d.u32(r, LOCK_INDEX + k))).filter(|c| *c != LockCase::Item(0)),
                    2 => Some(LockCase::Skill(d.u32(r, LOCK_INDEX + k), d.u32(r, LOCK_SKILL + k))),
                    _ => None,
                })
                .collect();
            (d.u32(r, 0), cases)
        })
        .collect()
}

impl Catalogs {
    /// Read the item set names from these archives (at startup, and again after the item set
    /// table changes: [`crate::records::item_sets::follow_table`]).
    pub fn read_item_sets(&mut self, chain: &mut Chain) {
        self.item_sets = match Dbc::open(chain, "DBFilesClient\\ItemSet.dbc") {
            Ok(d) => Lookup::new(d.names(1)),
            Err(e) => {
                warn!("forge: ItemSet.dbc unavailable, its ids show without names ({e:#})");
                Lookup::default()
            }
        };
    }

    /// Read the spells' names from these archives (at startup, and again after forge changes
    /// one: [`crate::records::spells::follow_table`]), each with its rank ("Fireball (Rank
    /// 2)"), and with them a pet's spell lists, which are named by theirs.
    pub fn read_spells(&mut self, chain: &mut Chain) {
        self.spells = match Dbc::open(chain, "DBFilesClient\\Spell.dbc") {
            Ok(d) => Lookup::new(
                (0..d.len())
                    .map(|r| {
                        let (name, rank) = (d.str(r, SPELL_NAME), d.str(r, SPELL_RANK));
                        (d.u32(r, 0), if rank.is_empty() { name.to_string() } else { format!("{name} ({rank})") })
                    })
                    .collect(),
            ),
            Err(e) => {
                warn!("forge: Spell.dbc unavailable, spell ids show without names ({e:#})");
                Lookup::default()
            }
        };
        self.pet_spells = joined(chain, "CreatureSpellData.dbc", &[1, 2, 3, 4], ", ", &self.spells);
    }

    /// Read the enchantments from these archives (at startup, and again after forge changes
    /// one: [`crate::records::enchants::follow_table`]), each named by its tooltip line, and
    /// with them the random suffixes, whose names are made of theirs.
    pub fn read_enchants(&mut self, chain: &mut Chain) {
        self.enchants = match Dbc::open(chain, "DBFilesClient\\SpellItemEnchantment.dbc") {
            Ok(d) => Lookup::new(d.names(ENCHANT_NAME)),
            Err(e) => {
                warn!("forge: SpellItemEnchantment.dbc unavailable, its ids show without names ({e:#})");
                Lookup::default()
            }
        };
        self.read_suffixes(chain);
    }

    /// Read the random suffixes from these archives (at startup, and again after forge
    /// changes one: [`crate::records::suffixes::follow_table`]), each named by what it gives:
    /// "of the Owl · +3 Intellect, +3 Spirit" (85 suffixes are called "of the Owl").
    pub fn read_suffixes(&mut self, chain: &mut Chain) {
        self.suffixes = match Dbc::open(chain, "DBFilesClient\\ItemRandomProperties.dbc") {
            Ok(d) => Lookup::new(
                (0..d.len())
                    .map(|r| {
                        let gives: Vec<&str> =
                            SUFFIX_ENCHANTS.map(|f| d.u32(r, f)).filter(|&id| id != 0).filter_map(|id| self.enchants.name(id)).collect();
                        let name = d.str(r, SUFFIX_NAME);
                        (d.u32(r, 0), if gives.is_empty() { name.to_string() } else { format!("{name} · {}", gives.join(", ")) })
                    })
                    .collect(),
            ),
            Err(e) => {
                warn!("forge: ItemRandomProperties.dbc unavailable, its ids show without names ({e:#})");
                Lookup::default()
            }
        };
    }

    /// Read the faction names from these archives (at startup, and again after the faction
    /// tables change: [`crate::world::reaction::follow_factions`]).
    pub fn read_factions(&mut self, chain: &mut Chain) {
        self.factions = match Dbc::open(chain, "DBFilesClient\\Faction.dbc") {
            Ok(d) => Lookup::new(d.names(FACTION_NAME)),
            Err(e) => {
                warn!("forge: Faction.dbc unavailable, its ids show without names ({e:#})");
                Lookup::default()
            }
        };
        self.faction_templates = match Dbc::open(chain, "DBFilesClient\\FactionTemplate.dbc") {
            Ok(d) => Lookup::new(
                (0..d.len())
                    .map(|r| {
                        let faction = d.u32(r, FACTION_TEMPLATE_FACTION);
                        let name = self.factions.name(faction).map_or_else(|| format!("Faction {faction}"), str::to_string);
                        (d.u32(r, 0), name)
                    })
                    .collect(),
            ),
            Err(e) => {
                warn!("forge: FactionTemplate.dbc unavailable, factions show without names ({e:#})");
                Lookup::default()
            }
        };
    }
}

/// (file, name field, rank field) for each catalog; Spell.dbc names carry their rank.
const SPELL_NAME: usize = 120;
const SPELL_RANK: usize = 129;
/// `Map.dbc`: its (English) name.
const MAP_NAME: usize = 4;
/// `SoundEntries.dbc`: its name.
const SOUND_NAME: usize = 2;
/// `ItemRandomProperties.dbc`: its (English) name, "of the Bear", and the first of the
/// enchantments it gives (`SpellItemEnchantment.dbc` ids).
const SUFFIX_NAME: usize = 7;
const SUFFIX_ENCHANTS: std::ops::Range<usize> = 2..7;
/// `SpellItemEnchantment.dbc`: what it gives, in (English) words, "+3 Intellect".
const ENCHANT_NAME: usize = 13;
/// `ItemVisuals.dbc`: the `ItemVisualEffects.dbc` rows it is made of; and that table's model.
const GLOW_EFFECTS: std::ops::Range<usize> = 1..6;
const GLOW_EFFECT_MODEL: usize = 1;
/// `AuctionHouse.dbc`: its (English) name.
const AUCTION_HOUSE_NAME: usize = 4;
/// `TaxiNodes.dbc`: its (English) name.
const TAXI_NODE_NAME: usize = 5;
/// `UnitBloodLevels.dbc`: the `UnitBlood.dbc` row it splats (at the highest violence level).
const BLOOD_LEVEL_BLOOD: usize = 3;
/// `UnitBlood.dbc`: its first ground splat texture.
const BLOOD_SPLAT: usize = 5;
/// `Faction.dbc`: its (English) name.
const FACTION_NAME: usize = 19;
/// `FactionTemplate.dbc`: the faction a template belongs to.
pub(crate) const FACTION_TEMPLATE_FACTION: usize = 1;

fn load_catalogs(mut catalogs: ResMut<Catalogs>, world_assets: Option<Res<WorldAssets>>) {
    let Some(world_assets) = world_assets else {
        return;
    };
    let mut chain = world_assets.chain.lock_recover();
    let mut read = |path: &str, field: usize| -> Lookup {
        match Dbc::open(&mut chain, &format!("DBFilesClient\\{path}")) {
            Ok(d) => Lookup::new(d.names(field)),
            Err(e) => {
                warn!("forge: {path} unavailable, its ids show without names ({e:#})");
                Lookup::default()
            }
        }
    };
    catalogs.zones = read("AreaTable.dbc", 11);
    catalogs.quest_sorts = read("QuestSort.dbc", 1);
    catalogs.quest_types = read("QuestInfo.dbc", 1);
    catalogs.emotes = read("Emotes.dbc", 1);
    catalogs.skills = read("SkillLine.dbc", 3);
    catalogs.lock_types = read("LockType.dbc", LOCK_TYPE_NAME);
    catalogs.maps = read("Map.dbc", MAP_NAME);
    catalogs.sounds = read("SoundEntries.dbc", SOUND_NAME);
    catalogs.mails = read("MailTemplate.dbc", 1);
    catalogs.spell_focus = read("SpellFocusObject.dbc", 1);
    catalogs.languages = read("Languages.dbc", 1);
    catalogs.auction_houses = read("AuctionHouse.dbc", AUCTION_HOUSE_NAME);
    catalogs.page_looks = read("PageTextMaterial.dbc", 1);
    let nodes = read("TaxiNodes.dbc", TAXI_NODE_NAME);
    catalogs.taxi_paths = joined(&mut chain, "TaxiPath.dbc", &[1, 2], " → ", &nodes);
    catalogs.bloods = bloods(&mut chain);
    catalogs.read_factions(&mut chain);
    catalogs.read_item_sets(&mut chain);
    catalogs.read_enchants(&mut chain);
    catalogs.glows = glows(&mut chain);
    catalogs.locks = match Dbc::open(&mut chain, "DBFilesClient\\Lock.dbc") {
        Ok(d) => lock_cases(&d),
        Err(e) => {
            warn!("forge: Lock.dbc unavailable, locks show without what opens them ({e:#})");
            HashMap::new()
        }
    };
    catalogs.read_spells(&mut chain);
    catalogs.cast_times = times(&mut chain, "SpellCastTimes.dbc", "Instant");
    catalogs.durations = times(&mut chain, "SpellDuration.dbc", "No time");
    catalogs.ranges = ranges(&mut chain);
    catalogs.radii = radii(&mut chain);
    catalogs.spell_icons = file_names(&mut chain, "SpellIcon.dbc");
}

/// A table whose rows are named by other ids in them (`fields`), each said by `names` and
/// joined with `sep`: a flight path by its two stops, a pet's spell list by its spells.
fn joined(chain: &mut Chain, path: &str, fields: &[usize], sep: &str, names: &Lookup) -> Lookup {
    match Dbc::open(chain, &format!("DBFilesClient\\{path}")) {
        Ok(d) => Lookup::new(
            (0..d.len())
                .map(|r| {
                    let parts: Vec<String> = fields
                        .iter()
                        .map(|&f| d.u32(r, f))
                        .filter(|&id| id != 0)
                        .map(|id| names.name(id).map_or_else(|| id.to_string(), str::to_string))
                        .collect();
                    (d.u32(r, 0), parts.join(sep))
                })
                .collect(),
        ),
        Err(e) => {
            warn!("forge: {path} unavailable, its ids show without names ({e:#})");
            Lookup::default()
        }
    }
}

/// A small table named row by row (`name`: the row's name from the open table), empty with
/// a warning when the client lacks it.
fn named(chain: &mut Chain, file: &str, name: impl Fn(&Dbc, usize) -> String) -> Lookup {
    match Dbc::open(chain, &format!("DBFilesClient\\{file}")) {
        Ok(d) => Lookup::new((0..d.len()).map(|r| (d.u32(r, 0), name(&d, r))).collect()),
        Err(e) => {
            warn!("forge: {file} unavailable, its ids show without names ({e:#})");
            Lookup::default()
        }
    }
}

/// A float field of a client table.
fn float_at(d: &Dbc, r: usize, field: usize) -> f32 {
    f32::from_bits(d.u32(r, field))
}

/// A number with no ".0" ("1.5", "30").
fn trim(x: f64) -> String {
    let text = format!("{x:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Milliseconds as a time reads: "1.5 s", "10 min", "2 h".
fn time_text(ms: i64) -> String {
    let seconds = ms as f64 / 1000.0;
    match ms {
        ms if ms >= 3_600_000 => format!("{} h", trim(seconds / 3600.0)),
        ms if ms >= 60_000 => format!("{} min", trim(seconds / 60.0)),
        _ => format!("{} s", trim(seconds)),
    }
}

/// `SpellCastTimes.dbc` and `SpellDuration.dbc` (id, the time in ms, how much it grows a
/// caster level, the time it ends at): "1.5 s", "30 s to 1 min" when it grows, `zero` for
/// none, "Until cancelled" for -1.
fn times(chain: &mut Chain, file: &str, zero: &str) -> Lookup {
    named(chain, file, |d, r| {
        let (base, growth, end) = (d.u32(r, 1) as i32, d.u32(r, 2) as i32, d.u32(r, 3) as i32);
        match base {
            base if base < 0 => "Until cancelled".to_string(),
            0 if growth == 0 => zero.to_string(),
            base if growth != 0 && end != base => format!("{} to {}", time_text(i64::from(base)), time_text(i64::from(end))),
            base => time_text(i64::from(base)),
        }
    })
}

/// `SpellRange.dbc` (id, the least and most yards, flags, its name): "Medium Range (30 yd)",
/// "Hunter Range (8–35 yd)", "Self Only".
fn ranges(chain: &mut Chain) -> Lookup {
    const NAME: usize = 4;
    named(chain, "SpellRange.dbc", |d, r| {
        let (least, most, name) = (float_at(d, r, 1), float_at(d, r, 2), d.str(r, NAME));
        match (least > 0.0, most > 0.0) {
            (_, false) => name.to_string(),
            (false, true) => format!("{name} ({} yd)", trim(f64::from(most))),
            (true, true) => format!("{name} ({}–{} yd)", trim(f64::from(least)), trim(f64::from(most))),
        }
    })
}

/// `SpellRadius.dbc` (id, the yards): "8 yd".
fn radii(chain: &mut Chain) -> Lookup {
    named(chain, "SpellRadius.dbc", |d, r| format!("{} yd", trim(f64::from(float_at(d, r, 1)))))
}

/// A table of files (id, path) named by each file's own name: "Interface\\Icons\\Temp" →
/// "Temp".
fn file_names(chain: &mut Chain, file: &str) -> Lookup {
    named(chain, file, |d, r| d.str(r, 1).rsplit('\\').next().unwrap_or("").to_string())
}

/// `ItemVisuals.dbc` named by the models of its `ItemVisualEffects.dbc` rows
/// ("Spells\\Enchantments\\BlueGlow_Med.mdx" five times → "BlueGlow_Med").
fn glows(chain: &mut Chain) -> Lookup {
    let open = |chain: &mut Chain, path: &str| Dbc::open(chain, &format!("DBFilesClient\\{path}"));
    let (visuals, effects) = match (open(chain, "ItemVisuals.dbc"), open(chain, "ItemVisualEffects.dbc")) {
        (Ok(v), Ok(e)) => (v, e),
        (Err(e), _) | (_, Err(e)) => {
            warn!("forge: the item glow tables are unavailable, glows show without names ({e:#})");
            return Lookup::default();
        }
    };
    let model: HashMap<u32, String> = (0..effects.len())
        .map(|r| {
            let file = effects.str(r, GLOW_EFFECT_MODEL).rsplit('\\').next().unwrap_or("");
            (effects.u32(r, 0), file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_string())
        })
        .collect();
    Lookup::new(
        (0..visuals.len())
            .map(|r| {
                let mut models: Vec<&str> = GLOW_EFFECTS.filter_map(|f| model.get(&visuals.u32(r, f))).map(String::as_str).filter(|m| !m.is_empty()).collect();
                models.dedup();
                let id = visuals.u32(r, 0);
                (id, if models.is_empty() { format!("Glow {id}") } else { models.join(" + ") })
            })
            .collect(),
    )
}

/// `UnitBloodLevels.dbc` named by the colour of its `UnitBlood.dbc` splat
/// ("textures\\BloodSplats\\BloodSplatGreen01" → "Green").
fn bloods(chain: &mut Chain) -> Lookup {
    let open = |chain: &mut Chain, path: &str| Dbc::open(chain, &format!("DBFilesClient\\{path}"));
    let (levels, blood) = match (open(chain, "UnitBloodLevels.dbc"), open(chain, "UnitBlood.dbc")) {
        (Ok(l), Ok(b)) => (l, b),
        (Err(e), _) | (_, Err(e)) => {
            warn!("forge: the blood tables are unavailable, blood shows without names ({e:#})");
            return Lookup::default();
        }
    };
    let colour: HashMap<u32, String> = (0..blood.len())
        .map(|r| {
            let splat = blood.str(r, BLOOD_SPLAT).rsplit('\\').next().unwrap_or("");
            let word = splat.trim_start_matches("BloodSplat").trim_end_matches(|c: char| c.is_ascii_digit());
            (blood.u32(r, 0), word.to_string())
        })
        .collect();
    Lookup::new(
        (0..levels.len())
            .map(|r| {
                let b = levels.u32(r, BLOOD_LEVEL_BLOOD);
                (levels.u32(r, 0), colour.get(&b).cloned().unwrap_or_else(|| format!("Blood {b}")))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lookup_names_by_id() {
        let l = Lookup::new(vec![(448, "Hogger's Claw".into()), (5, "Hogger".into()), (5, "again".into())]);
        assert_eq!(l.name(448), Some("Hogger's Claw"));
        assert_eq!(l.all().iter().map(|x| x.0).collect::<Vec<_>>(), vec![5, 448]);
    }

    #[test]
    fn a_lock_reads_as_what_opens_it() {
        let c = Catalogs {
            lock_types: Lookup::new(vec![(1, "Pick Lock".into()), (6, "Treasure (DND)".into())]),
            locks: HashMap::from([(
                2,
                vec![LockCase::Skill(1, 25), LockCase::Skill(6, 0), LockCase::Item(7)],
            )]),
            ..Default::default()
        };
        let items = Lookup::new(vec![(7, "Shadowforge Key".into())]);
        assert_eq!(
            c.lock_text(2, &items).as_deref(),
            Some("Pick Lock 25 or Treasure or Key: Shadowforge Key")
        );
        assert_eq!(c.lock_text(3, &items), None);
    }
}
