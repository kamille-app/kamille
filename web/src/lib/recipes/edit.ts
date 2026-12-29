/**
 * Line-by-line changes to a recipe's ingredients and steps, as the assistant
 * sends them. Pure: no database, no matching.
 *
 * Every id and step number refers to the recipe as it was read (the edit
 * carries that read's version), not to the list part-way through applying
 * the changes, so the order of the changes never shifts what they point at.
 */

export type IngredientChange = {
  action: "add" | "change" | "remove";
  /** The line, by its id from get_recipe: for change and remove. */
  id?: string;
  /** add: put the new line after this line; at the end when omitted. */
  after?: string;
  text?: string;
  /** change: the food to count this line as, from search_foods. */
  foodId?: string;
  /** change: the line's grams, e.g. "that should be 150 g". */
  grams?: number;
};

export type StepChange = {
  action: "add" | "change" | "remove";
  /** The step's number as read (1 is the first): for change and remove. */
  number?: number;
  /** add: put the new step after this step number; 0 is the start. */
  after?: number;
  text?: string;
};

export class RecipeEditError extends Error {}

export type PlannedLine<T> =
  | { kind: "keep"; line: T }
  | { kind: "change"; line: T; change: IngredientChange }
  | { kind: "add"; change: IngredientChange };

function checkOnce(seen: Set<string>, key: string, label: string): void {
  if (seen.has(key)) {
    throw new RecipeEditError(
      `${label} is changed more than once. Send one change for it.`
    );
  }
  seen.add(key);
}

/** The ingredient list after the changes, still pointing at the lines read. */
export function planIngredientChanges<T extends { id: string }>(
  lines: readonly T[],
  changes: readonly IngredientChange[]
): PlannedLine<T>[] {
  const ids = new Set(lines.map((line) => line.id));
  const unknown = (id: string) =>
    new RecipeEditError(
      `Ingredient line ${id} is not in this recipe. Use the line ids from get_recipe.`
    );
  const touched = new Set<string>();
  const edits = new Map<string, IngredientChange>();
  const addsAfter = new Map<string, IngredientChange[]>();
  const addsAtEnd: IngredientChange[] = [];
  for (const change of changes) {
    if (change.action === "add") {
      if (!change.text) {
        throw new RecipeEditError("An added ingredient line needs its text.");
      }
      if (change.after === undefined) {
        addsAtEnd.push(change);
        continue;
      }
      if (!ids.has(change.after)) {
        throw unknown(change.after);
      }
      addsAfter.set(change.after, [
        ...(addsAfter.get(change.after) ?? []),
        change,
      ]);
      continue;
    }
    if (!change.id) {
      throw new RecipeEditError(
        `To ${change.action} an ingredient line, pass its id from get_recipe.`
      );
    }
    if (!ids.has(change.id)) {
      throw unknown(change.id);
    }
    checkOnce(touched, change.id, `Ingredient line ${change.id}`);
    if (
      change.action === "change" &&
      change.text === undefined &&
      change.foodId === undefined &&
      change.grams === undefined
    ) {
      throw new RecipeEditError(
        "A changed ingredient line needs a new text, foodId or grams."
      );
    }
    edits.set(change.id, change);
  }
  const planned: PlannedLine<T>[] = [];
  for (const line of lines) {
    const edit = edits.get(line.id);
    if (!edit) {
      planned.push({ kind: "keep", line });
    } else if (edit.action === "change") {
      planned.push({ kind: "change", line, change: edit });
    }
    for (const add of addsAfter.get(line.id) ?? []) {
      planned.push({ kind: "add", change: add });
    }
  }
  for (const add of addsAtEnd) {
    planned.push({ kind: "add", change: add });
  }
  return planned;
}

/** The steps after the changes. */
export function applyStepChanges(
  steps: readonly string[],
  changes: readonly StepChange[]
): string[] {
  const count = steps.length;
  const outOfRange = (value: number) =>
    new RecipeEditError(
      count === 0
        ? `There is no step ${value}: this recipe has no steps yet. Add one instead.`
        : `There is no step ${value}: this recipe has steps 1 to ${count}. Read it again with get_recipe.`
    );
  const touched = new Set<string>();
  const edits = new Map<number, StepChange>();
  const addsAfter = new Map<number, string[]>();
  for (const change of changes) {
    if (change.action === "add") {
      if (!change.text) {
        throw new RecipeEditError("An added step needs its text.");
      }
      const after = change.after ?? count;
      if (after < 0 || after > count) {
        throw outOfRange(after);
      }
      addsAfter.set(after, [...(addsAfter.get(after) ?? []), change.text]);
      continue;
    }
    if (change.number === undefined) {
      throw new RecipeEditError(
        `To ${change.action} a step, pass its number from get_recipe.`
      );
    }
    if (change.number < 1 || change.number > count) {
      throw outOfRange(change.number);
    }
    checkOnce(touched, String(change.number), `Step ${change.number}`);
    if (change.action === "change" && !change.text) {
      throw new RecipeEditError("A changed step needs its new text.");
    }
    edits.set(change.number, change);
  }
  const result: string[] = [...(addsAfter.get(0) ?? [])];
  steps.forEach((step, index) => {
    const number = index + 1;
    const edit = edits.get(number);
    if (!edit) {
      result.push(step);
    } else if (edit.action === "change" && edit.text) {
      result.push(edit.text);
    }
    result.push(...(addsAfter.get(number) ?? []));
  });
  return result;
}
