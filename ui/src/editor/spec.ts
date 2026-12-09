// What an editor is, as data. An editor is one EditorSpec: its tabs, their sections, and each
// section's fields, plus a few functions about its kind of record (its name, what blocks a
// save, the history label). editor/RecordEditor.tsx draws any spec the same way: the list,
// the header, the tabs with "Find a field", the ? on every field, Other for rare fields,
// Save / Revert / ✚ New, the unsaved-changes question, the loading cover, the live preview.
//
// To add a field: add a line to a section's `fields`. To add an editor: write a spec.

import type { ComponentType, ReactNode } from "react";
import type { AppState } from "../bridge";
import type { RecordData, Row } from "../data/record";
import type { Lookup, Option } from "../kit/boxes";
import type { ListItem } from "../kit/recordlist";

/** A record as forge loaded it: its id, its rows, and whatever else its kind sends (`X`). */
export type Loaded<X = {}> = { id: number; record: RecordData } & X;

/** What a spec's functions are given. */
export type Ctx<X = {}> = {
  /** As loaded (unchanged until Save or Revert). */
  loaded: Loaded<X>;
  /** The edited copy. */
  rec: RecordData;
  /** Edit the copy: `c.change(d => setInt(rowsMut(d, T)[0], "col", 5))`. */
  change(fn: (draft: RecordData) => void): void;
  app: AppState;
  /** Show another tab. */
  goTo(tab: string): void;
  /** The row of `table` the editor edits: the patch row picked for the spec's `patches`
   *  table, else the first. */
  rowOf(table: string): RowRef | null;
  /** The patch row picked (index into the `patches` table's rows). */
  at: number;
  /** What's edited beside the record and saved with it (its lists, its lock), by attachment
   *  key. Cleared when a record is loaded or reverted. */
  side: Record<string, any>;
  setSide(key: string, fn: (old: any) => any): void;
  /** Show another record of this kind (asks first when there are unsaved changes). */
  open(id: number): void;
  /** Close this window (asks first when there are unsaved changes), then run `then`: open
   *  another editor. */
  leaveTo(then: () => void): void;
};

/** Something edited beside the record and saved with it (its lists, its lock): its state
 *  lives in `c.side[key]`. */
export type Attachment<X = {}> = {
  key: string;
  dirty(s: any, c: Ctx<X>): boolean;
  blocker(s: any, c: Ctx<X>): string | null;
  /** Added to the save call. */
  args(s: any, c: Ctx<X>): Record<string, unknown>;
};

/** A section's functions also get the row its fields edit. */
export type RowCtx<X = {}> = Ctx<X> & {
  table: string;
  row: Row;
  /** Edit that row: `c.setRow(r => setInt(r, "col", 5))`. */
  setRow(fn: (row: Row) => void): void;
};

/** Which row a section edits, and how a changed copy of it goes back into the record. */
export type RowRef = { table: string; row: Row; write(draft: RecordData, row: Row): void };

type FieldBase<X> = {
  /** The field's name, unique in the editor ("Find a field" lists it). */
  label: string;
  /** Its explanation, behind the ?. */
  help: string;
  /** Rarely used: under the section's collapsed Other. */
  rare?: boolean;
  /** Right after the box: units, "× the model's 1.2 = 2.4", warnings, or a button that acts
   *  on the value (a voice's ▶). */
  note?: (c: RowCtx<X>) => ReactNode;
  /** A second line under the box (buttons that act on the value). */
  under?: (c: RowCtx<X>) => ReactNode;
};

export type FieldSpec<X = {}> =
  /** A whole number, a decimal or one line of text in column `col`. */
  | (FieldBase<X> & { kind: "int" | "decimal" | "text"; col: string })
  /** Text of several lines, the section's full width under its name (at least `rows` tall). */
  | (FieldBase<X> & { kind: "area"; col: string; rows?: number })
  /** One of several named values. */
  | (FieldBase<X> & { kind: "choice"; col: string; options: Option[] | ((c: RowCtx<X>) => Option[]) })
  /** An id box: the name of what it names, 📋 and ✏ (0 = "None", or `zero`). */
  | (FieldBase<X> & { kind: "id"; col: string; lookup: Lookup; zero?: string })
  /** A slider over the `count(c)` options 0…count−1 (a plain number box while the count is
   *  unknown). A stored value outside is put back in range, unless `hold(c)`. */
  | (FieldBase<X> & { kind: "slider"; col: string; count: (c: RowCtx<X>) => number | undefined; hold?: (c: RowCtx<X>) => boolean })
  /** Anything else: draw the value yourself. */
  | (FieldBase<X> & { kind: "custom"; draw: (c: RowCtx<X>) => ReactNode })
  /** Not a field: a smaller title between fields ("Worn items"). */
  | { kind: "heading"; label: string; help?: string; rare?: undefined };

