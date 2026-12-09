// The page's keyboard. forge's key rules live here, so every window, box and list has them:
//
//   keyboard.ts    every key that goes down: the rules, tried in order (`startKeys`)
//   claims.ts      keys one thing at a time answers: Save, Undo first, a list's ↑ / ↓ and
//                  Delete, an editor's halves
//   esc.ts         Esc closes one thing at a time, topmost first (`useEsc`)
//   owner.ts       who gets the keyboard, the page or the world (`useKeys`, `useWorldModal`)
//   focusedBox.ts  the list box in focus (only it has picked rows)
//   menuLines.ts   menus and lists picked from with ↑ / ↓ and Enter
//   wrap.ts        ↑ / ↓ past a list's end go round to its other end (`lineAfter`)
//   page.ts        what the rules ask of the page (a typing box? a popup up?)

export * from "./claims";
export { useEsc } from "./esc";
export { focusedBox } from "./focusedBox";
export { startKeys } from "./keyboard";
export { useKeys, useWorldModal } from "./owner";
export { PLAIN } from "./page";
export { lineAfter } from "./wrap";
