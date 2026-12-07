// What the keyboard asks of the page as it stands: is a typing box focused, is a menu or a
// popup up, which window is on top; and typing into a box as the keyboard would.

export type TypingBox = HTMLInputElement | HTMLTextAreaElement;

/** A box that is typed in (not a checkbox or a slider). */
export function typingBox(el: Element | null): el is TypingBox {
  return el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && el.type !== "checkbox" && el.type !== "range");
}

/** Put on every typing box: no autocorrect, spell check, capitals or suggestions (what's typed
 *  goes into a database as typed). */
export const PLAIN = { spellCheck: false, autoCorrect: "off", autoCapitalize: "off", autoComplete: "off" } as const;

/** A menu, a dropdown's list or an id box's search is open. */
export const popoverOpen = () => !!document.querySelector(".popover");

/** A prompt or a wizard is up. */
export const modalOpen = () => !!document.querySelector(".modal-layer");

/** The topmost window or popup. */
export function topLayer(): HTMLElement | undefined {
  const layers = document.querySelectorAll<HTMLElement>("[data-layer]");
  return layers[layers.length - 1];
}

/** Type `text` over the box's selection, as the keyboard would (the box's own undo and the
 *  editor both see it). */
export function typeInto(box: TypingBox, text: string) {
  box.focus();
  if (document.execCommand(text === "" ? "delete" : "insertText", false, text)) return;
  box.setRangeText(text, box.selectionStart ?? 0, box.selectionEnd ?? 0, "end");
  box.dispatchEvent(new Event("input", { bubbles: true }));
}
