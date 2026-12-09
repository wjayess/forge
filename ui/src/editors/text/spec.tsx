// The Texts editor as data (editor/spec.ts says what each part means): a broadcast text's
// words, how and in what language it is said, its sound and emotes, its translations, and who
// shows it.

import { fromWire, int, setInt, text } from "../../data/record";
import { UserLines } from "../../editor/links";
import { Slots, SlotsBox } from "../../editor/slots";
import type { EditorSpec, Loaded } from "../../editor/spec";
import { Translations } from "../../editor/translations";
import { Choice, NumberBox } from "../../kit/boxes";
import { C, Extra, LANGUAGES, LOCALES, row, rowCtx, State, TEXTS } from "./shared";
import { NewText } from "./wizard";

const EMOTES: Slots = {
  title: "Emotes",
  help: "What the speaker plays with the words. A gossip greeting plays all three, each its After later; a script's Say step plays only the first, at once.",
  n: 3,
  cols: ["emote_id", "emote_delay"],
  used: 1,
  full: "At most 3 emotes",
  columns: [
    { heading: "Emote", help: "The emote played.", fill: true },
    { heading: "After (ms)", help: "Milliseconds after the one before (the first: after the words show). Only a gossip greeting waits." },
  ],
};

function Emotes({ c, st }: { c: C; st: State }) {
  const rc = rowCtx(c);
  if (!rc) return null;
  const r = rc.row;
  return (
    <SlotsBox
      s={EMOTES}
      c={rc}
      // + starts at Talk, the usual one.
      fill={(x, k) => setInt(x, `emote_id${k}`, 1)}
      cells={(k) => [
        <Choice key="e" value={int(r, `emote_id${k}`)} options={st.emotes} onChange={(v) => rc.setRow((x) => setInt(x, `emote_id${k}`, v))} />,
        <NumberBox key="d" value={int(r, `emote_delay${k}`)} min={0} max={16777215} onChange={(v) => rc.setRow((x) => setInt(x, `emote_delay${k}`, v))} />,
      ]}
    />
  );
}

/** Its words on one line ("" = none). */
const wordsOf = (c: C) => {
  const r = row(c);
  return (r ? text(r, "male_text") || text(r, "female_text") : "").replace(/\s+/g, " ").trim();
};
/** What the history calls it: its words, cut past 40 letters. */
const words = (c: C) => {
  const w = wordsOf(c);
  return !w ? "(no words)" : w.length > 40 ? `${w.slice(0, 40)}…` : w;
};

export function spec(st: State): Omit<EditorSpec<Extra>, "key"> {
  return {
    title: "Text editor",
    noun: "text",
    plural: "texts",
    canDelete: true,
    wizard: (p) => <NewText {...p} st={st} />,
    newHover: "Make a text: words a creature can say, or a gossip menu show",

    parse: (raw): Loaded<Extra> => ({ ...raw, record: fromWire(raw.record) }),
    name: (c) => wordsOf(c) || "(no words)",
    summary: (c) => {
      const r = row(c);
      const said = st.chat.find((o) => o.value === int(r ?? {}, "chat_type"))?.label ?? "Say";
      const n = c.loaded.users.length;
      return [
        { text: said, tab: "General" },
        { text: n === 0 ? "Nothing shows it" : n === 1 ? "Used in 1 place" : `Used in ${n} places`, tab: "Used by" },
      ];
    },
    blocker: (c) => (wordsOf(c) ? null : "It needs its words (General)"),
    label: (c) => `Edit text ${words(c)} (${c.loaded.id})`,

    tabs: [
      {
        name: "General",
        sections: [
          {
            title: "Words",
            row: (c) => c.rowOf(TEXTS),
            fields: [
              { kind: "area", col: "male_text", label: "Words", help: "What is said or shown. $N = the player's name, $C their class, $R their race, $B a new line." },
              { kind: "area", col: "female_text", label: "For female players", help: "The words when the player is female (\"$Ghis:her;\" in the words does the same for one word). Empty = the words above." },
              { kind: "choice", col: "chat_type", label: "Said as", help: "How it shows: said, yelled (heard further), an emote line, a boss emote across the screen, a whisper to the target… A script's Say step can say it another way.", options: () => st.chat },
              { kind: "choice", col: "language_id", label: "Language", help: "The language it's said in. A player who doesn't speak it sees it garbled; Universal is understood by everyone.", options: LANGUAGES },
              { kind: "id", col: "sound_id", lookup: st.sounds, label: "Sound", help: "A sound played with it (SoundEntries.dbc): a voiced line. 0 = none." },
            ],
            after: (c) => <Emotes c={c} st={st} />,
            find: ["Emotes"],
          },
          {
            title: "Translations",
            help: "Its words in the other clients' languages. Empty = the English ones.",
            before: (c) => (
              <Translations
                c={c}
                table={LOCALES}
                fields={[
                  ["male_text", "Words", "Its words in the picked language. Empty = the English words.", true],
                  ["female_text", "For female players", "Its words for female players in the picked language. Empty = the words above.", true],
                ]}
              />
            ),
            find: ["Translations"],
          },
        ],
      },
      {
        name: "Used by",
        sections: [
          {
            title: "Used by",
            help: "Everything that says or shows this text: scripts' Say steps, gossip greetings and gossip options (named by the creatures and objects showing that gossip). ✏ opens it in its editor. A change here changes it for all of them.",
            before: (c) => <UserLines users={c.loaded.users} c={c} empty="Nothing says or shows it." />,
            find: ["Used by"],
          },
        ],
      },
      {
        name: "Advanced",
        advanced: [
          { table: TEXTS, title: "broadcast_text", fixed: ["entry"] },
          { table: LOCALES, title: "locales_broadcast_text", fixed: ["entry"] },
        ],
      },
    ],
  };
}
