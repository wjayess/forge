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
    pub suffixes: Lookup,
    /// `CreatureSpellData.dbc`: its spells' names (a pet's action bar).
    pub pet_spells: Lookup,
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
/// `ItemRandomProperties.dbc`: its (English) name, "of the Bear".
const SUFFIX_NAME: usize = 7;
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
    catalogs.item_sets = read("ItemSet.dbc", 1);
    catalogs.maps = read("Map.dbc", MAP_NAME);
    catalogs.sounds = read("SoundEntries.dbc", SOUND_NAME);
    catalogs.mails = read("MailTemplate.dbc", 1);
    catalogs.suffixes = read("ItemRandomProperties.dbc", SUFFIX_NAME);
    catalogs.spell_focus = read("SpellFocusObject.dbc", 1);
    catalogs.languages = read("Languages.dbc", 1);
    catalogs.auction_houses = read("AuctionHouse.dbc", AUCTION_HOUSE_NAME);
    catalogs.page_looks = read("PageTextMaterial.dbc", 1);
    let nodes = read("TaxiNodes.dbc", TAXI_NODE_NAME);
    catalogs.taxi_paths = joined(&mut chain, "TaxiPath.dbc", &[1, 2], " → ", &nodes);
    catalogs.bloods = bloods(&mut chain);
    catalogs.read_factions(&mut chain);
    catalogs.locks = match Dbc::open(&mut chain, "DBFilesClient\\Lock.dbc") {
        Ok(d) => lock_cases(&d),
        Err(e) => {
            warn!("forge: Lock.dbc unavailable, locks show without what opens them ({e:#})");
            HashMap::new()
        }
    };
    catalogs.spells = match Dbc::open(&mut chain, "DBFilesClient\\Spell.dbc") {
        Ok(d) => Lookup::new(
            (0..d.len())
                .map(|r| {
                    let (name, rank) = (d.str(r, SPELL_NAME), d.str(r, SPELL_RANK));
                    let n = if rank.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name} ({rank})")
                    };
                    (d.u32(r, 0), n)
                })
                .collect(),
        ),
        Err(e) => {
            warn!("forge: Spell.dbc unavailable, spell ids show without names ({e:#})");
            Lookup::default()
        }
    };
    catalogs.pet_spells = joined(&mut chain, "CreatureSpellData.dbc", &[1, 2, 3, 4], ", ", &catalogs.spells);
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
