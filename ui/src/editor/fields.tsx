// Draws a spec's sections and fields with the kit: the one place that connects boxes to a
// record's columns.

import { useEffect } from "react";
import { Cell, float, int, kindOf, limit, RecordData, Row, rows, rowsMut, setFloat, setInt, setText, text } from "../data/record";
import { Choice, IdBox, MoneyBox, NumberBox, Slider, TextArea, TextBox } from "../kit/boxes";
import { FieldBlock, FieldRow, Other, Section, SubHeading } from "../kit/layout";
import type { FactionNames } from "../data/names";
import type { AdvancedPart, Ctx, FieldSpec, RowCtx, RowRef, SectionSpec } from "./spec";

/** Row `at` of `table` (the first: the usual row a section edits). */
export function rowAt(rec: RecordData, table: string, at = 0): RowRef | null {
  const row = rows(rec, table)[at];
  if (!row) return null;
  return {
    table,
    row,
    write(draft, r) {
      rowsMut(draft, table)[at] = r;
    },
  };
}

/** What an editor does with the row of its main table it is editing (the patch row picked):
 *
 *      const { row, setRow, rowCtx } = mainRow<Extra>("item_template");
 *      row(c)                          the row, or null when the record has none
 *      setRow(c, (r) => setInt(r, "quality", 3))    change it (one undoable edit)
 *      rowCtx(c)                       `c` with that row, for pieces that take a RowCtx
 */
export function mainRow<X>(table: string) {
  const row = (c: Ctx<X>): Row | null => c.rowOf(table)?.row ?? null;
  const setRow = (c: Ctx<X>, fn: (r: Row) => void) =>
    c.change((d) => {
      const r = rowsMut(d, table)[c.at];
      if (r) fn(r);
    });
  const rowCtx = (c: Ctx<X>): RowCtx<X> | null => {
    const ref = c.rowOf(table);
    return ref ? { ...c, table, row: ref.row, setRow: (fn) => setRow(c, fn) } : null;
  };
  return { row, setRow, rowCtx };
}

/** A time the database keeps in milliseconds (an attack speed, a cooldown), typed in
 *  seconds. */
export function Seconds({ c, col }: { c: RowCtx<any>; col: string }) {
  return <NumberBox decimal min={0} value={int(c.row, col) / 1000} onChange={(v) => c.setRow((r) => setInt(r, col, Math.round(v * 1000)))} />;
}

/** `c` with the row `ref` names, for pieces that take a RowCtx. */
export function rowCtx<X>(c: Ctx<X>, ref: RowRef): RowCtx<X> {
  return {
    ...c,
    table: ref.table,
    row: ref.row,
    setRow(fn) {
      c.change((draft) => {
        const row = structuredClone(ref.row);
        fn(row);
        ref.write(draft, row);
      });
    },
  };
}

/** A slider that puts a stored value outside its options back in range (unless held). */
function SliderField<X>({ f, c }: { f: Extract<FieldSpec<X>, { kind: "slider" }>; c: RowCtx<X> }) {
  const count = f.count(c);
  const at = int(c.row, f.col);
  const max = (count ?? 0) - 1;
  const hold = f.hold?.(c) ?? false;
  const off = count !== undefined && count > 0 && (at < 0 || at > max) && !hold;
  useEffect(() => {
    if (off) c.setRow((r) => setInt(r, f.col, Math.min(Math.max(at, 0), max)));
  });
  if (count === undefined || count <= 0) {
    const [lo, hi] = limit(c.loaded.record, c.table, f.col);
    return <NumberBox value={at} min={lo} max={hi} onChange={(v) => c.setRow((r) => setInt(r, f.col, v))} />;
  }
  return <Slider value={at} max={max} onChange={(v) => c.setRow((r) => setInt(r, f.col, v))} />;
}

function FieldValue<X>({ f, c }: { f: FieldSpec<X>; c: RowCtx<X> }) {
  switch (f.kind) {
    case "int": {
      const [lo, hi] = limit(c.loaded.record, c.table, f.col);
      return <NumberBox value={int(c.row, f.col)} min={lo} max={hi} onChange={(v) => c.setRow((r) => setInt(r, f.col, v))} />;
    }
    case "decimal":
      return <NumberBox decimal value={float(c.row, f.col)} onChange={(v) => c.setRow((r) => setFloat(r, f.col, v))} />;
    case "text":
      return <TextBox value={text(c.row, f.col)} onChange={(v) => c.setRow((r) => setText(r, f.col, v))} />;
    case "area":
      return <TextArea value={text(c.row, f.col)} rows={f.rows} onChange={(v) => c.setRow((r) => setText(r, f.col, v))} />;
    case "choice": {
      const options = typeof f.options === "function" ? f.options(c) : f.options;
      return <Choice value={int(c.row, f.col)} options={options} onChange={(v) => c.setRow((r) => setInt(r, f.col, v))} />;
    }
    case "id":
      return <IdBox value={int(c.row, f.col)} lookup={f.lookup} zero={f.zero} onChange={(v) => c.setRow((r) => setInt(r, f.col, v))} />;
    case "slider":
      return <SliderField f={f} c={c} />;
    case "custom":
      return <>{f.draw(c)}</>;
    case "heading":
      return null;
  }
}

