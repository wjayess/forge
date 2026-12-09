// The minimap (M, or Windows › Minimap): the map from above, north up, in a panel at the top
// right. Drag pans, the wheel zooms, a click goes there (forge lands the camera on the
// ground). It doesn't stop the world: you can fly with it open (so the world keeps the
// keyboard, and M and Esc reach it through forge: `minimap.toggle`). The map dropdown only
// changes what is shown; a map without tiles (a single building) lists its entrances.
//
// The pictures are the game's own (`textures\Minimap\`, 256 px per map tile), served by
// forge. Under everything lies the map's overview: one small picture of the whole map that
// forge stitched ahead of time, so the map is there the moment the panel opens and at any
// zoom. Sharp tiles are asked for over it only once zoomed in. The panel stays in the page
// while closed (hidden), so what it has loaded is still there when it opens again.

import { useEffect, useMemo, useRef, useState } from "react";
import { call, on, send, useTopic } from "../bridge";
import { Surface } from "../kit/basics";
import { Choice } from "../kit/boxes";
import { notify } from "../kit/toasts";

/** Yards per map tile; the grid is 64 × 64 tiles around the map's middle. */
const TILE = 533.3333;
const HALF = 32 * TILE;
/** Pixels per yard: when opened, and the limits of the wheel. */
const OPEN_SCALE = 0.36;
const MIN_SCALE = 0.015;
const MAX_SCALE = 4;
/** A press that moved less than this is a click, not a drag. */
const CLICK_PX = 4;

type Here = { map: number; x: number; y: number; facing: number };
type Tiles = {
  tiles: [number, number, string][];
  /** The tiles the overview covers: x0, y0, x1, y1 (the last two past the end). */
  box: [number, number, number, number] | null;
  entrances: [string, string, number, number, number][];
  connected: boolean;
};
/** The middle of the view in map yards from the grid's top left (u east, v south), and its scale. */
type View = { u: number; v: number; scale: number };

const uv = (x: number, y: number) => ({ u: HALF - y, v: HALF - x });

/** The overview has 32 px a tile: up to here it is sharp enough by itself. */
const OVERVIEW_ENOUGH = 44;
/** The size a tile is asked for at (two sizes only: each change of size loads them all again). */
const tileSize = (px: number) => (px <= 150 ? 128 : 256);
/** After the panel opens it follows the camera for this long (ms): forge's word on where
 *  the camera is now arrives a moment after. */
const SETTLE_MS = 500;

