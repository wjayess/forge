//! Names for the ids the editors show: spells, factions, zones, quest categories and types,
//! emotes and skills from the client's tables ([`crate::dbc`]), read once at startup, and
//! [`Lookup`], the id ↔ name list every id field searches.

use std::collections::HashMap;

use bevy::prelude::*;

use benilla_assets::{AssetSet, LockRecover, WorldAssets};

use crate::dbc::Dbc;

pub struct CatalogPlugin;

impl Plugin for CatalogPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Catalogs>()
            .add_systems(Startup, load_catalogs.after(AssetSet::Open));
    }
}

/// Ids and names, by id, with lowercase names for search.
#[derive(Clone, Debug, Default)]
pub struct Lookup {
    list: Vec<(u32, String)>,
    lower: Vec<String>,
    at: HashMap<u32, usize>,
}

impl Lookup {
    pub fn new(mut list: Vec<(u32, String)>) -> Self {
        list.sort_by_key(|(id, _)| *id);
        list.dedup_by_key(|(id, _)| *id);
        let lower = list.iter().map(|(_, n)| n.to_lowercase()).collect();
        let at = list.iter().enumerate().map(|(i, (id, _))| (*id, i)).collect();
        Self { list, lower, at }
    }

    pub fn name(&self, id: u32) -> Option<&str> {
        self.at.get(&id).map(|&i| self.list[i].1.as_str())
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn all(&self) -> &[(u32, String)] {
        &self.list
    }

    /// Up to `limit` matches: the exact id first, then names containing the text.
    pub fn search(&self, text: &str, limit: usize) -> Vec<(u32, &str)> {
        let t = text.trim().to_lowercase();
        let mut out: Vec<(u32, &str)> = Vec::new();
        if let Ok(id) = t.parse::<u32>() {
            if let Some(n) = self.name(id) {
                out.push((id, n));
            }
        }
        for (i, (id, n)) in self.list.iter().enumerate() {
            if out.len() >= limit {
                break;
            }
            if (t.is_empty() || self.lower[i].contains(&t)) && !out.iter().any(|(o, _)| o == id) {
                out.push((*id, n.as_str()));
            }
        }
        out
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

/// (file, name field, rank field) for each catalog; Spell.dbc names carry their rank.
const SPELL_NAME: usize = 120;
const SPELL_RANK: usize = 129;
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
    catalogs.factions = read("Faction.dbc", 19);
    catalogs.zones = read("AreaTable.dbc", 11);
    catalogs.quest_sorts = read("QuestSort.dbc", 1);
    catalogs.quest_types = read("QuestInfo.dbc", 1);
    catalogs.emotes = read("Emotes.dbc", 1);
    catalogs.skills = read("SkillLine.dbc", 3);
    catalogs.lock_types = read("LockType.dbc", LOCK_TYPE_NAME);
    catalogs.item_sets = read("ItemSet.dbc", 1);
    catalogs.locks = match Dbc::open(&mut chain, "DBFilesClient\\Lock.dbc") {
        Ok(d) => lock_cases(&d),
        Err(e) => {
            warn!("forge: Lock.dbc unavailable, locks show without what opens them ({e:#})");
            HashMap::new()
        }
    };
    catalogs.faction_templates = match Dbc::open(&mut chain, "DBFilesClient\\FactionTemplate.dbc") {
        Ok(d) => Lookup::new(
            (0..d.len())
                .map(|r| {
                    let faction = d.u32(r, FACTION_TEMPLATE_FACTION);
                    let name = catalogs
                        .factions
                        .name(faction)
                        .map_or_else(|| format!("Faction {faction}"), str::to_string);
                    (d.u32(r, 0), name)
                })
                .collect(),
        ),
        Err(e) => {
            warn!("forge: FactionTemplate.dbc unavailable, factions show without names ({e:#})");
            Lookup::default()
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_puts_the_exact_id_first() {
        let l = Lookup::new(vec![
            (5, "Hogger".into()),
            (448, "Hogger's Claw".into()),
            (12, "Kobold".into()),
        ]);
        assert_eq!(l.name(448), Some("Hogger's Claw"));
        let r = l.search("448", 10);
        assert_eq!(r[0].0, 448);
        let r = l.search("hog", 10);
        assert_eq!(r.iter().map(|x| x.0).collect::<Vec<_>>(), vec![5, 448]);
        assert_eq!(l.search("", 2).len(), 2);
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