export type SectionSpec<X = {}> = {
  title: string;
  help?: string;
  /** The table whose first row the fields edit… */
  table?: string;
  /** …or exactly which row (null = there is none: `none` is drawn instead of the fields). */
  row?: (c: Ctx<X>) => RowRef | null;
  fields?: FieldSpec<X>[];
  /** Drawn instead of the fields when the section has no row. */
  none?: (c: Ctx<X>) => ReactNode;
  /** Shown only when this says so (a weapon's section). */
  when?: (c: Ctx<X>) => boolean;
  /** Drawn above / below the fields: notes, questions, list boxes. */
  before?: (c: Ctx<X>) => ReactNode;
  after?: (c: Ctx<X>) => ReactNode;
  /** Drawn top right, beside the fields (a creature's preview). */
  aside?: (c: Ctx<X>) => ReactNode;
  /** More names "Find a field" should find here (a list box's title). */
  find?: string[];
};

/** A tab: shown only while `when` says so, if it has one (a faction's Reputation). */
export type TabSpec<X = {}> = { name: string; when?: (c: Ctx<X>) => boolean } & (
  | { sections: SectionSpec<X>[] }
  /** Every column of these tables, as stored (`fixed` ones read only). */
  | { advanced: AdvancedPart[] }
);

/** A table on the Advanced tab: every column as stored; `fixed` ones read only, `money` ones
 *  as gold / silver / copper (while not negative). */
export type AdvancedPart = { table: string; title: string; fixed: string[]; money?: string[] };

export type EditorSpec<X = {}> = {
  /** forge's name for the kind: its calls are `<key>.load`, `<key>.save`, …. */
  key: string;
  title: string;
  /** "display": for "✚ New display", "Pick a display on the left". */
  noun: string;
  plural: string;
  /** Records kept as one row per patch (templates): the table, and the row the server uses
   *  (opened first). A "Patch N" picker shows when there are several; saves say which `row`. */
  patches?: { table: string; effective(l: Loaded<X>): number };
  /** Edited beside the record and saved with it. */
  attachments?: Attachment<X>[];
  /** "🗑 Delete …" under the header: forge's `<key>.plan_delete` / `<key>.delete`
   *  (`editor/delete.tsx`). */
  canDelete?: boolean;
  /** Placed in the world: "🎯 N spawns" (close and fly to the nearest) and "✚ Place one"
   *  (close and place one, as N does) under the header. */
  spawns?: "creature" | "gameobject";
  tabs: TabSpec<X>[];

  /** forge's answer to `<key>.load` as a Loaded. */
  parse(raw: any): Loaded<X>;
  /** The header: who or what it is at a glance, never a digest of its contents. */
  name(c: Ctx<X>): string;
  /** The id as shown, when it isn't the record's id (a script's: its table and id are packed
   *  into one number). */
  shownId?(id: number): string;
  color?(c: Ctx<X>): string | undefined;
  /** A line under the name, as the game shows it: "<Weapon Merchant>" (empty = none). */
  subname?(c: Ctx<X>): string;
  /** The line under the header: parts that open a tab when clicked, each maybe with something
   *  right after it (a 🎯 to the quest's giver). */
  summary(c: Ctx<X>): { text: string; tab?: string; after?: ReactNode }[];

  /** Why it can't be saved as it is (null = it can). */
  blocker(c: Ctx<X>): string | null;
  /** Rules that follow an edit: called with the record before and after it; change `after`. */
  onChange?(before: RecordData, after: RecordData): void;
  /** Rules applied when a box is left: called with the record as it was when the box was
   *  entered and as it is now; change `after` (a least–most pair: the box edited wins). */
  settle?(before: RecordData, after: RecordData): void;
  /** A record was loaded (or reverted): forget what was asked about the last one. */
  onLoaded?(l: Loaded<X>): void;
  /** Asked right before saving: more arguments for the save call, or null to not save. */
  beforeSave?(c: Ctx<X>): Promise<Record<string, unknown> | null>;
  /** The history entry's label ("Edit display 11 (Gnoll)"). */
  label(c: Ctx<X>, extra: Record<string, unknown>): string;

  /** forge's live model preview. `help` is its ?; `look` goes with the edited record when the
   *  record alone doesn't say what to show (a creature's display picked by ⏴ ⏵); `inline`: a
   *  section draws it (`<Preview>` in its `aside`), else it's a column beside the tabs,
   *  `size` a side (px or a CSS length; 340 px when left out). */
  preview?: { help: string; look?(c: Ctx<X>): unknown; inline?: boolean; size?: number | string };
  /** "✚ New …": the wizard, and its button's hover. */
  wizard?: ComponentType<WizardProps>;
  newHover?: string;
};

export type WizardProps = {
  /** The record open in the editor (null = none). */
  openId: number | null;
  /** That record as loaded (its rows), to start from. */
  open: Loaded<any> | null;
  app: AppState;
  /** It was created: the editor opens it. */
  onDone(id: number): void;
  onClose(): void;
};

export type { ListItem };
