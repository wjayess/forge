//! What a condition can check: VMaNGOS' condition types (`Conditions.h`), each with the values
//! it reads and what they mean, and the option lists those values pick from. All of it goes to
//! the page once ([`catalog_json`]), which draws a condition and says it in words from it.
//!
//! A value's kind says how the page shows it: an id box for a thing forge knows (`spell`,
//! `item`, `quest`, `creature`, `object`, `faction`, `skill`, `area`, `condition`), a number
//! with its unit (`num`, `yd`, `pct`), one of the lists below (`choice:<list>`), or bits of a
//! mask (`flags:<list>`; `races` and `classes` are the page's own).
//!
//! A type's `words` say what it checks, with `{1}`…`{4}` standing for its values as the page
//! names them, and `{any}` for every value set, joined with "or" (an entry or guid among up to
//! four). Its `not` says the same reversed, for a condition that must not hold ("Hasn't turned
//! in {1}"), so a reversed one reads as plain words rather than "Not: …".

use serde_json::{json, Value};

/// One value a type reads: its column, label, kind and what it means (the ?).
pub struct Field {
    pub column: &'static str,
    pub label: &'static str,
    pub kind: &'static str,
    pub help: &'static str,
}

/// One condition type.
pub struct Type {
    pub id: i8,
    /// What the type dropdown groups it under.
    pub group: &'static str,
    pub name: &'static str,
    pub help: &'static str,
    /// What it checks, in words (see the module's notes).
    pub words: &'static str,
    /// The same, reversed ("Doesn't carry {2} × {1}"): how a condition that must not hold is
    /// said. `{k~}` is the other option of value k's two ("Doesn't know" for "Knows").
    pub not: &'static str,
    pub fields: Vec<Field>,
}

impl Type {
    fn new(id: i8, group: &'static str, name: &'static str, words: &'static str, help: &'static str) -> Self {
        Self { id, group, name, help, words, not: "", fields: Vec::new() }
    }

    fn not(mut self, words: &'static str) -> Self {
        self.not = words;
        self
    }

    fn f(mut self, column: &'static str, label: &'static str, kind: &'static str, help: &'static str) -> Self {
        self.fields.push(Field { column, label, kind, help });
        self
    }

    /// A comparison in `column`: whether the number must be exactly, at least or at most it.
    fn cmp(self, column: &'static str) -> Self {
        self.f(column, "compared", "choice:compare", "Whether it must be exactly the number, at least it or at most it.")
    }
}

/// The groups, in the dropdown's order.
pub const GROUPS: [&str; 8] = ["Player", "Quests", "Items", "Places", "Creatures and objects", "Instances and map events", "Logic", "Other"];

