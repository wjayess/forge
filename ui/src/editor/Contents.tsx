// A record's contents under the header: its summary line, the tabs with "Find a field", the
// open tab's sections (or Advanced's every column), and the preview column when the spec
// has one.

import { useMemo } from "react";
import { Findable, Tabs } from "../kit/layout";
import { Preview } from "../kit/modelview";
import { AdvancedView, SectionView } from "./fields";
import type { Place } from "./place";
import type { Ctx, EditorSpec, TabSpec } from "./spec";

/** The tabs the record shows (a tab's `when`). */
function shownTabs<X>(spec: EditorSpec<X>, c: Ctx<X>): TabSpec<X>[] {
  return spec.tabs.filter((t) => !t.when || t.when(c));
}

/** Every field "Find a field" lists: the specs' fields and what their sections name besides
 *  (`find`), without the tabs and sections the record doesn't show (`when`). */
function findable<X>(spec: EditorSpec<X>, c: Ctx<X>): Findable[] {
  const out: Findable[] = [];
  for (const t of shownTabs(spec, c)) {
    if ("advanced" in t) {
      out.push({ label: "Every column", tab: t.name, rare: false, section: "" });
      continue;
    }
    for (const s of t.sections) {
      if (s.when && !s.when(c)) continue;
      for (const f of s.fields ?? []) if (f.kind !== "heading") out.push({ label: f.label, tab: t.name, rare: !!f.rare, section: s.title });
      for (const label of s.find ?? []) out.push({ label, tab: t.name, rare: false, section: s.title });
    }
  }
  return out;
}

export function Contents<X>(p: {
  spec: EditorSpec<X>;
  c: Ctx<X>;
  place: Place;
  /** A field was picked in "Find a field": after its tab and "Other" are open. */
  onFound(label: string): void;
}) {
  const { spec, c, place } = p;
  // `when` depends on the record: recounted as it changes.
  const fields = useMemo(() => findable(spec, c), [spec, c.rec, c.at]); // eslint-disable-line react-hooks/exhaustive-deps
  const tabs = shownTabs(spec, c);
  // A tab the record stopped showing: the first one instead.
  const current = tabs.find((t) => t.name === place.tab) ?? tabs[0];
  const find = (f: Findable) => {
    place.setTab(f.tab);
    if (f.rare) place.openOther(`${f.tab}/${f.section}`);
    p.onFound(f.label);
  };
  return (
    <>
      <div className="summary">
        {spec.summary(c).map((part, i) => (
          <span key={i}>
            {i > 0 && " · "}
            <span className={part.tab ? "summary-link" : ""} onClick={() => part.tab && place.setTab(part.tab)}>
              {part.text}
            </span>
            {part.after && <> {part.after}</>}
          </span>
        ))}
      </div>
      <Tabs tabs={tabs.map((t) => t.name)} tab={current.name} onTab={place.setTab} fields={fields} onFind={find} />
      <div className="detail">
        <div className="scroll sections" ref={place.body} key={current.name} onScroll={(e) => (place.scrollNow.current = e.currentTarget.scrollTop)}>
          {"advanced" in current ? (
            <AdvancedView parts={current.advanced} c={c} />
          ) : (
            current.sections.map((s, at) => {
              // Several sections may share a title (one per type, say: only one shows).
              const key = `${current.name}/${s.title}`;
              return <SectionView key={`${key}/${at}`} s={s} c={c} other={place.others.has(key)} onOther={() => place.toggleOther(key)} />;
            })
          )}
        </div>
        {spec.preview && !spec.preview.inline && <Preview help={spec.preview.help} size={spec.preview.size ?? 340} />}
      </div>
    </>
  );
}
