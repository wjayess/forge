// The game's own font (the one over units' heads): record names, headings and tabs are set in
// it (`--game-font` in kit.css). forge hands it out from the client's files
// (`<forge>/font/name`, src/web/font.rs). Outside forge, where the client has none, or for a
// letter it lacks, the next face `--game-font` names shows instead.

/** The name `--game-font` knows the game's font by. */
const FAMILY = "forge-game";

/** Ask forge for the game's font, once, as the page starts. */
export function loadGameFont(): void {
  const base = window.__forgeBase;
  if (!base) return;
  const face = new FontFace(FAMILY, `url(${base}/font/name)`);
  face.load().then(
    (loaded) => document.fonts.add(loaded),
    () => undefined,
  );
}
