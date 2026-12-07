// The loading screen, as the game's: the map's own loading art at 4:3 with the 1.12 bar, on
// black, over everything; it takes every click and key while it is up (startup, a map change,
// a far jump). forge says when and how far along (topic "loading") and serves the art.

import { useTopic } from "../bridge";
import { useKeys } from "../kit/keyboard";

type Loading = { active: boolean; art?: string | null; fraction?: number };

const tex = (path: string) => `${window.__forgeBase}/tex/${encodeURI(path)}`;
const BORDER = "Interface/Glues/LoadingBar/Loading-BarBorder.blp";
const FILL = "Interface/Glues/LoadingBar/Loading-BarFill.blp";

function Screen({ art, fraction }: { art: string | null; fraction: number }) {
  useKeys();
  const inForge = !!window.__forgeBase;
  return (
    <div className="loading" data-hit="">
      <div className="loading-art">
        {art && inForge && <img className="loading-picture" src={tex(art)} draggable={false} />}
        <div className="loading-fill" style={{ width: `${52.5 * fraction}%` }}>
          {inForge && <img src={tex(FILL)} draggable={false} />}
        </div>
        {inForge && <img className="loading-border" src={tex(BORDER)} draggable={false} />}
      </div>
    </div>
  );
}

export function LoadingScreen() {
  const l = useTopic<Loading>("loading");
  if (!l?.active) return null;
  return <Screen art={l.art ?? null} fraction={Math.max(0, Math.min(1, l.fraction ?? 0))} />;
}
