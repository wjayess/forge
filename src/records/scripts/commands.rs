//! What a script step can do: VMaNGOS' script commands (`ScriptCommands.h`), each with the
//! columns it reads and what they mean, who the step acts on (`target_type`, `ScriptTarget`),
//! the step flags (`data_flags`) and the option lists the values pick from. All of it goes to
//! the page once ([`catalog_json`]), which draws a step from it.
//!
//! A value's kind says how the page shows it: an id box for a thing forge knows (`spell`,
//! `creature`, `item`, `quest`, `object`, `faction`, `display`, `emote`, `condition`, `script`,
//! `text`: a broadcast text, picked by its words or written new), a number with its unit (`s`, `ms`,
//! `yd`, `pct`, `num`, `float`), a tick (`yesno`), or one of the lists below (`choice:<list>`,
//! `flags:<list>`). A command choosing one of up to four things by chance has them as
//! [`Slots`]: id │ chance pairs the page shows as a list box (only the ones in use).

use serde_json::{json, Value};

use crate::records::broadcast;

/// One value a command reads: its column, label, kind and what it means (the ?).
pub struct Field {
    pub column: &'static str,
    pub label: &'static str,
    pub kind: &'static str,
    pub help: &'static str,
}

/// Up to four ids of one kind, each with its chance: `datalong`… hold the ids, `dataint`…
/// the chances, in order; the first with id 0 ends the list.
pub struct Slots {
    pub kind: &'static str,
    pub help: &'static str,
}

/// Each slot's id and chance columns.
pub const SLOT_COLUMNS: [(&str, &str); 4] = [("datalong", "dataint"), ("datalong2", "dataint2"), ("datalong3", "dataint3"), ("datalong4", "dataint4")];

/// One script command.
pub struct Command {
    pub id: u32,
    pub name: &'static str,
    pub help: &'static str,
    /// Whether it acts on a target (who the step is "at").
    pub target: bool,
    pub fields: Vec<Field>,
    /// The things it picks from by chance, if it is such a command.
    pub slots: Option<Slots>,
}

impl Command {
    fn new(id: u32, name: &'static str, help: &'static str) -> Self {
        Self { id, name, help, target: false, fields: Vec::new(), slots: None }
    }

    /// It acts on a target.
    fn at(mut self) -> Self {
        self.target = true;
        self
    }

    fn f(mut self, column: &'static str, label: &'static str, kind: &'static str, help: &'static str) -> Self {
        self.fields.push(Field { column, label, kind, help });
        self
    }

    /// x, y, z and facing.
    fn place(self, help: &'static str) -> Self {
        self.f("x", "x", "float", help)
            .f("y", "y", "float", help)
            .f("z", "z", "float", help)
            .f("o", "facing", "float", "Facing in radians (0 = north… as the game turns).")
    }

    /// Four ids of a kind, each with its chance (one of four scripts or spell lists).
    fn four(mut self, kind: &'static str, help: &'static str) -> Self {
        self.slots = Some(Slots { kind, help });
        self
    }
}

