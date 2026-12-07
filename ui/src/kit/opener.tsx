// Every id opens what it names. A Lookup made with a Target (which window edits the things it
// names) gives each IdBox using it a ✏ after the name and a "✚ New …" line in its search, so
// no field wires its own:
//
//   new Lookup(pairs, TARGETS.item)          (data/targets.ts)
//
// Where ✏ goes is the Opener's: by default the window is opened (the open one asks about its
// unsaved changes first); an editor routes its own kind to its ⏴ Back trail instead, and a
// wizard turns ✏ off (leaving would lose what it asked).

import { createContext, useContext } from "react";
import { openWindow } from "./windows";

/** The window that edits the things a Lookup names. */
export type Target = {
  /** Its window, as `openWindow` knows it ("items"). */
  window: string;
  /** One of them, in words ("item"): "Open it in the item editor", "✚ New item…". */
  thing: string;
  /** What the window is opened with for id `id` (default `{ id }`): a faction template opens
   *  its faction, with the template picked. */
  props?(id: number): object;
};

/** How a ✏ or a "✚ New …" opens a window; null = they aren't offered here. */
export type Opener = ((window: string, props: object) => void) | null;

const OpenerContext = createContext<Opener>((window, props) => void openWindow(window, props));

export const ProvideOpener = OpenerContext.Provider;

export const useOpener = () => useContext(OpenerContext);

/** What ✏ on id `id` opens (`extra` on top: where it was opened from). */
export function openProps(target: Target, id: number, extra: object = {}): object {
  return { ...(target.props ? target.props(id) : { id }), ...extra };
}