/// Every type VMaNGOS knows (`ConditionType`, −3…59).
pub fn types() -> Vec<Type> {
    use Type as T;
    const PLAYER: &str = "Player";
    const QUESTS: &str = "Quests";
    const ITEMS: &str = "Items";
    const PLACES: &str = "Places";
    const THINGS: &str = "Creatures and objects";
    const MAPS: &str = "Instances and map events";
    const LOGIC: &str = "Logic";
    const OTHER: &str = "Other";
    const SUB: &str = "A condition it combines; 0 = none.";
    vec![
        T::new(-3, LOGIC, "Not", "Not: {1}", "The opposite of another condition. Old: the \"Reverse the result\" box does the same on any condition.")
            .not("{1}")
            .f("value1", "condition", "condition", "The condition reversed."),
        T::new(-2, LOGIC, "Any of", "Any of: {any}", "Holds when at least one of the conditions it combines holds.")
            .not("None of: {any}")
            .f("value1", "condition", "condition", SUB)
            .f("value2", "or", "condition", SUB)
            .f("value3", "or", "condition", SUB)
            .f("value4", "or", "condition", SUB),
        T::new(-1, LOGIC, "All of", "All of: {any}", "Holds only when every condition it combines holds.")
            .not("Not all of: {any}")
            .f("value1", "condition", "condition", SUB)
            .f("value2", "and", "condition", SUB)
            .f("value3", "and", "condition", SUB)
            .f("value4", "and", "condition", SUB),
        T::new(0, OTHER, "Always", "Always", "Always holds (for the server's own use).")
            .not("Never"),
        T::new(1, PLAYER, "Has an aura", "Has the aura of {1} (effect {2})", "The target has an aura from a spell.")
            .not("Doesn't have the aura of {1} (effect {2})")
            .f("value1", "spell", "spell", "The spell whose aura it must have.")
            .f("value2", "effect", "num", "Which of the spell's effects (0–2) made the aura."),
        T::new(2, ITEMS, "Carries an item", "Carries {2} × {1}", "The player has the item in their bags (not the bank).")
            .not("Doesn't carry {2} × {1}")
            .f("value1", "item", "item", "The item.")
            .f("value2", "count", "num", "How many at least."),
        T::new(3, ITEMS, "Wears an item", "Wears {1}", "The player has the item equipped.")
            .not("Doesn't wear {1}").f("value1", "item", "item", "The item."),
        T::new(4, PLACES, "Is in an area", "Is in {1}", "The target (or source) is in the zone or area.")
            .not("Isn't in {1}").f("value1", "area", "area", "The zone or area."),
        T::new(5, PLAYER, "Reputation at least", "Is at least {2} with {1}", "The player's standing with a faction is this rank or better.")
            .not("Is below {2} with {1}")
            .f("value1", "faction", "faction", "The faction.")
            .f("value2", "rank", "choice:rank", "The lowest rank that holds."),
        T::new(6, PLAYER, "Is on a side", "Is {1}", "The player is Alliance or Horde.")
            .not("Isn't {1}").f("value1", "side", "choice:team", "The side."),
        T::new(7, PLAYER, "Skill at least", "Has {1} at {2} or more", "The player knows the skill at this value or higher.")
            .not("Has {1} below {2}")
            .f("value1", "skill", "skill", "The skill.")
            .f("value2", "value", "num", "The lowest skill value that holds."),
        T::new(8, QUESTS, "Has done a quest", "Has turned in {1}", "The player has turned the quest in.")
            .not("Hasn't turned in {1}").f("value1", "quest", "quest", "The quest."),
        T::new(9, QUESTS, "Has a quest", "Has {1} ({2})", "The player has the quest in their log.")
            .not("Doesn't have {1} ({2})")
            .f("value1", "quest", "quest", "The quest.")
            .f("value2", "while", "choice:quest_state", "Whether it must still be incomplete, already complete, or either."),
        T::new(10, PLAYER, "Argent Dawn commission", "Wears an Argent Dawn commission", "The player has an Argent Dawn commission's aura.")
            .not("Doesn't wear an Argent Dawn commission"),
        T::new(11, OTHER, "Saved variable", "Saved variable {1} is {3} {2}", "One of the server's saved variables (`variables`) compared with a number.")
            .not("Saved variable {1} isn't {3} {2}")
            .f("value1", "variable", "num", "The variable's index.")
            .f("value2", "number", "num", "The number it is compared with.")
            .cmp("value3"),
        T::new(12, OTHER, "Game event running", "Game event {1} is running", "The game event is on now.")
            .not("Game event {1} isn't running").f("value1", "event", "game_event", "The game event's id."),
        T::new(13, THINGS, "Can't reach its victim", "Can't find a path to its victim", "The source is chasing a victim but can't find a path to it.")
            .not("Can find a path to its victim"),
        T::new(14, PLAYER, "Race and class", "Is {1} and {2}", "The player is one of the races and one of the classes.")
            .not("Isn't {1} and {2}")
            .f("value1", "races", "flags:races", "The races that hold; none = any race.")
            .f("value2", "classes", "flags:classes", "The classes that hold; none = any class."),
        T::new(15, PLAYER, "Level", "Is level {2} {1}", "The target's level compared with a number.")
            .not("Isn't level {2} {1}")
            .f("value1", "level", "num", "The level.")
            .cmp("value2"),
        T::new(16, THINGS, "Is a creature or object", "Is entry {any}", "The source is one of these creatures or gameobjects (by entry).")
            .not("Isn't entry {any}")
            .f("value1", "entry", "num", "A creature's or gameobject's entry.")
            .f("value2", "or", "num", "Another entry; 0 = none.")
            .f("value3", "or", "num", "Another entry; 0 = none.")
            .f("value4", "or", "num", "Another entry; 0 = none."),
        T::new(17, PLAYER, "Knows a spell", "{2} {1}", "Whether the player has learned the spell.")
            .not("{2~} {1}")
            .f("value1", "spell", "spell", "The spell.")
            .f("value2", "holds when it", "choice:knows", "Knows it, or doesn't."),
        T::new(18, MAPS, "Instance script says", "Map {1}'s script check {2}", "Asks the instance's C++ script; what the number means is the script's own.")
            .not("Map {1}'s script check {2} fails")
            .f("value1", "map", "map", "The map's id.")
            .f("value2", "check", "num", "The script's own number for what it checks."),
        T::new(19, QUESTS, "Can take a quest", "Can take {1}", "The player may accept the quest now.")
            .not("Can't take {1}").f("value1", "quest", "quest", "The quest."),
        T::new(20, THINGS, "A creature is near", "{1} is within {2} yd", "A creature of this entry is near the target.")
            .not("{1} isn't within {2} yd")
            .f("value1", "creature", "creature", "The creature.")
            .f("value2", "within", "yd", "How near it must be.")
            .f("value3", "dead", "yesno", "It must be dead (else alive).")
            .f("value4", "not itself", "yesno", "The target itself doesn't count."),
        T::new(21, THINGS, "An object is near", "{1} is within {2} yd", "A gameobject of this entry is near the target.")
            .not("{1} isn't within {2} yd")
            .f("value1", "gameobject", "object", "The gameobject.")
            .f("value2", "within", "yd", "How near it must be."),
        T::new(22, QUESTS, "Never had a quest", "Has never taken or turned in {1}", "The player has neither the quest in their log nor done it.")
            .not("Has taken or turned in {1}")
            .f("value1", "quest", "quest", "The quest."),
        T::new(23, ITEMS, "Has an item, bank too", "Has {2} × {1} (bank too)", "The player has the item in their bags or bank.")
            .not("Doesn't have {2} × {1} (bank too)")
            .f("value1", "item", "item", "The item.")
            .f("value2", "count", "num", "How many at least."),
        T::new(24, OTHER, "Content patch", "The content patch is {2} {1}", "The server's content patch (`WowPatch`, 0–10) compared with a number.")
            .not("The content patch isn't {2} {1}")
            .f("value1", "patch", "num", "The patch (0 = 1.2 … 10 = 1.12).")
            .cmp("value2"),
        T::new(25, THINGS, "Escort", "Escort check ({1}, within {2} yd)", "For escort quests: fails when one of the two is dead (as the flags say) or they're too far apart.")
            .not("The escort check fails ({1}, within {2} yd)")
            .f("value1", "fails when", "flags:escort", "Which deaths make it fail.")
            .f("value2", "within", "yd", "How near the two must stay; 0 = any distance."),
        T::new(26, OTHER, "Holiday running", "Holiday {1} is on", "A holiday is on. Better: Game event running.")
            .not("Holiday {1} is off").f("value1", "holiday", "num", "The holiday's id."),
        T::new(27, PLAYER, "Gender", "Is {1}", "The target's gender.")
            .not("Isn't {1}").f("value1", "gender", "choice:gender", "The gender."),
        T::new(28, PLAYER, "Is a player", "Is {1}", "The target is a player (or, if so set, something a player owns: a pet, a totem).")
            .not("Isn't {1}")
            .f("value1", "counts", "choice:player", "Players only, or what they own too."),
        T::new(29, PLAYER, "Skill below", "Has {1} under {2}", "The player knows the skill below this value (1 = doesn't know it at all).")
            .not("Has {1} at {2} or more")
            .f("value1", "skill", "skill", "The skill.")
            .f("value2", "under", "num", "The value it must be under; 1 = holds when the skill isn't known."),
        T::new(30, PLAYER, "Reputation at most", "Is at most {2} with {1}", "The player's standing with a faction is this rank or worse.")
            .not("Is above {2} with {1}")
            .f("value1", "faction", "faction", "The faction.")
            .f("value2", "rank", "choice:rank", "The highest rank that holds."),
        T::new(31, THINGS, "Has a flag", "Update field {1} has bits {2}", "The source has the bits on in one of its update fields (raw; for experts).")
            .not("Update field {1} doesn't have bits {2}")
            .f("value1", "field", "num", "The update field's index.")
            .f("value2", "bits", "num", "The bits."),
        T::new(32, THINGS, "Last waypoint", "Its last waypoint is {2} {1}", "The source creature's last waypoint reached, compared with a number.")
            .not("Its last waypoint isn't {2} {1}")
            .f("value1", "waypoint", "num", "The waypoint's number.")
            .cmp("value2"),
        T::new(33, PLACES, "Is on a map", "Is on map {1}", "The map it is on.")
            .not("Isn't on map {1}").f("value1", "map", "map", "The map's id."),
        T::new(34, MAPS, "Instance data", "Instance data {1} is {3} {2}", "A number the instance's script keeps, compared with a number.")
            .not("Instance data {1} isn't {3} {2}")
            .f("value1", "index", "num", "Which of the script's numbers.")
            .f("value2", "number", "num", "The number it is compared with.")
            .cmp("value3"),
        T::new(35, MAPS, "Map event data", "Map event {1}'s data {2} is {4} {3}", "A number a scripted map event keeps, compared with a number.")
            .not("Map event {1}'s data {2} isn't {4} {3}")
            .f("value1", "event", "num", "The map event's id.")
            .f("value2", "index", "num", "Which of its numbers.")
            .f("value3", "number", "num", "The number it is compared with.")
            .cmp("value4"),
        T::new(36, MAPS, "Map event running", "Map event {1} is running", "A scripted map event is running.")
            .not("Map event {1} isn't running").f("value1", "event", "num", "The map event's id."),
        T::new(37, THINGS, "Can see each other", "Source and target can see each other", "The source and target are in line of sight of each other.")
            .not("Source and target can't see each other"),
        T::new(38, THINGS, "Distance to the target", "Source is {2} {1} yd from the target", "The distance between source and target compared with a number.")
            .not("Source isn't {2} {1} yd from the target")
            .f("value1", "distance", "yd", "The distance.")
            .cmp("value2"),
        T::new(39, THINGS, "Is moving", "Is moving", "The target is moving.")
            .not("Isn't moving"),
        T::new(40, THINGS, "Has a pet", "Has a pet", "The target has a pet.")
            .not("Has no pet"),
        T::new(41, THINGS, "Health", "Health is {2} {1}%", "The target's health in percent, compared with a number.")
            .not("Health isn't {2} {1}%")
            .f("value1", "health", "pct", "The percent.")
            .cmp("value2"),
        T::new(42, THINGS, "Mana", "Mana is {2} {1}%", "The target's mana in percent, compared with a number.")
            .not("Mana isn't {2} {1}%")
            .f("value1", "mana", "pct", "The percent.")
            .cmp("value2"),
        T::new(43, THINGS, "Is in combat", "Is in combat", "The target is in combat.")
            .not("Isn't in combat"),
        T::new(44, THINGS, "Reaction", "Its reaction is {2} {1}", "How the target feels about the source (a reputation rank), compared.")
            .not("Its reaction isn't {2} {1}")
            .f("value1", "reaction", "choice:rank", "The rank.")
            .cmp("value2"),
        T::new(45, PLAYER, "Is in a group", "Is in a group", "The player is in a party or raid.")
            .not("Isn't in a group"),
        T::new(46, THINGS, "Is alive", "Is alive", "The target is alive.")
            .not("Is dead"),
        T::new(47, MAPS, "Map event's targets", "Every target of map event {1} meets {2}", "Every extra target of a scripted map event meets a condition.")
            .not("Not every target of map event {1} meets {2}")
            .f("value1", "event", "num", "The map event's id.")
            .f("value2", "condition", "condition", "The condition each must meet."),
        T::new(48, THINGS, "Object is spawned", "The object is spawned", "The target gameobject is in the world now.")
            .not("The object isn't spawned"),
        T::new(49, THINGS, "Object loot state", "The object is {1}", "The target gameobject's loot state.")
            .not("The object isn't {1}").f("value1", "state", "choice:loot_state", "The state."),
        T::new(50, THINGS, "Object spawn meets", "Object spawn {1} meets {2}", "The gameobject spawn with this guid exists and meets a condition.")
            .not("Object spawn {1} doesn't meet {2}")
            .f("value1", "guid", "num", "The gameobject spawn's guid.")
            .f("value2", "condition", "condition", "The condition it must meet."),
        T::new(51, PLAYER, "PvP rank", "PvP rank is {2} {1}", "The player's honor rank, compared with a number.")
            .not("PvP rank isn't {2} {1}")
            .f("value1", "rank", "num", "The rank (0 = none, 5 = Private / Scout … 18 = Grand Marshal / High Warlord).")
            .cmp("value2"),
        T::new(52, THINGS, "Is a spawn", "Is spawn {any}", "The source is one of these spawns (by guid).")
            .not("Isn't spawn {any}")
            .f("value1", "guid", "num", "A spawn's guid.")
            .f("value2", "or", "num", "Another guid; 0 = none.")
            .f("value3", "or", "num", "Another guid; 0 = none.")
            .f("value4", "or", "num", "Another guid; 0 = none."),
        T::new(53, OTHER, "Time of day", "The server's time is {1}:{2}–{3}:{4}", "The server's local time is in this range.")
            .not("The server's time isn't {1}:{2}–{3}:{4}")
            .f("value1", "from hour", "num", "The hour it starts (0–23).")
            .f("value2", "minute", "num", "The minute it starts.")
            .f("value3", "to hour", "num", "The hour it ends (0–23).")
            .f("value4", "minute", "num", "The minute it ends."),
        T::new(54, PLACES, "Near a point", "Is within {4} yd of {1}, {2}, {3}", "The target is near a point.")
            .not("Isn't within {4} yd of {1}, {2}, {3}")
            .f("value1", "x", "num", "The point's x.")
            .f("value2", "y", "num", "The point's y.")
            .f("value3", "z", "num", "The point's z.")
            .f("value4", "within", "yd", "How near."),
        T::new(55, THINGS, "Object state", "The object is {1}", "The target gameobject's state (a door open or shut…).")
            .not("The object isn't {1}").f("value1", "state", "choice:go_state", "The state."),
        T::new(56, THINGS, "A player is near", "{1} player is within {2} yd", "A player is near the target.")
            .not("No player is within {2} yd ({1})")
            .f("value1", "who", "choice:nearby", "Any player, or only a hostile or friendly one.")
            .f("value2", "within", "yd", "How near."),
        T::new(57, THINGS, "Is in a creature group", "Is in creature group {1}", "The source creature is in a creature group (a formation).")
            .not("Isn't in creature group {1}")
            .f("value1", "leader", "num", "The group's leader (its spawn guid); 0 = any group."),
        T::new(58, THINGS, "Creature group dead", "Its creature group is dead", "Every creature of the source creature's group is dead.")
            .not("Its creature group isn't all dead"),
        T::new(59, PLACES, "Has explored an area", "Has explored {1}", "The player has explored the area (its spot on the map is uncovered).")
            .not("Hasn't explored {1}")
            .f("value1", "area", "area", "The area."),
    ]
}