/// Every command VMaNGOS knows (`SCRIPT_COMMAND_*`, 0–93).
pub fn commands() -> Vec<Command> {
    use Command as C;
    const GUID_GO: &str = "The object spawn (its guid); 0 = the step's own source or target.";
    vec![
        C::new(0, "Say", "Says, yells, whispers or emotes a text (one of up to four, at random).")
            .f("datalong", "how", "choice:talk", "How it's said: as its text says (its Said as, in the Texts editor), or always say, yell, emote, whisper… (whispers and boss whispers go to the target).")
            .f("dataint", "text", "text", "The words (broadcast_text). $N in them is the target's name.")
            .f("dataint2", "or", "text", "Another text to pick from at random; 0 = none.")
            .f("dataint3", "or", "text", "Another text to pick from at random; 0 = none.")
            .f("dataint4", "or", "text", "Another text to pick from at random; 0 = none.")
            .at(),
        C::new(1, "Emote", "Plays an emote (one of up to four, at random).")
            .f("datalong", "emote", "emote", "The emote played.")
            .f("datalong2", "or", "emote", "Another to pick from at random; 0 = none.")
            .f("datalong3", "or", "emote", "Another to pick from at random; 0 = none.")
            .f("datalong4", "or", "emote", "Another to pick from at random; 0 = none.")
            .f("dataint", "at the target", "yesno", "Turns to the target first."),
        C::new(2, "Set a field", "Sets one of the object's update fields to a number (raw; for experts).")
            .f("datalong", "field", "num", "The update field's index.")
            .f("datalong2", "value", "num", "What it's set to."),
        C::new(3, "Move to", "Walks or runs to a point.")
            .f("datalong", "point is", "choice:move_coords", "Where the point is: the place given, relative to the target, a distance from the target, or a random spot near the place.")
            .f("datalong2", "taking", "ms", "How long the walk takes (sets the speed); 0 = its own speed.")
            .f("datalong3", "options", "flags:move_options", "How it moves there.")
            .f("datalong4", "flags", "flags:move_to", "Forced: no check that it can move. Point movement: it stops what it was doing.")
            .f("dataint", "point id", "num", "Its arrival is reported as this point (for AI events \"It reaches a point\").")
            .place("Where it goes (see \"point is\").")
            .at(),
        C::new(4, "Change flags", "Sets, removes or toggles bits of an update field (raw; for experts).")
            .f("datalong", "field", "num", "The update field's index.")
            .f("datalong2", "bits", "num", "The bits.")
            .f("datalong3", "how", "choice:modify_flags", "Toggle, set or remove them."),
        C::new(5, "Stop casting", "Interrupts what it's casting.")
            .f("datalong", "with delayed", "yesno", "Stops delayed spells too.")
            .f("datalong2", "only spell", "spell", "Only this spell; 0 = any."),
        C::new(6, "Teleport", "Teleports it to a place.")
            .f("datalong", "map", "map", "The map (players only, but it must be set).")
            .f("datalong2", "options", "flags:teleport", "How the teleport works.")
            .place("Where it goes."),
        C::new(7, "Explore quest", "Completes a quest's explore objective for the player.")
            .f("datalong", "quest", "quest", "The quest.")
            .f("datalong2", "within", "yd", "Only if the player is this close; 0 = anywhere.")
            .f("datalong3", "for the group", "yesno", "The player's group gets it too.")
            .at(),
        C::new(8, "Kill credit", "Gives the player credit for killing a creature (a kill objective).")
            .f("datalong", "creature", "creature", "The creature it counts as.")
            .f("datalong2", "for the group", "yesno", "The player's group gets it too."),
        C::new(9, "Respawn an object", "Makes an object spawn appear.")
            .f("datalong", "object", "object_guid", GUID_GO)
            .f("datalong2", "gone after", "s", "Seconds until it goes again (at least 5)."),
        C::new(10, "Summon a creature", "Summons a creature for a while.")
            .f("datalong", "creature", "creature", "The creature summoned.")
            .f("datalong2", "for", "ms", "How long it stays (see \"despawns\").")
            .f("datalong3", "at most", "num", "With Unique: no more than this many nearby; 0 = 1.")
            .f("datalong4", "within", "yd", "With Unique: how far \"nearby\" reaches.")
            .f("dataint", "flags", "flags:summon", "How the summoned creature behaves.")
            .f("dataint2", "then runs", "script", "A generic script run by it once summoned; 0 = none.")
            .f("dataint3", "attacks", "choice:target", "Who it attacks once summoned; 0 = no one.")
            .f("dataint4", "despawns", "choice:despawn", "When it goes away.")
            .place("Where it appears (0 0 0 = beside the summoner)."),
        C::new(11, "Open a door", "Opens a door or presses a button.")
            .f("datalong", "door", "object_guid", GUID_GO)
            .f("datalong2", "closes after", "s", "Seconds until it closes again (at least 3)."),
        C::new(12, "Close a door", "Closes a door.")
            .f("datalong", "door", "object_guid", GUID_GO)
            .f("datalong2", "opens after", "s", "Seconds until it opens again (at least 3)."),
        C::new(13, "Use an object", "The object is used by the target (as if clicked).").at(),
        C::new(14, "Remove an aura", "Removes an aura.").f("datalong", "spell", "spell", "The aura's spell."),
        C::new(15, "Cast a spell", "Casts a spell at the target.")
            .f("datalong", "spell", "spell", "The spell.")
            .f("datalong2", "flags", "flags:cast", "How it's cast.")
            .at(),
        C::new(16, "Play a sound", "Plays a sound.")
            .f("datalong", "sound", "sound", "The sound (SoundEntries.dbc).")
            .f("datalong2", "flags", "flags:sound", "Who hears it.")
            .at(),
        C::new(17, "Give an item", "Gives the player an item.")
            .f("datalong", "item", "item", "The item.")
            .f("datalong2", "how many", "num", "How many."),
        C::new(18, "Despawn", "The creature goes away (and comes back later).")
            .f("datalong", "after", "ms", "Milliseconds until it goes.")
            .f("datalong2", "back after", "s", "Seconds until it respawns; 0 = its usual time."),
        C::new(19, "Change weapons", "Changes what it holds.")
            .f("datalong", "back to its own", "yesno", "Puts its own weapons back (the rest is ignored).")
            .f("dataint", "main hand", "item", "0 = empty.")
            .f("dataint2", "off hand", "item", "0 = empty.")
            .f("dataint3", "ranged", "item", "0 = empty."),
        C::new(20, "Change movement", "Starts a kind of movement.")
            .f("datalong", "movement", "choice:motion", "The movement.")
            .f("datalong2", "yes/no value", "yesno", "Its meaning depends on the movement.")
            .f("datalong3", "number value", "num", "Its meaning depends on the movement.")
            .f("datalong4", "clear others", "yesno", "Drops the movements it had first.")
            .f("x", "distance", "yd", "For some movements.")
            .f("o", "angle", "float", "For some movements."),
        C::new(21, "Stay active", "Keeps it updating even with no player near.").f("datalong", "on", "yesno", "On or off."),
        C::new(22, "Change faction", "Changes its faction.")
            .f("datalong", "faction", "faction", "The faction template; 0 = back to its own.")
            .f("datalong2", "until", "flags:temp_faction", "When its own faction comes back; none = for good."),
        C::new(23, "Morph", "Changes how it looks.")
            .f("datalong", "into", "num", "A creature's entry, or a display id (see the tick); 0 = back to its own look.")
            .f("datalong2", "is a display", "yesno", "\"into\" is a display id, not a creature."),
        C::new(24, "Mount", "Puts it on a mount.")
            .f("datalong", "mount", "num", "A creature's entry, or a display id (see the tick); 0 = dismount.")
            .f("datalong2", "is a display", "yesno", "\"mount\" is a display id, not a creature.")
            .f("datalong3", "for good", "yesno", "Stays mounted after evading."),
        C::new(25, "Run", "Runs or walks from now on.").f("datalong", "run", "yesno", "On = run, off = walk."),
        C::new(26, "Attack", "Attacks the target.").at(),
        C::new(27, "Become another creature", "Turns into another creature (its stats, look and AI).").f("datalong", "creature", "creature", "The creature it becomes."),
        C::new(28, "Stand state", "Sits, kneels, sleeps or stands.").f("datalong", "state", "choice:stand", "How it stands."),
        C::new(29, "Change threat", "Changes its threat toward some of its enemies.")
            .f("datalong", "toward", "choice:threat", "Whose threat changes.")
            .f("x", "by", "pct", "Percent added (negative takes away)."),
        C::new(30, "Fly a taxi path", "Puts the player on a flight path.").f("datalong", "path", "taxi_path", "The taxi path (TaxiPath.dbc)."),
        C::new(31, "Stop the script if…", "Ends the script when a creature is (or isn't) near.")
            .f("datalong", "creature", "creature", "The creature looked for; 0 = the source itself.")
            .f("datalong2", "within", "yd", "How far it looks.")
            .f("datalong3", "stop if", "choice:terminate", "Stop when it isn't found, or when it is."),
        C::new(32, "Stop the script unless…", "Ends the script when a condition holds (or doesn't).")
            .f("datalong", "condition", "condition", "The condition.")
            .f("datalong2", "then fails quest", "quest", "A quest the player fails when it stops; 0 = none.")
            .f("datalong3", "stop when false", "yesno", "Stops when the condition fails (else when it holds)."),
        C::new(33, "Evade", "Leaves combat and goes home."),
        C::new(34, "Set home", "Changes where it goes home to.")
            .f("datalong", "home is", "choice:home", "The place given, where it stands now, or its spawn point.")
            .place("The new home (with \"the place given\")."),
        C::new(35, "Turn to", "Turns to face the target or a direction.")
            .f("datalong", "face", "choice:turn", "The target, or the facing given.")
            .f("o", "facing", "float", "Radians (with \"the facing given\").")
            .at(),
        C::new(36, "Meeting stone", "Joins the player to the meeting stone's queue.").f("datalong", "area", "area", "The area (AreaTable.dbc)."),
        C::new(37, "Set instance data", "Sets a number the instance's script keeps.")
            .f("datalong", "field", "num", "Which number.")
            .f("datalong2", "value", "num", "The value.")
            .f("datalong3", "how", "choice:inst", "Set it, add to it, take from it."),
        C::new(38, "Set instance data (guid)", "Sets a guid the instance's script keeps.")
            .f("datalong", "field", "num", "Which guid.")
            .f("datalong2", "value", "num", "The value (with \"the value\").")
            .f("datalong3", "how", "choice:inst64", "The value given, or the source's guid.")
            .at(),
        C::new(39, "Start a script", "Starts one of up to four generic scripts, by chance.").four("script", "A generic_scripts id; 0 = none."),
        C::new(40, "Take an item", "Takes items from the player.").f("datalong", "item", "item", "The item.").f("datalong2", "how many", "num", "How many."),
        C::new(41, "Remove itself", "The object or creature is removed from the world."),
        C::new(42, "Melee", "Lets it melee, or not.").f("datalong", "on", "yesno", "On or off."),
        C::new(43, "Combat movement", "Lets it chase in combat, or not.").f("datalong", "on", "yesno", "On or off."),
        C::new(44, "Set phase", "Sets its AI phase (AI events can skip phases).")
            .f("datalong", "phase", "num", "The phase, or how much it moves.")
            .f("datalong2", "how", "choice:phase", "Set it, raise it or lower it."),
        C::new(45, "Random phase", "Sets one of four phases at random.")
            .f("datalong", "phase", "num", "One phase.")
            .f("datalong2", "or", "num", "Another.")
            .f("datalong3", "or", "num", "Another.")
            .f("datalong4", "or", "num", "Another."),
        C::new(46, "Phase in a range", "Sets a random phase between two.").f("datalong", "from", "num", "The least.").f("datalong2", "to", "num", "The most."),
        C::new(47, "Flee", "Runs away in fear.").f("datalong", "for help", "yesno", "Looks for help instead of fleeing at random."),
        C::new(48, "Deal damage", "Hurts the target.")
            .f("datalong", "damage", "num", "How much.")
            .f("datalong2", "is a percent", "yesno", "\"damage\" is a percent of the target's health.")
            .at(),
        C::new(49, "Pull the zone", "Puts every player in the instance in combat with it.").f("datalong", "first pulse", "yesno", "Only the first pull."),
        C::new(50, "Call for help", "Calls nearby friends into the fight.").f("x", "within", "yd", "How far the call reaches."),
        C::new(51, "Weapons", "Draws or puts away its weapons.").f("datalong", "weapons", "choice:sheath", "Unarmed, melee or ranged."),
        C::new(52, "Can't drop below", "Its health never goes under an amount.")
            .f("datalong", "health", "num", "The least health; 0 = off.")
            .f("datalong2", "is a percent", "yesno", "\"health\" is a percent."),
        C::new(53, "Game event", "Starts or stops a game event.")
            .f("datalong", "event", "game_event", "The game event.")
            .f("datalong2", "start", "yesno", "On = start, off = stop.")
            .f("datalong3", "overwrite", "yesno", "Overrides its schedule."),
        C::new(54, "Set a server variable", "Sets one of the server's saved variables.").f("datalong", "index", "num", "Which.").f("datalong2", "value", "num", "The value."),
        C::new(55, "Change spell list", "Gives it one of four spell lists, by chance.").four("spell_list", "A creature_spells id; 0 = none."),
        C::new(56, "Remove guardians", "Removes its guardians of a creature.").f("datalong", "creature", "creature", "The guardian creature; 0 = all."),
        C::new(57, "Add a cooldown", "Puts a spell on cooldown.").f("datalong", "spell", "spell", "The spell.").f("datalong2", "for", "s", "Seconds."),
        C::new(58, "Clear a cooldown", "Ends a spell's cooldown.").f("datalong", "spell", "spell", "The spell; 0 = all."),
        C::new(59, "React", "Passive, defensive or aggressive.").f("datalong", "state", "choice:react", "How it reacts."),
        C::new(60, "Start waypoints", "Starts walking a waypoint path.")
            .f("datalong", "path from", "choice:waypoints", "Where the path is kept.")
            .f("datalong2", "from point", "num", "The point it starts at.")
            .f("datalong3", "after", "ms", "Milliseconds before it starts.")
            .f("datalong4", "repeats", "yesno", "Walks it again and again.")
            .f("dataint", "path of guid", "num", "Another spawn's path; 0 = its own.")
            .f("dataint2", "path of entry", "creature", "Another creature's path; 0 = its own."),
        C::new(61, "Start a map event", "Starts a scripted map event.")
            .f("datalong", "event", "num", "The event's number.")
            .f("datalong2", "time limit", "s", "Seconds before it fails; 0 = none.")
            .f("dataint", "won when", "condition", "Condition for success.")
            .f("dataint2", "then runs", "script", "Generic script on success.")
            .f("dataint3", "lost when", "condition", "Condition for failure.")
            .f("dataint4", "then runs", "script", "Generic script on failure."),
        C::new(62, "End a map event", "Ends a scripted map event.").f("datalong", "event", "num", "The event.").f("datalong2", "won", "yesno", "It ends in success."),
        C::new(63, "Add a map event target", "Adds the target to a map event.")
            .f("datalong", "event", "num", "The event.")
            .f("dataint", "won when", "condition", "Its condition for success.")
            .f("dataint2", "then runs", "script", "Generic script on success.")
            .f("dataint3", "lost when", "condition", "Its condition for failure.")
            .f("dataint4", "then runs", "script", "Generic script on failure.")
            .at(),
        C::new(64, "Remove a map event target", "Removes targets from a map event.")
            .f("datalong", "event", "num", "The event.")
            .f("datalong2", "condition", "condition", "Which targets (with the options that use it).")
            .f("datalong3", "remove", "choice:remove_target", "Which ones go.")
            .at(),
        C::new(65, "Set map event data", "Sets a number a map event keeps.")
            .f("datalong", "event", "num", "The event.")
            .f("datalong2", "index", "num", "Which number.")
            .f("datalong3", "value", "num", "The value.")
            .f("datalong4", "how", "choice:inst", "Set it, add to it, take from it."),
        C::new(66, "Send a map event", "Sends a script event to a map event's targets.")
            .f("datalong", "event", "num", "The event.")
            .f("datalong2", "data", "num", "What is sent.")
            .f("datalong3", "to", "choice:send_map", "Which targets."),
        C::new(67, "Default movement", "Changes its usual movement.")
            .f("datalong", "movement", "choice:motion", "The movement.")
            .f("datalong2", "always", "yesno", "Replaces it even if it moves otherwise now.")
            .f("datalong3", "value", "num", "Its meaning depends on the movement."),
        C::new(68, "Start a script on all near", "Runs a generic script on everything of a kind nearby.")
            .f("datalong", "script", "script", "The generic script.")
            .f("datalong2", "on", "choice:for_all", "Objects, units, creatures or players.")
            .f("datalong3", "of entry", "num", "Only things of this entry; 0 = any.")
            .f("datalong4", "within", "yd", "How far."),
        C::new(69, "Edit a map event", "Changes a map event's conditions and scripts.")
            .f("datalong", "event", "num", "The event.")
            .f("dataint", "won when", "condition", "Condition for success.")
            .f("dataint2", "then runs", "script", "Generic script on success.")
            .f("dataint3", "lost when", "condition", "Condition for failure.")
            .f("dataint4", "then runs", "script", "Generic script on failure."),
        C::new(70, "Fail a quest", "Fails a quest for the player.").f("datalong", "quest", "quest", "The quest."),
        C::new(71, "Respawn", "Brings the creature back.").f("datalong", "even if alive", "yesno", "Respawns it even when it's alive."),
        C::new(72, "Assist", "Helps the target in its fight.").at(),
        C::new(73, "Stop fighting", "Leaves combat where it stands."),
        C::new(74, "Add an aura", "Puts an aura on it.").f("datalong", "spell", "spell", "The aura's spell.").f("datalong2", "flags", "num", "Raw flags."),
        C::new(75, "Add threat", "Adds the target to its threat list.").at(),
        C::new(76, "Summon an object", "Places an object for a while.")
            .f("datalong", "object", "object", "The object.")
            .f("datalong2", "for", "s", "Seconds it stays.")
            .place("Where it appears."),
        C::new(77, "Fly", "Flies or walks.").f("datalong", "on", "yesno", "On or off."),
        C::new(78, "Join a group", "Joins the target's creature group (follows it in formation).")
            .f("datalong", "options", "num", "Group option flags (raw).")
            .f("x", "distance", "yd", "Its distance from the leader.")
            .f("o", "angle", "float", "Its angle from the leader.")
            .at(),
        C::new(79, "Leave its group", "Leaves its creature group."),
        C::new(80, "Object state", "Changes the object's state (open, closed…).").f("datalong", "state", "choice:go_state", "The state."),
        C::new(81, "Despawn an object", "Removes an object spawn for a while.")
            .f("datalong", "object", "object_guid", GUID_GO)
            .f("datalong2", "back after", "s", "Seconds until it respawns; 0 = its usual time."),
        C::new(82, "Load an object spawn", "Loads an object spawn that isn't loaded.").f("datalong", "object", "object_guid", "The object spawn's guid."),
        C::new(83, "Quest credit", "Completes the target's \"use object\" or event objective.").at(),
        C::new(84, "Gossip menu", "Changes which gossip menu it shows.").f("datalong", "menu", "gossip_menu", "The menu."),
        C::new(85, "Send a script event", "Sends an event to the target's AI (AI events \"A script sends an event\").")
            .f("datalong", "event", "num", "The event id.")
            .f("datalong2", "data", "num", "What is sent along.")
            .at(),
        C::new(86, "PvP", "Turns the player's PvP on or off.").f("datalong", "on", "yesno", "On or off."),
        C::new(87, "Reset a door or button", "Puts a door or button back as it was."),
        C::new(88, "Pet command", "Sets the pet's command state.").f("datalong", "state", "choice:command", "Stay, follow, attack, dismiss."),
        C::new(89, "Object animation", "Plays one of the object's animations.").f("datalong", "animation", "num", "The animation."),
        C::new(90, "Start a script on the group", "Starts one of four generic scripts on its group, by chance.").four("script", "A generic_scripts id; 0 = none."),
        C::new(91, "Load a creature spawn", "Loads a creature spawn that isn't loaded.")
            .f("datalong", "creature", "creature_guid", "The creature spawn's guid.")
            .f("datalong2", "with its group", "yesno", "Loads its group too."),
        C::new(92, "Start a script on the zone", "Runs a generic script on every player in a zone.")
            .f("datalong", "script", "script", "The generic script.")
            .f("datalong2", "zone", "area", "The zone (AreaTable.dbc).")
            .f("datalong3", "with pets", "yesno", "Their pets too."),
        C::new(93, "Follow escort", "Follows the target as an escort.").f("datalong", "follow", "yesno", "On or off.").at(),
    ]
}

