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
      { does: "Put it back", keys: "Esc or right-click", note: "While moving, turning or placing" },
    ],
  },
  {
    group: "Going places",
    keys: [
      { does: "Minimap", keys: "M", note: "Click the map to go there" },
      { does: "Find spawn", keys: "Ctrl/⌘+F" },
    ],
  },
  {
    group: "Changes",
    keys: [
      { does: "Undo", keys: "Ctrl/⌘+Z", note: "In an editor with unsaved changes, the first press reverts them" },
      { does: "Redo", keys: "Ctrl/⌘+Shift+Z" },
    ],
  },
  {
    group: "Windows",
    keys: [
      { does: "Close what's on top", keys: "Esc" },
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
