// Every window forge has. An editor registers itself when its file is loaded (`defineEditor`),
// and so do forge's own windows (`shell/`: `defineWindow`), so a new one is added here with
// one line; `openWindow("displays")` then opens it from
// anywhere.

import "../editors/creature";
import "../editors/display";
import "../editors/faction";
import "../editors/gameobject";
import "../editors/item";
import "../editors/itemset";
import "../editors/suffix";
import "../editors/enchant";
import "../editors/spell";
import "../editors/quest";
import "../editors/script";
import "../editors/condition";
import "../shell/addspawn";
import "../shell/changes";
import "../shell/find";
import "../shell/settings";

import { on } from "../bridge";
import { notify } from "../kit/toasts";
import { openWindow } from "../kit/windows";

// forge opens one too (a world key such as N, a failed connection): `{t:"open", window,
// props}`.
on("open", (m) => void openWindow(m.window, m.props ?? {}));
// forge's messages for the user ("Undid #12 …", a failed save).
on("toast", (m) => notify(String(m.text)));