/// The reputation ranks (`ReputationRank`).
const RANKS: &[(i64, &str)] = &[(0, "Hated"), (1, "Hostile"), (2, "Unfriendly"), (3, "Neutral"), (4, "Friendly"), (5, "Honored"), (6, "Revered"), (7, "Exalted")];

/// The option lists the values pick from.
pub fn options() -> Value {
    let list = |l: &[(i64, &str)]| l.iter().map(|(v, n)| json!([v, n])).collect::<Vec<_>>();
    json!({
        "compare": list(&[(0, "exactly"), (1, "at least"), (2, "at most")]),
        "rank": list(RANKS),
        "team": list(&[(469, "Alliance"), (67, "Horde")]),
        "quest_state": list(&[(0, "complete or not"), (1, "not complete yet"), (2, "complete")]),
        "knows": list(&[(0, "Knows"), (1, "Doesn't know")]),
        "gender": list(&[(0, "male"), (1, "female"), (2, "neither")]),
        "player": list(&[(0, "a player"), (1, "a player or theirs")]),
        "loot_state": list(&[(0, "not ready"), (1, "ready"), (2, "in use"), (3, "just used")]),
        "go_state": list(&[(0, "open (used)"), (1, "shut (ready)"), (2, "open another way")]),
        "nearby": list(&[(0, "Any"), (1, "A hostile"), (2, "A friendly")]),
        "escort": list(&[(1, "it dies"), (2, "the player dies or leaves")]),
    })
}