function Panel({ open, close }: { open: boolean; close: () => void }) {
  const here = useTopic<Here>("minimap");
  const [maps, setMaps] = useState<[number, string][]>([]);
  const [map, setMap] = useState<number | null>(null);
  const [data, setData] = useState<Tiles | null>(null);
  const [view, setView] = useState<View | null>(null);
  const [size, setSize] = useState({ w: 420, h: 420 });
  const box = useRef<HTMLDivElement>(null);
  const press = useRef<{ x: number; y: number; view: View; moved: boolean } | null>(null);

  const opened = useRef(0);

  // forge says where the camera is only while the minimap is open.
  useEffect(() => {
    if (!open) return;
    opened.current = performance.now();
    send({ t: "minimap.watch", on: true });
    return () => send({ t: "minimap.watch", on: false });
  }, [open]);
  useEffect(() => void call<[number, string][]>("minimap.maps").then(setMaps, () => {}), []);
  // Opened again: it shows where the camera is now, at the zoom it was left at.
  useEffect(() => {
    if (!open || !here || here.map !== map || performance.now() - opened.current > SETTLE_MS) return;
    setView((v) => v && { ...uv(here.x, here.y), scale: v.scale });
  }, [open, here]); // eslint-disable-line react-hooks/exhaustive-deps
  // It shows the camera's map: each time it opens, and again whenever the camera changes maps.
  const hereMap = here?.map;
  useEffect(() => {
    if (open && hereMap !== undefined) setMap(hereMap);
  }, [open, hereMap]);
  useEffect(() => {
    if (map === null) return;
    let live = true;
    setData(null);
    void call<Tiles>("minimap.tiles", { map }).then((d) => live && setData(d), (e) => notify((e as Error).message));
    return () => {
      live = false;
    };
  }, [map]);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    // Hidden it has no size: the last one stands, and so does everything it shows.
    const measure = () => el.clientWidth > 0 && setSize({ w: el.clientWidth, h: el.clientHeight });
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => watch.disconnect();
  }, []);

  /** Where a map with these tiles is best looked at: around the camera when it is on it,
   *  else the whole of it. */
  const centre = () => {
    if (!data || map === null) return;
    if (here && here.map === map) return setView({ ...uv(here.x, here.y), scale: OPEN_SCALE });
    if (!data.box) return setView({ u: HALF, v: HALF, scale: OPEN_SCALE });
    const [x0, y0, x1, y1] = data.box;
    const scale = Math.min(size.w / ((x1 - x0) * TILE), size.h / ((y1 - y0) * TILE));
    setView({ u: ((x0 + x1) / 2) * TILE, v: ((y0 + y1) / 2) * TILE, scale: Math.max(MIN_SCALE, Math.min(MAX_SCALE, scale)) });
  };
  // A map just shown starts centred.
  useEffect(centre, [data]); // eslint-disable-line react-hooks/exhaustive-deps

  /** The whole map in one picture, under the tiles. */
  const overview = useMemo(() => {
    if (!data?.box || !view || map === null) return null;
    const [x0, y0, x1, y1] = data.box;
    return {
      src: `${window.__forgeBase}/minimap/${map}`,
      left: Math.round((x0 * TILE - view.u) * view.scale + size.w / 2),
      top: Math.round((y0 * TILE - view.v) * view.scale + size.h / 2),
      width: Math.ceil((x1 - x0) * TILE * view.scale),
      height: Math.ceil((y1 - y0) * TILE * view.scale),
    };
  }, [data, view, size, map]);

  const shown = useMemo(() => {
    if (!data || !view) return [];
    const px = TILE * view.scale;
    if (px <= OVERVIEW_ENOUGH) return [];
    const [u0, v0] = [view.u - size.w / 2 / view.scale, view.v - size.h / 2 / view.scale];
    const [u1, v1] = [view.u + size.w / 2 / view.scale, view.v + size.h / 2 / view.scale];
    const s = tileSize(px);
    return data.tiles
      .filter(([x, y]) => (x + 1) * TILE > u0 && x * TILE < u1 && (y + 1) * TILE > v0 && y * TILE < v1)
      .map(([x, y, file]) => ({
        key: `${x},${y},${s}`,
        src: `${window.__forgeBase}/tex/${encodeURI(`textures/Minimap/${file}`)}?s=${s}`,
        left: Math.round((x * TILE - u0) * view.scale),
        top: Math.round((y * TILE - v0) * view.scale),
        // One pixel over, so no seam shows between two tiles.
        side: Math.ceil(px) + 1,
      }));
  }, [data, view, size]);

  const at = (e: { clientX: number; clientY: number }, v: View) => {
    const r = box.current!.getBoundingClientRect();
    return { u: v.u + (e.clientX - r.left - r.width / 2) / v.scale, v: v.v + (e.clientY - r.top - r.height / 2) / v.scale };
  };
  // The camera's marker, on its own map and only over a map there is a picture of.
  const mapped = !!data && data.tiles.length > 0;
  const arrow = here && view && mapped && here.map === map && { ...uv(here.x, here.y), facing: here.facing };

  return (
    <Surface className="minimap" fill="window-fill" hit={open} style={open ? undefined : { display: "none" }}>
      <div className="row">
        <Choice value={map ?? 0} options={maps.map(([id, name]) => ({ value: id, label: name }))} onChange={setMap} />
        <span className="grow" />
        <button className="small" title="Show where the camera is (or the whole map, when it is on another)" onClick={centre}>
          Centre
        </button>
        <button className="icon" title="Close (M or Esc)" onClick={close}>
          ✖
        </button>
      </div>
      <div
        className="minimap-view"
        ref={box}
        onWheel={(e) => {
          if (!view) return;
          // The spot under the cursor stays under it.
          const p = at(e, view);
          const scale = Math.max(MIN_SCALE, Math.min(MAX_SCALE, view.scale * Math.exp(-e.deltaY * 0.0015)));
          const r = box.current!.getBoundingClientRect();
          setView({ u: p.u - (e.clientX - r.left - r.width / 2) / scale, v: p.v - (e.clientY - r.top - r.height / 2) / scale, scale });
        }}
        onPointerDown={(e) => {
          if (e.button !== 0 || !view) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          press.current = { x: e.clientX, y: e.clientY, view, moved: false };
        }}
        onPointerMove={(e) => {
          const p = press.current;
          if (!p) return;
          const [dx, dy] = [e.clientX - p.x, e.clientY - p.y];
          if (!p.moved && Math.hypot(dx, dy) < CLICK_PX) return;
          p.moved = true;
          setView({ ...p.view, u: p.view.u - dx / p.view.scale, v: p.view.v - dy / p.view.scale });
        }}
        onPointerUp={(e) => {
          const p = press.current;
          press.current = null;
          if (!p || p.moved || map === null || !view) return;
          // A click: go there (forge finds the ground under it).
          const to = at(e, view);
          void call("minimap.go", { map, x: HALF - to.v, y: HALF - to.u }).catch((err) => notify((err as Error).message));
        }}
      >
        {overview && <img key={overview.src} src={overview.src} draggable={false} style={{ left: overview.left, top: overview.top, width: overview.width, height: overview.height }} />}
        {shown.map((t) => (
          <img key={t.key} src={t.src} draggable={false} style={{ left: t.left, top: t.top, width: t.side, height: t.side }} />
        ))}
        {arrow && view && (
          <div
            className="minimap-arrow"
            style={{
              left: size.w / 2 + (arrow.u - view.u) * view.scale,
              top: size.h / 2 + (arrow.v - view.v) * view.scale,
              // The arrow points up (north) at facing 0 and turns left as the facing grows.
              transform: `translate(-50%, -50%) rotate(${-arrow.facing}rad)`,
            }}
          />
        )}
        {data && data.tiles.length === 0 && (
          <div className="minimap-empty">
            <span className="weak">{data.connected || data.entrances.length > 0 ? "This map has no minimap." : "This map has no minimap (its entrances need the database)."}</span>
            {data.entrances.map(([label, hover, x, y, z]) => (
              <button key={label + hover} title={hover} onClick={() => map !== null && void call("minimap.jump", { map, pos: [x, y, z] }).catch((err) => notify((err as Error).message))}>
                🎯 {label}
              </button>
            ))}
          </div>
        )}
      </div>
    </Surface>
  );
}

/** Always mounted: M (forge says so) and Windows › Minimap open and close the panel, which
 *  is made the first time it opens and only hidden after. */
export function Minimap() {
  const [open, setOpen] = useState(false);
  const [made, setMade] = useState(false);
  useEffect(() => {
    if (open) setMade(true);
  }, [open]);
  useEffect(() => {
    const toggle = () => setOpen((o) => !o);
    const off = on("minimap.toggle", toggle);
    window.addEventListener("forge-minimap", toggle);
    return () => {
      off();
      window.removeEventListener("forge-minimap", toggle);
    };
  }, []);
  return open || made ? <Panel open={open} close={() => setOpen(false)} /> : null;
}
