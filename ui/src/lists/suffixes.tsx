// An item's random suffixes, edited in place (item_enchantment_template, named by its
// random_property): one row per suffix it can drop with ("of the Owl"), each with its chance.
// The chances are shares: the server adds up the rows it reads and rolls among them, so an
// item with a list always gets one. Saved with the item like its other lists
// (listsAttachment), with Custom │ Shared… and the shared question.
//
//   <SuffixesBox h={host} row={row} suffixes={dbc.suffixes} setColumn={…} />

import { float, int, newRow, Row, rows, rowsMut, setFloat, setInt, trim } from "../data/record";
import { IdBox, Lookup, NumberBox } from "../kit/boxes";
import { ListBox } from "../kit/listbox";
import { editTop, Host, kindBlockers, ListWaiting, SourceHeader, update, useTopList } from "./attached";
import { Extras } from "./loot";

const KIND = "suffixes";
const TABLE = "item_enchantment_template";
const COLUMN = "random_property";

export const SUFFIXES_HELP =
  'The suffixes it can drop with ("of the Owl", "of the Bear"; item_enchantment_template): each time one drops it gets exactly one of them, with that suffix\'s enchantments, and its name ends with it. A chance is a share of the list\'s total, so 10 and 30 are a quarter and three quarters. Empty = it never has a suffix. Custom = its own list; Shared… = a list other items use too (a change then asks whether it\'s for all of them or just this one).';

/** Whether the server reads a row, running `patch`. */
const read = (r: Row, patch: number) => int(r, "patch_min") <= patch && patch <= int(r, "patch_max");
/** Whether two rows' patch ranges meet. */
const together = (a: Row, b: Row) => int(a, "patch_min") <= int(b, "patch_max") && int(b, "patch_min") <= int(a, "patch_max");

kindBlockers.set(KIND, (d) => {
  const list = rows(d, TABLE);
  if (list.some((r) => int(r, "ench") === 0)) return "Pick the suffix in the empty row (Stats › Random suffix)";
  if (list.some((r) => !(float(r, "chance") > 0 && float(r, "chance") <= 100))) return "A random suffix's chance must be over 0 and at most 100";
  if (list.some((r, i) => list.slice(0, i).some((x) => int(x, "ench") === int(r, "ench") && together(x, r)))) return "The same random suffix is in the list twice";
  return null;
});

/** What a new row's chance starts at: as likely as the list's rows are on average. */
function usualChance(list: Row[]): number {
  if (list.length === 0) return 100;
  return Number((list.reduce((sum, r) => sum + float(r, "chance"), 0) / list.length).toFixed(2)) || 1;
}

export function SuffixesBox(p: { h: Host; row: Row; suffixes: Lookup; setColumn(id: number): void }) {
  const { h } = p;
  const current = Math.max(0, int(p.row, COLUMN));
  const { a, failed } = useTopList(h, KIND, current);
  if (!a) return <ListWaiting title="Random suffix" failed={failed} />;
  const list = rows(a.edit, TABLE);
  const patch = a.loaded.patch;
  const total = list.filter((r) => read(r, patch)).reduce((sum, r) => sum + float(r, "chance"), 0);
  const edit = (fn: (list: Row[]) => void) => void editTop(h, KIND, "Random suffix list", (d) => fn(rowsMut(d, TABLE)));
  return (
    <ListBox
      title="Random suffix"
      help={SUFFIXES_HELP}
      header={
        <SourceHeader
          h={h}
          kind={KIND}
          a={a}
          current={current}
          what="list"
          onPick={(id) => {
            update(h.c.setSide, (st) => ({ ...st, lists: st.lists.filter((x) => x.loaded.kind !== KIND) }));
            p.setColumn(id);
          }}
        />
      }
      columns={[
        { heading: "Suffix", help: "The suffix: its name, and the enchantments an item rolling it gets. ✏ opens it in the random suffix editor.", fill: true, least: 220 },
        { heading: "Chance", help: "How likely this one is against the others: its share of the list's total. Over 0, at most 100." },
        { heading: "Share", help: "How often it's the one rolled: its chance out of the total of the rows the server reads." },
      ]}
      rows={list.map((r, i) => {
        const set = (fn: (r: Row) => void) => edit((all) => fn(all[i]));
        const chance = float(r, "chance");
        return [
          <span className="lb-sub" key="suffix">
            <span className="row nowrap">
              <IdBox value={int(r, "ench")} lookup={p.suffixes} onChange={(v) => set((x) => setInt(x, "ench", v))} />
            </span>
            <Extras r={r} set={set} from={{ table: TABLE, name: h.name }} />
          </span>,
          <span className="row nowrap" key="chance">
            <NumberBox decimal value={chance} min={0} max={100} bad={!(chance > 0 && chance <= 100)} onChange={(v) => set((x) => setFloat(x, "chance", v))} />
          </span>,
          read(r, patch) ? (
            <span key="share">{total > 0 ? `${trim((chance / total) * 100)}%` : "—"}</span>
          ) : (
            <span className="weak" key="share" title={`The server runs patch ${patch}: it doesn't read this row`}>
              not read
            </span>
          ),
        ];
      })}
      empty="No random suffix"
      addHover="Add a suffix it can drop with"
      onAdd={() =>
        edit((all) => {
          const fresh = newRow(a.edit, TABLE, { entry: a.loaded.id });
          if (!fresh) return;
          setFloat(fresh, "chance", usualChance(all.filter((r) => read(r, patch))));
          all.push(fresh);
        })
      }
      onRemove={(is) => edit((all) => is.forEach((i) => all.splice(i, 1)))}
    />
  );
}
