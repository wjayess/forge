// A tooltip as the game draws one: its own frame (the border art from the client's files),
// its dark fill, its font and colours. What it says is the caller's: lines in, the game's
// look out.
//
//   <GameTip lines={[{ text: "Thunderfury", color: "#ff8000", title: true },
//                    { text: "Main Hand", right: "Sword" },
//                    { text: "Equip: …", color: TIP.green }]} foot={…} />
//
// Also here, for what sits beside or under a tooltip: `GameIcon` (one of the game's icons),
// `HelpedTip` (a tooltip with its ? left of it, under its icon) and `Coins` (an amount of money
// with the game's coins).

import { ReactNode, useEffect } from "react";
import { Help } from "./basics";
import { Signal, useSignal } from "./signal";

/** The colours the game writes tooltip lines in. */
export const TIP = { white: "#ffffff", green: "#00ff00", red: "#ff2020", gold: "#ffd200", gray: "#808080", cream: "#ffff97" };

/** One line: its text (`right`: a second cell at the right edge, a weapon's speed), white
 *  unless given a colour; `title` is the larger first line. An empty text is a blank line. */
export type TipLine = { text: string; color?: string; right?: string; title?: boolean };

/** One of the game's pictures (a path in its archives) from forge; undefined outside forge. */
const gameArt = (path: string, size?: number): string | undefined =>
  window.__forgeBase === undefined ? undefined : `${window.__forgeBase}/tex/${encodeURI(path)}${size ? `?s=${size}` : ""}`;

/** The tooltip's border as one picture CSS can stretch round a box. The game keeps it as
 *  eight 16 px pieces side by side (left, right, top and bottom edges, then the four
 *  corners; the top and bottom edges lying on their side); here they are laid out as a 3 × 3
 *  frame, once. */
class TipFrame {
  private static readonly ART = "Interface/Tooltips/UI-Tooltip-Border.blp";
  /** A piece's side, in the art's pixels. */
  static readonly PIECE = 16;
  readonly changed = new Signal();
  /** The frame as a CSS `url(…)`; undefined until made (or outside forge). */
  url: string | undefined;
  private asked = false;

  /** Make the frame, the first time anything needs it. */
  want() {
    const art = gameArt(TipFrame.ART);
    if (this.asked || art === undefined) return;
    this.asked = true;
    void this.make(art).then(
      (url) => {
        this.url = url;
        this.changed.tell();
      },
      () => {},
    );
  }

  private async make(art: string): Promise<string> {
    const P = TipFrame.PIECE;
    const pieces = await createImageBitmap(await (await fetch(art)).blob());
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 3 * P;
    const ctx = canvas.getContext("2d")!;
    /** Piece `k` at cell (`col`, `row`); `turned`: an edge kept on its side. */
    const put = (k: number, col: number, row: number, turned = false) => {
      if (turned) ctx.setTransform(0, 1, 1, 0, col * P, row * P);
      else ctx.setTransform(1, 0, 0, 1, col * P, row * P);
      ctx.drawImage(pieces, k * P, 0, P, P, 0, 0, P, P);
    };
    put(0, 0, 1);
    put(1, 2, 1);
    put(2, 1, 0, true);
    put(3, 1, 2, true);
    put(4, 0, 0);
    put(5, 2, 0);
    put(6, 0, 2);
    put(7, 2, 2);
    return `url(${canvas.toDataURL()})`;
  }
}

const frame = new TipFrame();

/** A tooltip in the game's look. `foot` is drawn under the lines (a price). */
export function GameTip({ lines, foot }: { lines: TipLine[]; foot?: ReactNode }) {
  useSignal(frame.changed);
  useEffect(() => frame.want(), []);
  return (
    <div className={frame.url ? "gametip" : "gametip plain"} style={frame.url ? ({ "--tip-frame": frame.url } as React.CSSProperties) : undefined}>
      {lines.map((l, i) => (
        <div key={i} className={l.title ? "tip-line title" : "tip-line"} style={{ color: l.color ?? TIP.white }}>
          <span>{l.text || " "}</span>
          {l.right !== undefined && <span className="tip-right">{l.right}</span>}
        </div>
      ))}
      {foot !== undefined && <div className="tip-line">{foot}</div>}
    </div>
  );
}

/** One of the game's icons (`Interface\Icons\<name>`), framed; a dark square outside forge or
 *  with no name. */
export function GameIcon({ name, size = 44 }: { name: string | undefined; size?: number }) {
  const src = name ? gameArt(`Interface/Icons/${name}.blp`, 64) : undefined;
  return <span className="gameicon" style={{ width: size, height: size, backgroundImage: src ? `url("${src}")` : undefined }} />;
}

/** A tooltip (`children`) with, left of it, the ? saying what it shows, under its `icon`
 *  when it has one (a `GameIcon`). */
export function HelpedTip(p: { help: string; icon?: ReactNode; children: ReactNode }) {
  return (
    <div className="helptip">
      <div className="helptip-side">
        {p.icon}
        <Help text={p.help} />
      </div>
      {p.children}
    </div>
  );
}

/** The game's coins: one strip of pictures, a quarter each (gold, silver, copper, in that
 *  order; the last quarter is empty). */
const COIN_ART = "Interface/MoneyFrame/UI-MoneyIcons.blp";
const COINS: [name: string, letter: string, copper: number][] = [
  ["gold", "g", 10000],
  ["silver", "s", 100],
  ["copper", "c", 1],
];

/** Money as the game shows it: each amount with its coin (a coloured letter outside forge). */
export function Coins({ copper }: { copper: number }) {
  const art = gameArt(COIN_ART);
  const parts = COINS.map(([name, letter, worth], k) => ({ name, letter, k, n: Math.floor(copper / worth) % (k === 0 ? Infinity : 100) }));
  const shown = parts.filter((p) => p.n > 0 || (p.k === 2 && copper < 100));
  return (
    <span className="coins">
      {shown.map((p) => (
        <span key={p.name} className="row">
          {p.n}
          {art ? (
            // Its quarter of the strip: the strip is four coins wide, so three steps span it.
            <span className="coin-art" style={{ backgroundImage: `url("${art}")`, backgroundPosition: `${(p.k * 100) / 3}% 0` }} />
          ) : (
            <span className={`coin ${p.name}`}>{p.letter}</span>
          )}
        </span>
      ))}
    </span>
  );
}
