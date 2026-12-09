// The live 3D preview. forge draws the model and hands the page each picture; the page paints
// it on a canvas, so the view is part of the page like any picture: it scrolls with the
// editor and sits under prompts and dropdowns. The page passes on the mouse: left-drag turns
// and tilts, right-drag slides the view, the wheel zooms. What it shows is up to the open
// editor (it sends forge the edited record).
//
//   <Preview help="…" size={260} under={…} />
//
// is all an editor writes, wherever it wants one: `spec.preview = {help, size}` puts it in a
// column beside the tabs (displays), `{help, inline}` leaves it to a section's `aside` (the
// creature's General tab, with ⏴ Display 1 of 2 ⏵ under it).

import { ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { send, useTopic } from "../bridge";
import { Help } from "./basics";
import { Modal } from "./windows";

type PreviewState = { status: "ready" | "loading" | "none" | "off"; spin: boolean; moved: boolean };

/** The views on the page, the last one on top (the enlarged one over the editor's). forge
 *  draws one picture, for the top one; the others keep the last they painted. */
const views: object[] = [];
/** What forge was last told about the top view. */
let told = "";

/** Tell forge which view it draws for, and how big (`px` = real pixels, `side` = the page's). */
function tell(view: object | null, side: number) {
  const px = Math.round(side * window.devicePixelRatio);
  const now = view ? `${views.indexOf(view)}:${px}:${side}` : "";
  if (now === told) return;
  told = now;
  send({ t: "preview.view", px: view ? px : 0, side });
}

const nextFrame = () => new Promise<void>((done) => requestAnimationFrame(() => done()));
const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

/** Paint forge's pictures on `canvas` for as long as `live()` says: the newest one each
 *  frame, asked for only once the last is painted (a slow page gets fewer, never a queue).
 *  A picture is 16 bytes (width, height, its number; little-endian u32s) and then RGBA. */
async function paint(canvas: HTMLCanvasElement, side: () => number, live: () => "top" | "under" | "gone", painted: () => void) {
  const base = window.__forgeBase;
  const ctx = canvas.getContext("2d", { alpha: false });
  let seq = 0;
  for (;;) {
    await nextFrame();
    const state = live();
    if (state === "gone") return;
    if (state === "under" || !ctx) continue;
    const view = views[views.length - 1];
    tell(view, side());
    // Outside forge (the stand-in page) there is nobody to draw.
    if (base === undefined) continue;
    try {
      const res = await fetch(`${base}/preview?after=${seq}`, { cache: "no-store" });
      if (res.status !== 200) continue;
      const buf = await res.arrayBuffer();
      const head = new DataView(buf);
      const [w, h] = [head.getUint32(0, true), head.getUint32(4, true)];
      if (!w || !h || buf.byteLength < 16 + w * h * 4) continue;
      seq = head.getUint32(8, true);
      if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
      ctx.putImageData(new ImageData(new Uint8ClampedArray(buf, 16, w * h * 4), w, h), 0, 0);
      painted();
    } catch {
      // forge is busy or going away: try again shortly.
      await wait(250);
    }
  }
}

/** The square the model shows in. */
export function ModelView({ size }: { size: number | string }) {
  const ref = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  // A picture has been painted since this view came up.
  const [has, setHas] = useState(false);
  const state = useTopic<PreviewState>("preview");
  useEffect(() => {
    const me = {};
    views.push(me);
    let gone = false;
    void paint(
      canvas.current!,
      () => ref.current?.clientWidth ?? 0,
      () => (gone ? "gone" : views[views.length - 1] === me ? "top" : "under"),
      () => setHas(true),
    );
    return () => {
      gone = true;
      views.splice(views.indexOf(me), 1);
      if (!views.length) tell(null, 0);
    };
  }, []);

  const drag = useRef<{ x: number; y: number; button: number } | null>(null);
  const onDown = useCallback((e: React.PointerEvent) => {
    drag.current = { x: e.clientX, y: e.clientY, button: e.button };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }, []);
  const onMove = useCallback((e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    send({ t: "preview.drag", dx: e.clientX - d.x, dy: e.clientY - d.y, button: d.button });
    d.x = e.clientX;
    d.y = e.clientY;
  }, []);
  const onUp = useCallback(() => {
    drag.current = null;
  }, []);
  useEffect(() => {
    const el = ref.current!;
    // The wheel zooms here, and doesn't scroll what's around it.
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      send({ t: "preview.zoom", dy: e.deltaY });
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);

  const status = state?.status ?? "loading";
  // Nothing to show: the last picture goes, so it never shows behind or after the note.
  useEffect(() => {
    if (status !== "none") return;
    const c = canvas.current;
    c?.getContext("2d")?.clearRect(0, 0, c.width, c.height);
    setHas(false);
  }, [status]);
  // The picture shows once there is one of what this view is for; a changed look keeps the
  // last one until the new model stands.
  const shows = has && status === "ready";
  const note = status === "none" ? "No model to show" : shows ? null : "Loading the model…";
  return (
    <div
      ref={ref}
      className="modelview"
      style={{ width: size, height: size }}
      onPointerDown={onDown}
      onPointerMove={onMove}
      onPointerUp={onUp}
      onPointerCancel={onUp}
      onContextMenu={(e) => e.preventDefault()}
    >
      <canvas ref={canvas} className="mv-picture" />
      {note && <div className="mv-note">{note}</div>}
    </div>
  );
}

function PreviewControls({ onEnlarge }: { onEnlarge?: () => void }) {
  const state = useTopic<PreviewState>("preview");
  return (
    <div className="row">
      <label className="row check">
        <input type="checkbox" checked={state?.spin ?? false} onChange={(e) => send({ t: "preview.spin", on: e.target.checked })} />
        Spin
      </label>
      <button className="small" disabled={!state?.moved} title="Put the view back: centred, at the start's distance" onClick={() => send({ t: "preview.recenter" })}>
        Recenter
      </button>
      {onEnlarge && (
        <button className="small" title="Show it big" onClick={onEnlarge}>
          Enlarge
        </button>
      )}
    </div>
  );
}

/** forge's live model preview, wherever an editor wants one: the view (`size` a side: px, or
 *  any CSS length), an optional line `under` it (a creature's ⏴ Display 1 of 2 ⏵), then
 *  Spin · Recenter · Enlarge and its ?. Enlarge shows it big over the editor (same line and
 *  controls; Esc or ✖ closes it). */
export function Preview({ help, size, under }: { help: string; size: number | string; under?: ReactNode }) {
  const [big, setBig] = useState(false);
  return (
    <div className="preview" style={{ width: size }}>
      <ModelView size={size} />
      {under}
      <div className="row">
        <PreviewControls onEnlarge={() => setBig(true)} />
        <Help text={help} />
      </div>
      {big && (
        <Modal title="Preview" x onClose={() => setBig(false)}>
          <ModelView size="min(80vw - 60px, 80vh - 110px)" />
          {under}
          <PreviewControls />
        </Modal>
      )}
    </div>
  );
}
