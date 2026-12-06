// Lines that keep their place. A list box whose lines are made from data with no order of
// its own (the bits of a mask, rows of several tables) would re-sort when a line changes
// (a race picked in a row's dropdown, a starter's kind): the line would jump. So the order
// the lines are shown in is kept beside the record (`side["order/<name>"]`, forgotten when
// the record is read again): a changed line stays where it is, a new one goes to the end.

type Side = { side: Record<string, any>; setSide(key: string, fn: (old: any) => any): void };

export function keepOrder<L>(c: Side, name: string, natural: L[], keyOf: (l: L) => string) {
  const slot = `order/${name}`;
  const at = new Map<string, number>(((c.side[slot] ?? []) as string[]).map((k, i) => [k, i]));
  const lines = natural
    .map((l, i) => ({ l, i, o: at.get(keyOf(l)) ?? Infinity }))
    .sort((a, b) => (a.o === b.o ? a.i - b.i : a.o - b.o))
    .map((x) => x.l);
  const keys = lines.map(keyOf);
  return {
    /** The lines, in the order they're shown. */
    lines,
    /** Call with a change that gives lines other keys: where each shown line's key goes
     *  (null: the line is gone), and the keys of lines added at the end. */
    move(to: (key: string) => string | null, added: string[] = []) {
      const next = [...keys.map(to).filter((k): k is string => k !== null), ...added];
      c.setSide(slot, () => next);
    },
  };
}