/// One of a target's two values: its label and kind (empty: not used).
type TargetValue = (&'static str, &'static str);

/// Who a step acts on or with (`target_type`, VMaNGOS `ScriptTarget`): value, name, and its two
/// values.
pub const TARGETS: &[(u32, &str, TargetValue, TargetValue)] = &[
    (0, "The one given", ("", ""), ("", "")),
    (1, "Its current target", ("", ""), ("", "")),
    (2, "Second on its threat list", ("select flags", "num"), ("", "")),
    (3, "Last on its threat list", ("select flags", "num"), ("", "")),
    (4, "A random enemy", ("select flags", "num"), ("", "")),
    (5, "A random enemy, not the top", ("select flags", "num"), ("", "")),
    (6, "The nearest enemy", ("select flags", "num"), ("", "")),
    (7, "The farthest enemy", ("select flags", "num"), ("", "")),
    (8, "Its owner, or itself", ("", ""), ("", "")),
    (9, "Its owner", ("", ""), ("", "")),
    (10, "The nearest creature", ("creature", "creature"), ("within", "yd")),
    (11, "A creature spawn", ("guid", "creature_guid"), ("", "")),
    (12, "A creature from instance data", ("field", "num"), ("", "")),
    (13, "The nearest object", ("object", "object"), ("within", "yd")),
    (14, "An object spawn", ("guid", "object_guid"), ("", "")),
    (15, "An object from instance data", ("field", "num"), ("", "")),
    (16, "A random friend", ("within", "yd"), ("not the target", "yesno")),
    (17, "The most hurt friend", ("within", "yd"), ("under health", "pct")),
    (18, "The most hurt friend, not the target", ("within", "yd"), ("under health", "pct")),
    (19, "A friend without an aura", ("within", "yd"), ("aura", "spell")),
    (20, "A friend without an aura, not the target", ("within", "yd"), ("aura", "spell")),
    (21, "A crowd-controlled friend", ("within", "yd"), ("", "")),
    (22, "A map event's source", ("event", "num"), ("", "")),
    (23, "A map event's target", ("event", "num"), ("", "")),
    (24, "A map event's extra target", ("event", "num"), ("entry", "num")),
    (25, "The nearest player", ("within", "yd"), ("", "")),
    (26, "The nearest enemy player", ("within", "yd"), ("", "")),
    (27, "The nearest friendly player", ("within", "yd"), ("", "")),
    (28, "A random creature", ("creature", "creature"), ("within", "yd")),
    (29, "A random object", ("object", "object"), ("within", "yd")),
];

