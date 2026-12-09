// The small pieces everything else is made of.

import { CSSProperties, ReactNode, RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { copyText } from "../bridge";
import { useEsc, useKeys } from "./keyboard";

/** A filled area of the page (a window, a backdrop, a card): the page is see-through over
 *  the world everywhere else. `fill` is the CSS class that paints it; the content goes on
 *  top. `hit` = it takes the mouse (forge lets clicks elsewhere through to the world). */
export function Surface(props: {
  className: string;
  fill: string;
  hit?: boolean;
  layer?: boolean;
  style?: CSSProperties;
  innerRef?: RefObject<HTMLDivElement | null>;
  children?: ReactNode;
}) {
  return (
    <div
      ref={props.innerRef}
      className={props.className}
      style={props.style}
      data-hit={props.hit ? "" : undefined}
      data-layer={props.layer ? "" : undefined}
    >
      <div className={props.fill} />
      {props.children}
    </div>
  );
}

/** Something that opens at an element and closes on a click elsewhere or Esc: a ?'s text, a
 *  dropdown's list, a 🔍 search. Drawn over everything, kept inside the page. */
export function Popover(props: {
  anchor: RefObject<HTMLElement | null>;
  /** `"away"`: a click outside it (Esc: none). */
  onClose: (why?: "away") => void;
  width?: number;
  className?: string;
  /** A menu's boxes wait to be clicked: nothing in it takes the keyboard by itself. */
  noFocus?: boolean;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<{ left: number; top: number } | null>(null);
  useEsc(() => props.onClose());
  useLayoutEffect(() => {
    const a = props.anchor.current?.getBoundingClientRect();
    const me = ref.current?.getBoundingClientRect();
    if (!a || !me) return;
    const left = Math.max(4, Math.min(a.left, window.innerWidth - me.width - 4));
    const below = a.bottom + 2;
    const top = below + me.height > window.innerHeight - 4 ? Math.max(4, a.top - me.height - 2) : below;
    setAt({ left, top });
  }, [props.anchor, props.children]);
  // A search box inside takes the keyboard once the popover is placed (it's hidden until
  // then, and a hidden box can't be focused, so `autoFocus` alone doesn't work).
  const placed = at !== null;
  useEffect(() => {
    if (!placed) return;
    if (!props.noFocus) ref.current?.querySelector<HTMLInputElement>("input.search-input, input.box")?.focus();
    // A list opens at its current choice (in the middle), not at its top.
    const on = ref.current?.querySelector<HTMLElement>(".menu-item.on");
    const list = on?.closest<HTMLElement>(".menu-list");
    if (on && list) list.scrollTop = on.offsetTop - list.offsetTop - (list.clientHeight - on.offsetHeight) / 2;
  }, [placed, props.noFocus]);
  useEffect(() => {
    const away = (e: MouseEvent) => {
      const t = e.target as Node;
      if (!ref.current?.contains(t) && !props.anchor.current?.contains(t)) props.onClose("away");
    };
    document.addEventListener("mousedown", away, true);
    return () => document.removeEventListener("mousedown", away, true);
  }, [props.onClose, props.anchor]);
  return createPortal(
    <div
      ref={ref}
      className={"popover " + (props.className ?? "")}
      data-hit=""
      style={{ left: at?.left ?? 0, top: at?.top ?? 0, width: props.width, visibility: at ? "visible" : "hidden" }}
    >
      {props.children}
    </div>,
    document.body,
  );
}

/** A bar button that opens a menu under it. While it is open the page has the keyboard (Esc
 *  closes it) and every click lands on the page, so one anywhere else, the world included,
 *  only closes it. The content gets `close` for items that act and are done. */
export function Menu(props: {
  label: ReactNode;
  hover?: string;
  className?: string;
  width?: number;
  onOpen?: () => void;
  children: (close: () => void) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLButtonElement>(null);
  const close = () => setOpen(false);
  return (
    <>
      <button
        ref={ref}
        className={"bar-button " + (open ? "on " : "") + (props.className ?? "")}
        title={open ? undefined : props.hover}
        onClick={() => {
          if (!open) props.onOpen?.();
          setOpen(!open);
        }}
      >
        {props.label}
      </button>
      {open && (
        <MenuBody anchor={ref} onClose={close} width={props.width}>
          {props.children(close)}
        </MenuBody>
      )}
    </>
  );
}

function MenuBody(props: { anchor: RefObject<HTMLElement | null>; onClose: () => void; width?: number; children: ReactNode }) {
  useKeys();
  return (
    <>
      {createPortal(<div className="menu-catch" data-hit="" />, document.body)}
      <Popover anchor={props.anchor} onClose={props.onClose} width={props.width} className="menu bar-menu" noFocus>
        {props.children}
      </Popover>
    </>
  );
}

/** One line of a menu: what it does, its key at the right; `off` = why it can't be picked
 *  now (greyed, shown on hover). */
export function MenuItem(props: { label: ReactNode; keys?: string; hover?: string; off?: string | null; onPick: () => void }) {
  return (
    <div className={"menu-item menu-line" + (props.off ? " off" : "")} title={props.off ?? props.hover} onClick={() => !props.off && props.onPick()}>
      <span className="cut">{props.label}</span>
      {props.keys && <span className="weak small">{props.keys}</span>}
    </div>
  );
}

/** A menu line that opens a second menu beside it (hovering or clicking it): `Windows ▾ ›
 *  Editors ⏵ › Creatures`. Its lines are `MenuItem`s. */
export function SubMenu(props: { label: ReactNode; hover?: string; width?: number; children: ReactNode }) {
  const [at, setAt] = useState<{ left: number; top: number } | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const open = () => {
    const r = ref.current?.getBoundingClientRect();
    // Over the line's own edge, so the mouse never crosses a gap on its way in.
    if (r) setAt({ left: r.right - 4, top: r.top - 7 });
  };
  return (
    <div ref={ref} className={"menu-item menu-line submenu-line" + (at ? " on" : "")} title={at ? undefined : props.hover} onMouseEnter={open} onMouseLeave={() => setAt(null)} onClick={open}>
      <span>{props.label}</span>
      <span className="weak">⏵</span>
      {at && (
        <div className="popover menu bar-menu" style={{ left: at.left, top: at.top, width: props.width }}>
          {props.children}
        </div>
      )}
    </div>
  );
}

/** The ? after a field's name: its explanation, opened by a click (click elsewhere or Esc
 *  closes it). The only place a field is explained. */
export function Help({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button ref={ref} className="help-mark" onClick={() => setOpen((o) => !o)}>
        ?
      </button>
      {open && (
        <Popover anchor={ref} onClose={() => setOpen(false)} width={300} className="help-pop">
          {text}
        </Popover>
      )}
    </>
  );
}

/** A name with its ? (if it has one) after it. The ? keeps to the name's last word: a name too
 *  long for its column wraps, and the ? wraps with that word, never alone onto a line of its
 *  own. */
export function Named({ name, help }: { name: string; help?: string }) {
  if (!help) return <span>{name}</span>;
  const cut = name.lastIndexOf(" ") + 1;
  return (
    <span>
      {name.slice(0, cut)}
      <span className="nowrap">
        {name.slice(cut)}
        <Help text={help} />
      </span>
    </span>
  );
}

/** 📋 that turns into a green ✔ for 1.5 s. Ids, names, coordinates and paths get one. */
export function Copy({ text, hover }: { text: string; hover?: string }) {
  const [done, setDone] = useState(false);
  return (
    <button
      className={"icon" + (done ? " ok" : "")}
      title={hover ?? "Copy"}
      onClick={() => {
        copyText(text);
        setDone(true);
        setTimeout(() => setDone(false), 1500);
      }}
    >
      {done ? "✔" : "📋"}
    </button>
  );
}

/** Text cut with "…" when it doesn't fit; hovering shows it in full, only when it is cut. */
export function Cut(props: { children: string; className?: string; style?: CSSProperties; more?: string }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [tip, setTip] = useState<string>();
  return (
    <span
      ref={ref}
      className={"cut " + (props.className ?? "")}
      style={props.style}
      title={tip}
      onMouseEnter={() => {
        const el = ref.current;
        const cut = !!el && el.scrollWidth > el.clientWidth;
        setTip(cut ? [props.children, props.more].filter(Boolean).join("\n") : props.more);
      }}
    >
      {props.children}
    </span>
  );
}

/** An amber framed note that wants a decision ("This look is shared with 3 other displays"). */
export function Warn({ children }: { children: ReactNode }) {
  return <div className="warn-box">{children}</div>;
}

/** ✏ = open it in its editor, right after its name. */
export function EditMark(props: { hover: string; onClick: () => void; disabled?: boolean }) {
  // A greyed button gets no hover of its own: the span around it says why.
  return (
    <span className="mark" title={props.hover}>
      <button className="icon" title={props.disabled ? undefined : props.hover} disabled={props.disabled} onClick={props.onClick}>
        {/* The colour emoji (✏ + U+FE0F), drawn like 🔍 and 📋, not the plain text sign. */}
        {"\u270F\uFE0F"}
      </button>
    </span>
  );
}