function Fields<X>({ list, c }: { list: FieldSpec<X>[]; c: RowCtx<X> }) {
  return (
    <>
      {list.map((f) =>
        f.kind === "heading" ? (
          <SubHeading key={f.label} title={f.label} help={f.help} />
        ) : f.kind === "area" ? (
          // Long text takes the whole width, its name above it.
          <FieldBlock key={f.label} name={f.label} help={f.help}>
            <FieldValue f={f} c={c} />
            {f.note && <span className="weak">{f.note(c)}</span>}
          </FieldBlock>
        ) : (
          <FieldRow key={f.label} name={f.label} help={f.help} under={f.under?.(c)}>
            <FieldValue f={f} c={c} />
            {f.note && <span className="weak">{f.note(c)}</span>}
          </FieldRow>
        ),
      )}
    </>
  );
}

/** The row's `faction` (a faction template) with the reaction it shows in the world after it
 *  ("• Hostile", in its colour). `none` = what stands there instead while the id is 0. */
export function FactionBox({ c, factions, none }: { c: Pick<RowCtx, "row" | "setRow">; factions: FactionNames; none?: string }) {
  const f = int(c.row, "faction");
  const [word, color] = factions.reaction.get(f) ?? ["Friendly", undefined];
  return (
    <span className="row">
      <IdBox value={f} lookup={factions.lookup} onChange={(v) => c.setRow((r) => setInt(r, "faction", v))} />
      {f === 0 && none ? <span className="weak">{`• ${none}`}</span> : <span style={{ color }}>{`• ${word}`}</span>}
    </span>
  );
}

/** One section: its common fields, the rare ones under Other, and whatever it draws around
 *  them. An `aside` stands beside the fields, Other and what follows them. */
export function SectionView<X>(props: { s: SectionSpec<X>; c: Ctx<X>; other: boolean; onOther: () => void }) {
  const { s, c } = props;
  if (s.when && !s.when(c)) return null;
  const ref = s.row ? s.row(c) : s.table ? c.rowOf(s.table) : null;
  const fields = s.fields ?? [];
  const rare = fields.filter((f) => f.rare);
  const body = (
    <>
      {ref ? (
        <>
          <div className="grid">
            <Fields list={fields.filter((f) => !f.rare)} c={rowCtx(c, ref)} />
          </div>
          {rare.length > 0 && (
            <Other open={props.other} onToggle={props.onOther}>
              <Fields list={rare} c={rowCtx(c, ref)} />
            </Other>
          )}
        </>
      ) : (
        s.none?.(c)
      )}
      {s.after?.(c)}
    </>
  );
  return (
    <Section title={s.title} help={s.help}>
      {s.before?.(c)}
      {s.aside && ref ? (
        <div className="with-aside">
          <div className="beside">{body}</div>
          <div className="aside">{s.aside(c)}</div>
        </div>
      ) : (
        body
      )}
    </Section>
  );
}

/** Advanced: every column of a table's rows, as stored. */
export function AdvancedView<X>(props: { parts: AdvancedPart[]; c: Ctx<X> }) {
  const { c } = props;
  return (
    <>
      {props.parts.map((p) => {
        const list = rows(c.rec, p.table);
        if (list.length === 0) return null;
        return (
          <Section key={p.table} title={p.title}>
            {list.map((row, n) => (
              <div className="adv-grid" key={n}>
                {Object.entries(row).map(([col, cell], i) => (
                  <div className={"adv-row" + (i % 2 ? " odd" : "")} key={col}>
                    <span className="adv-name">{col}</span>
                    <AdvancedCell
                      cell={cell}
                      fixed={p.fixed.includes(col)}
                      money={!!p.money?.includes(col)}
                      range={limit(c.loaded.record, p.table, col)}
                      set={(fn) =>
                        c.change((d) => {
                          const r = rowsMut(d, p.table)[n];
                          if (r) fn(r, col);
                        })
                      }
                      row={row}
                      col={col}
                    />
                  </div>
                ))}
              </div>
            ))}
          </Section>
        );
      })}
    </>
  );
}

function AdvancedCell(props: {
  cell: Cell;
  row: Row;
  col: string;
  fixed: boolean;
  money: boolean;
  range: [number, number];
  set: (fn: (r: Row, col: string) => void) => void;
}) {
  const { row, col } = props;
  const kind = kindOf(props.cell);
  if (props.fixed || kind === "other") return <span className="mono">{text(row, col) || String(float(row, col))}</span>;
  if (kind === "decimal") return <NumberBox decimal value={float(row, col)} onChange={(v) => props.set((r, c) => setFloat(r, c, v))} />;
  if (props.money && int(row, col) >= 0)
    return <MoneyBox value={int(row, col)} max={props.range[1]} onChange={(v) => props.set((r, c) => setInt(r, c, v))} />;
  if (kind === "text") return <TextBox value={text(row, col)} onChange={(v) => props.set((r, c) => setText(r, c, v))} />;
  return <NumberBox value={int(row, col)} min={props.range[0]} max={props.range[1]} onChange={(v) => props.set((r, c) => setInt(r, c, v))} />;
}