/// The step flags (`data_flags`, `eDataFlags`).
pub const DATA_FLAGS: &[(u32, &str)] = &[
    (0x01, "Swap source and target (before)"),
    (0x02, "Swap source and target (after)"),
    (0x04, "Target itself"),
    (0x08, "Stop the script if it fails"),
    (0x10, "Skip quietly if no one is found"),
];

/// The option lists values pick from (`choice:<name>` and `flags:<name>`).
fn options() -> Value {
    let list = |pairs: &[(u32, &str)]| Value::Array(pairs.iter().map(|(v, n)| json!([v, n])).collect());
    json!({
        "chat": list(broadcast::CHAT_TYPES),
        "talk": list(&std::iter::once((0, "As its text says")).chain(broadcast::CHAT_TYPES[1..].iter().copied()).collect::<Vec<_>>()),
        "move_coords": list(&[(0, "The place given"), (1, "Added to the target's"), (2, "A distance from the target (x)"), (3, "A random spot near the place (facing = how far)")]),
        "move_options": list(&[(0x1, "Find a path"), (0x2, "Walk"), (0x4, "Run"), (0x8, "Fly"), (0x10, "Cyclic"), (0x20, "Falling"), (0x40, "Force the end point"), (0x80, "Avoid steep slopes"), (0x100, "Straight line")]),
        "move_to": list(&[(0x1, "Forced"), (0x2, "Point movement")]),
        "modify_flags": list(&[(0, "Toggle"), (1, "Set"), (2, "Remove")]),
        "teleport": list(&[(0x1, "GM mode"), (0x2, "Stay on the transport"), (0x4, "Stay in combat"), (0x8, "Keep the pet"), (0x10, "As a spell"), (0x20, "Force a map change")]),
        "summon": list(&[(0x1, "Runs"), (0x2, "Active"), (0x4, "Unique"), (0x8, "Unique (summons only)"), (0x10, "No AI")]),
        "despawn": list(&[(0, "Never"), (1, "After the time, or when gone"), (2, "After the time, or when dead"), (3, "After the time"), (4, "After the time out of combat"), (5, "When dead"), (6, "The time after death"), (7, "When gone"), (8, "Only by script"), (9, "After the time (even in combat), or when gone"), (10, "After the time (even in combat), or when dead"), (11, "Dies after the time, gone when gone")]),
        "cast": list(&[(0x1, "Interrupts its cast"), (0x2, "Triggered (free, instant)"), (0x4, "Forced"), (0x8, "Main ranged spell"), (0x10, "Only if it can't reach"), (0x20, "Only without the aura"), (0x40, "Only in melee"), (0x80, "Only out of melee"), (0x100, "Only if the target casts")]),
        "sound": list(&[(0x1, "Only the target"), (0x2, "Fades with distance"), (0x4, "The whole zone")]),
        "motion": list(&[(0, "Stand still"), (1, "Wander"), (2, "Waypoints"), (3, "Cyclic"), (5, "Confused"), (6, "Chase"), (7, "Go home"), (8, "Flight"), (9, "To a point"), (10, "Flee"), (11, "Distracted"), (15, "Follow"), (17, "Patrol"), (18, "Charge"), (19, "Keep its distance")]),
        "temp_faction": list(&[(0x1, "Respawn"), (0x2, "Leaving combat"), (0x4, "Reaching home")]),
        "stand": list(&[(0, "Stand"), (1, "Sit"), (2, "Sit on a chair"), (3, "Sleep"), (4, "Sit on a low chair"), (5, "Sit on a medium chair"), (6, "Sit on a high chair"), (7, "Dead"), (8, "Kneel"), (9, "Custom (model's own)")]),
        "threat": list(&[(0, "The one given"), (1, "Its current target"), (2, "Second on its list"), (3, "Last on its list"), (4, "A random enemy"), (5, "A random enemy, not the top"), (6, "The nearest enemy"), (7, "The farthest enemy"), (8, "Every attacker")]),
        "terminate": list(&[(0, "It isn't found"), (1, "It's found")]),
        "home": list(&[(0, "The place given"), (1, "Where it stands"), (2, "Its spawn point")]),
        "turn": list(&[(0, "The target"), (1, "The facing given")]),
        "inst": list(&[(0, "Set"), (1, "Add"), (2, "Take away")]),
        "inst64": list(&[(0, "The value given"), (1, "The source's guid")]),
        "phase": list(&[(0, "Set"), (1, "Raise by"), (2, "Lower by")]),
        "sheath": list(&[(0, "Unarmed"), (1, "Melee"), (2, "Ranged")]),
        "react": list(&[(0, "Passive"), (1, "Defensive"), (2, "Aggressive")]),
        "waypoints": list(&[(0, "Its own (guid, then entry)"), (1, "creature_movement (guid)"), (2, "creature_movement_template (entry)"), (3, "creature_movement_special")]),
        "remove_target": list(&[(0, "The target"), (1, "One that fits the condition"), (2, "All that fit the condition"), (3, "All")]),
        "send_map": list(&[(0, "Its main targets"), (1, "Its extra targets"), (2, "All of them")]),
        "for_all": list(&[(0, "Objects"), (1, "Units"), (2, "Creatures"), (3, "Players")]),
        "go_state": list(&[(0, "Active (open)"), (1, "Ready (closed)"), (2, "Active, another way")]),
        "command": list(&[(0, "Stay"), (1, "Follow"), (2, "Attack"), (3, "Dismiss")]),
        "target": Value::Array(TARGETS.iter().map(|(v, n, _, _)| json!([v, n])).collect()),
    })
}

