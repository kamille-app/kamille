/**
 * Parent links for tasks and projects without loops. Pure, so the Todoist
 * sync and tests share it. Safe to import from client code.
 */

type ParentMap = ReadonlyMap<string, string | null>;

/**
 * The parents to store for a batch of wanted changes. `current` is every
 * row's parent as stored now; `wanted` is the parent each changed row should
 * get. The whole batch is checked at once, so a move that only looks like a
 * loop halfway through (B under A, then A out from under B) still goes
 * through.
 *
 * A row that would end up in a loop keeps the parent it has. If that still
 * loops (a loop that was already stored), it moves to the top level, so the
 * row stays visible and the loop is gone. Rows are settled in `wanted`'s
 * order, so the same batch always gives the same answer.
 */
export function settleParents(
  current: ParentMap,
  wanted: ParentMap
): Map<string, string | null> {
  const final = new Map(current);
  for (const [id, parent] of wanted) {
    final.set(id, parent === id ? (current.get(id) ?? null) : parent);
  }
  const loops = (start: string) => {
    const seen = new Set([start]);
    let at = final.get(start) ?? null;
    while (at !== null) {
      if (at === start) {
        return true;
      }
      if (seen.has(at)) {
        // A loop further up that this row only hangs from.
        return false;
      }
      seen.add(at);
      at = final.get(at) ?? null;
    }
    return false;
  };
  // Each pass moves a looping row one step: wanted, then stored, then top
  // level, which can't loop. So this ends.
  for (let changed = true; changed;) {
    changed = false;
    for (const id of wanted.keys()) {
      if (!loops(id)) {
        continue;
      }
      const stored = current.get(id) ?? null;
      final.set(id, final.get(id) !== stored && stored !== id ? stored : null);
      changed = true;
    }
  }
  return new Map([...wanted.keys()].map((id) => [id, final.get(id) ?? null]));
}
