// ✚ New text: the one-page wizard (its words and how they're said; the rest is set in the
// editor afterwards).

import { useState } from "react";
import type { WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { Choice, TextArea } from "../../kit/boxes";
import { FieldBlock, FieldRow } from "../../kit/layout";
import { State } from "./shared";

export function NewText(p: WizardProps & { st: State }) {
  const [words, setWords] = useState("");
  const [chat, setChat] = useState(0);
  const w = useWizard("text", p);
  return (
    <Wizard
      title="New text"
      noun="text"
      w={w}
      p={p}
      blocker={words.trim() === "" ? "Write its words" : null}
      after="Its language, sound, emotes and translations are set in the editor afterwards. A script's Say step or a gossip menu then picks it by its id."
      idHelp="Its id: the next free one, taken again when it's created."
      onCreate={() => w.create({ words, chat_type: chat })}
    >
      <FieldBlock name="Words" help="What is said or shown. $N = the player's name.">
        <TextArea value={words} onChange={setWords} />
      </FieldBlock>
      <FieldRow name="Said as" help="How it shows: said, yelled, an emote line, a whisper…">
        <Choice value={chat} options={p.st.chat} onChange={setChat} />
      </FieldRow>
    </Wizard>
  );
}