/// Everything the page needs to draw a step: `commands` `[id, name, help, target, [[column,
/// label, kind, help]]]`, `targets` `[id, name, [label, kind], [label, kind]]`, `flags`,
/// `options`.
pub fn catalog_json() -> Value {
    json!({
        "commands": commands().iter().map(|c| json!([
            c.id, c.name, c.help, c.target,
            c.fields.iter().map(|f| json!([f.column, f.label, f.kind, f.help])).collect::<Vec<_>>(),
            c.slots.as_ref().map(|x| json!({ "kind": x.kind, "help": x.help, "columns": SLOT_COLUMNS })),
        ])).collect::<Vec<_>>(),
        "targets": TARGETS.iter().map(|(v, n, a, b)| json!([v, n, [a.0, a.1], [b.0, b.1]])).collect::<Vec<_>>(),
        "flags": DATA_FLAGS.iter().map(|(v, n)| json!([v, n])).collect::<Vec<_>>(),
        "options": options(),
    })
}

/// The command values that name a condition: (command, column).
pub fn condition_values() -> Vec<(u32, &'static str)> {
    commands().iter().flat_map(|c| c.fields.iter().filter(|f| f.kind == "condition").map(move |f| (c.id, f.column))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every command once, each value a real column, every list it names there.
    #[test]
    fn commands_are_whole() {
        let all = commands();
        assert_eq!(all.len(), 94);
        for (i, c) in all.iter().enumerate() {
            assert_eq!(c.id as usize, i, "{}", c.name);
        }
        let columns = ["datalong", "datalong2", "datalong3", "datalong4", "dataint", "dataint2", "dataint3", "dataint4", "x", "y", "z", "o"];
        let lists = options();
        for c in &all {
            let mut seen = Vec::new();
            for f in &c.fields {
                assert!(columns.contains(&f.column), "{}: {}", c.name, f.column);
                assert!(!seen.contains(&f.column), "{}: {} twice", c.name, f.column);
                seen.push(f.column);
                if let Some(list) = f.kind.strip_prefix("choice:").or_else(|| f.kind.strip_prefix("flags:")) {
                    assert!(lists.get(list).is_some(), "{}: no list {list}", c.name);
                }
            }
            // A slot list's columns are its own.
            if c.slots.is_some() {
                for (id, chance) in SLOT_COLUMNS {
                    assert!(!seen.contains(&id) && !seen.contains(&chance), "{}: {id} or {chance} is a value too", c.name);
                }
            }
        }
        assert_eq!(TARGETS.len(), 30);
    }
}
