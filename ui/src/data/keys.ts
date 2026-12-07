// Every key and mouse action forge listens for, in one list: Settings › Keybinds shows it
// (Help › Controls opens it there). The keys themselves are forge's (Rust) and the kit's; a
// key added there gets its line here.

export type Keybind = { does: string; keys: string; note?: string };

export const KEYBINDS: { group: string; keys: Keybind[] }[] = [
  {
    group: "Camera",
    keys: [
      { does: "Look around", keys: "Hold the right mouse button" },
      { does: "Fly", keys: "W A S D" },
      { does: "Up · Down", keys: "E or Space · Q or C" },
      { does: "Faster · Slower", keys: "Hold Shift · Hold Alt", note: "5 times as fast, or a fifth" },
      { does: "Flying speed", keys: "Mouse wheel" },
      { does: "Frame the selection", keys: "F" },
    ],
  },
  {
    group: "Selecting",
    keys: [
      { does: "Select a spawn", keys: "Click it" },
      { does: "Select the spawn nearest the middle", keys: "Tab", note: "Again for the next one" },
      { does: "Clear the selection", keys: "Esc, or click on nothing" },
    ],
  },
  {
    group: "Spawns",
    keys: [
      { does: "Move the selected spawn", keys: "G", note: "It follows the cursor; click or Enter drops it" },
      { does: "Turn it", keys: "R", note: "It faces the cursor; click or Enter applies" },
      { does: "Snap it to the ground", keys: "B", note: "While moving or placing too" },
      { does: "Add a spawn", keys: "N", note: "Click adds it; Shift+click adds and keeps placing" },
      { does: "Delete the selected spawn", keys: "Del or Backspace" },
      { does: "Height over the ground", keys: "Hold Alt, move the mouse", note: "While moving or placing" },
      { does: "Turn in 15° steps", keys: "Hold Shift", note: "While turning" },
      { does: "Cancel", keys: "Esc or right-click", note: "While moving, turning or placing" },
    ],
  },
  {
    group: "Going places",
    keys: [
      { does: "Minimap", keys: "M", note: "Click the map to go there" },
      { does: "Find spawn", keys: "Ctrl/⌘+F", note: "With no window open" },
    ],
  },
  {
    group: "Changes",
    keys: [
      { does: "Save the open editor", keys: "Ctrl/⌘+S", note: "Only while its Save can be clicked" },
      { does: "Go between an editor's list and its contents", keys: "← / →", note: "Outside a typing box; the open record is dull while the contents have the focus" },
      { does: "Open the record above / below in an editor's list", keys: "↑ / ↓", note: "While the list has the focus; held, it runs down the list and opens the record when the key comes up" },
      { does: "Go to the search", keys: "Ctrl/⌘+F", note: "In an editor: the half in focus (the list's search, or Find a field); in another window, its search" },
      { does: "Next / previous box or dropdown in the open tab", keys: "Tab / Shift+Tab", note: "While an editor's contents have the focus; wraps; through every field of a list on the way" },
      { does: "Open a dropdown or id box reached with Tab", keys: "Enter or Space" },
      { does: "Next / previous option of a dropdown", keys: "↓ / ↑", note: "With the focus on it and its list closed" },
      { does: "Close a dropdown's or id box's list and go to the next / previous field", keys: "Tab / Shift+Tab", note: "While its list is open" },
      { does: "Pick the row above / below in a list", keys: "↑ / ↓", note: "Only the list in focus (clicked or typed in); from a box in it, the box is left first · Shift: every row from where it started · Ctrl/⌘: add it to the picked rows" },
      { does: "Remove the picked rows of the list in focus", keys: "Delete / ⌫", note: "Not while typing in a box" },
      { does: "Delete the open record", keys: "Delete / ⌫", note: "While an editor's list has the focus: as its 🗑 Delete (asks first)" },
      { does: "From a search to its first line", keys: "Enter", note: "Lights the first line (the editor's list opens its first record; Find a field goes to the field and gives it the focus)" },
      { does: "From a search into its list", keys: "↓ / ↑", note: "From the current choice when it shows (the line after or before it), else the first or last line; then ↑ / ↓ move, typing goes back to the search" },
      { does: "Take the lit line of a dropdown, id box or list", keys: "Enter or Space" },
      { does: "Changes window: go through things and changes", keys: "↑ / ↓", note: "Through the changes of the unfolded things too" },
      { does: "Changes window: unfold · fold", keys: "→ · ←", note: "← on a change goes up to its thing" },
      { does: "Changes window: Restore the lit row", keys: "Delete / ⌫", note: "Asks first" },
      { does: "Undo", keys: "Ctrl/⌘+Z", note: "In an editor with unsaved changes, the first press reverts them" },
      { does: "Redo", keys: "Ctrl/⌘+Shift+Z" },
    ],
  },
  {
    group: "Windows",
    keys: [
      { does: "Close what's on top", keys: "Esc", note: "In a popup: its Cancel" },
      { does: "Submit a popup (its white or red button)", keys: "Enter", note: "Not from a typing box: the first Enter leaves the box" },
      { does: "Next · previous box", keys: "Tab · Shift+Tab" },
      { does: "Pick several rows of a list box", keys: "Shift+click · Ctrl/⌘+click" },
    ],
  },
  {
    group: "Model preview",
    keys: [
      { does: "Turn and tilt", keys: "Drag with the left button" },
      { does: "Slide the view", keys: "Drag with the right button" },
      { does: "Zoom", keys: "Mouse wheel" },
    ],
  },
];
