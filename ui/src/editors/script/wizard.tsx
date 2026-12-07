// ✚ New script: a generic script (generic_scripts: one other scripts start, "Start a script")
// with its first step. Scripts run by something (an AI event, a quest, gossip…) are made in
// that thing's editor, in its script box.

import { useState } from "react";
import type { WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { Choice, TextBox } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { useCommands } from "../../lists/scripts/shared";

export function NewScript(p: WizardProps) {
  const cmds = useCommands();
  const [command, setCommand] = useState(1);
  const [comment, setComment] = useState("");
  const w = useWizard("script", p);
  return (
    <Wizard
      title="New script"
      noun="script"
      w={w}
      p={p}
      blocker={cmds ? null : "Reading what steps can do…"}
      after="Its values, and more steps, are set in the editor afterwards. Another script starts it with a “Start a script” step."
      idHelp="Its id among the generic scripts: the next free one, taken again when it's created."
      onCreate={() => w.create({ command, comment })}
    >
      <FieldRow name="First step" help="What it does first. A Say step's words are written in the editor afterwards.">
        <Choice value={command} options={(cmds?.commands ?? []).map((c) => ({ value: c.id, label: c.name, hover: c.help }))} onChange={setCommand} />
      </FieldRow>
      <FieldRow name="Note" help="What the script is for, kept on its first step (the server doesn't use it). The list shows it.">
        <TextBox value={comment} onChange={setComment} />
      </FieldRow>
    </Wizard>
  );
}