/// Everything the page needs: the groups, the types and the option lists.
pub fn catalog_json() -> Value {
    json!({
        "groups": GROUPS,
        "types": types().iter().map(|t| json!([
            t.id, t.group, t.name, t.help, t.words, t.not,
            t.fields.iter().map(|f| json!([f.column, f.label, f.kind, f.help])).collect::<Vec<_>>(),
        ])).collect::<Vec<_>>(),
        "options": options(),
    })
}

/// The values of every type that name another condition (`AND`, `OR`, `NOT`, a map event's
/// targets, an object spawn): (type, column).
pub fn condition_values() -> Vec<(i8, &'static str)> {
    types().iter().flat_map(|t| t.fields.iter().filter(|f| f.kind == "condition").map(move |f| (t.id, f.column))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every type once, from −3 to 59, in a known group, each value a real column once, every
    /// list it names there.
    #[test]
    fn types_are_whole() {
        let all = types();
        assert_eq!(all.iter().map(|t| t.id).collect::<Vec<_>>(), (-3..=59).collect::<Vec<i8>>());
        let lists = options();
        for t in &all {
            assert!(GROUPS.contains(&t.group), "{}: {}", t.name, t.group);
            let mut seen = Vec::new();
            for f in &t.fields {
                assert!(["value1", "value2", "value3", "value4"].contains(&f.column), "{}: {}", t.name, f.column);
                assert!(!seen.contains(&f.column), "{}: {} twice", t.name, f.column);
                seen.push(f.column);
                if let Some(list) = f.kind.strip_prefix("choice:").or_else(|| f.kind.strip_prefix("flags:")) {
                    assert!(lists.get(list).is_some() || ["races", "classes"].contains(&list), "{}: no list {list}", t.name);
                }
            }
            // The words, either way, name only values it has; a type says both ways.
            assert!(!t.not.is_empty(), "{}: no reversed words", t.name);
            for k in 1..=4 {
                for w in [t.words, t.not] {
                    if w.contains(&format!("{{{k}}}")) || w.contains(&format!("{{{k}~}}")) {
                        assert!(seen.contains(&format!("value{k}").as_str()), "{}: {{{k}}} isn't a value", t.name);
                    }
                }
            }
        }
    }
}
