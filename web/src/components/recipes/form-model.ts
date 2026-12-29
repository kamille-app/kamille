import {
  guessIngredientGrams,
  parseIngredientLine,
  RECIPE_GRAMS_NOTE,
  unclearAmountNote,
} from "@/lib/recipes/ingredients";
import { macrosForGrams, round2, ZERO_MACROS } from "@/lib/recipes/nutrition";
import type {
  IngredientCandidate,
  IngredientSuggestion,
  RecipeFoodSource,
  RecipeGramsSource,
  RecipeIngredientInput,
  RecipeIngredientView,
  RecipeMacros,
} from "@/lib/recipes/types";
import { plainNumberMessage, readTypedNumber } from "@/lib/typed-number";

/*
 * The recipe form's ingredient rows. Each line is matched to a food once,
 * then the person confirms the match (or changes it, or leaves the line
 * out). Saving never waits for that: a suggestion is saved as shown and
 * counted, with its estimate still marked.
 */

export type RowStatus =
  /** Waiting for its turn to be matched. */
  | "queued"
  | "matching"
  /** A suggestion is here; the person has not confirmed it. */
  | "review"
  | "confirmed"
  /** Not counted in the nutrition. */
  | "skipped"
  /** Matching failed; the person can retry, search or leave it out. */
  | "failed";

export type RowFood = {
  foodId: string | null;
  foodName: string;
  foodSource: RecipeFoodSource | null;
  per100g: RecipeMacros;
  servings: Array<{ label: string; gramWeight: number }>;
};

export type IngredientRow = {
  key: string;
  text: string;
  status: RowStatus;
  food: RowFood | null;
  /** As typed in the grams box. */
  grams: string;
  gramsSource: RecipeGramsSource | null;
  /** How the grams were worked out, in plain words. */
  note: string | null;
  candidates: IngredientCandidate[];
  /** Bumped when the text changes, so a late answer for old text is dropped. */
  version: number;
};

let counter = 0;
export function rowKey(): string {
  counter += 1;
  return `row-${Date.now().toString(36)}-${counter}`;
}

export function newRow(text: string): IngredientRow {
  return {
    key: rowKey(),
    text: text.trim(),
    status: "queued",
    food: null,
    grams: "",
    gramsSource: null,
    note: null,
    candidates: [],
    version: 0,
  };
}

/** A saved recipe's ingredients, as rows the owner already confirmed. */
export function rowsFromRecipe(
  ingredients: RecipeIngredientView[]
): IngredientRow[] {
  return ingredients.map((ingredient) => {
    const match = ingredient.match;
    return {
      key: rowKey(),
      text: ingredient.text,
      status: match ? "confirmed" : "skipped",
      food: match
        ? {
            foodId: match.foodId,
            foodName: match.foodName,
            foodSource: match.foodSource,
            per100g: match.per100g,
            servings: [],
          }
        : null,
      grams: match ? gramsText(match.grams) : "",
      gramsSource: match?.gramsSource ?? null,
      note: null,
      candidates: [],
      version: 0,
    };
  });
}

function gramsText(value: number): string {
  return String(Math.round(value * 10) / 10);
}

function candidateFood(candidate: IngredientCandidate): RowFood {
  return {
    foodId: candidate.foodId,
    foodName: candidate.brand
      ? `${candidate.name} (${candidate.brand})`
      : candidate.name,
    foodSource: candidate.source,
    per100g: candidate.per100g,
    servings: candidate.servings,
  };
}

/** Why a food may be missing from a search, in words. */
export function searchProblem(
  why: NonNullable<IngredientSuggestion["incomplete"]>
): string {
  return why === "no_answer"
    ? "Couldn't load every food: a food database didn't answer."
    : "That was a lot of searches, so only foods Kamille already has were looked at. Wait a minute.";
}

/**
 * Put the server's suggestion on the row. A line with no food found is left
 * out of the nutrition straight away and says so; anything found waits for
 * the person to confirm it.
 */
export function applySuggestion(
  row: IngredientRow,
  suggestion: IngredientSuggestion
): IngredientRow {
  const best = suggestion.best;
  if (!best && suggestion.incomplete) {
    // Not "skipped": that would leave it out of the numbers for good, though
    // the food may well be known.
    return {
      ...row,
      status: "failed",
      note: searchProblem(suggestion.incomplete),
      candidates: suggestion.candidates,
    };
  }
  if (!best) {
    return {
      ...row,
      status: "skipped",
      food: null,
      grams: "",
      gramsSource: null,
      note:
        suggestion.candidates.length > 0
          ? "No close match. Pick a food from the list, or leave it out."
          : "No food found. Search for one, or leave it out.",
      candidates: suggestion.candidates,
    };
  }
  const match = suggestion.match;
  return {
    ...row,
    status: "review",
    food: candidateFood(best),
    grams: match ? gramsText(match.grams) : "",
    gramsSource: match?.gramsSource ?? null,
    note: match
      ? suggestion.gramsNote
      : (suggestion.gramsNote ??
        "Enter the grams: the line doesn't say how much."),
    candidates: suggestion.candidates,
  };
}

/**
 * The person picked a food. The grams are worked out again from the line and
 * that food's servings, unless they typed their own.
 */
export function pickCandidate(
  row: IngredientRow,
  candidate: IngredientCandidate
): IngredientRow {
  const food = candidateFood(candidate);
  if (row.gramsSource === "manual" && rowGrams(row) != null) {
    return { ...row, food, status: "confirmed", note: null };
  }
  const parsed = parseIngredientLine(row.text);
  const guess = guessIngredientGrams(parsed, candidate);
  if (!guess) {
    return {
      ...row,
      food,
      status: "review",
      grams: "",
      gramsSource: null,
      note:
        unclearAmountNote(parsed) ??
        (candidate.source === "recipe"
          ? RECIPE_GRAMS_NOTE
          : "Enter the grams: the line doesn't say how much."),
    };
  }
  return {
    ...row,
    food,
    status: "confirmed",
    grams: gramsText(guess.grams),
    gramsSource: guess.source,
    note: guess.note,
  };
}

/** Typed grams replace the guess, so they are no longer an estimate. */
export function setRowGrams(row: IngredientRow, text: string): IngredientRow {
  const next: IngredientRow = {
    ...row,
    grams: text,
    gramsSource: "manual",
    note: null,
  };
  // A confirmed match with no usable grams has to be looked at again.
  return row.status === "confirmed" && rowGrams(next) == null
    ? { ...next, status: "review" }
    : next;
}

export function rowGrams(row: IngredientRow): number | null {
  return readTypedNumber(row.grams, "amount") || null;
}

/**
 * Why the recipe can't be saved, or null. Grams that can't be read would leave
 * the ingredient out of the numbers, though it looks counted.
 */
export function gramsProblem(rows: IngredientRow[]): string | null {
  const row = rows.find(
    ({ food, grams, status }) =>
      food &&
      (status === "confirmed" || status === "review") &&
      grams.trim() !== "" &&
      !readTypedNumber(grams, "amount")
  );
  if (!row) {
    return null;
  }
  const what = `the grams of “${row.text}”`;
  return readTypedNumber(row.grams, "amount") === 0
    ? `Enter ${what}, or leave it out`
    : plainNumberMessage(what);
}

export function canConfirm(row: IngredientRow): boolean {
  return row.food != null && rowGrams(row) != null && row.grams !== "";
}

/** Suggestions that "Confirm all" would confirm: a food and usable grams. */
export function confirmableRows(rows: IngredientRow[]): IngredientRow[] {
  return rows.filter((row) => row.status === "review" && canConfirm(row));
}

/**
 * Confirm every open suggestion that has a food and grams. A suggestion
 * still missing its grams stays open. The grams source is kept, so an
 * estimate stays marked as one.
 */
export function confirmAll(rows: IngredientRow[]): IngredientRow[] {
  return rows.map((row) =>
    row.status === "review" && canConfirm(row)
      ? { ...row, status: "confirmed" as const }
      : row
  );
}

/** Lines still waiting for their match. */
export function rowsMatching(rows: IngredientRow[]): number {
  return rows.filter(
    (row) => row.status === "queued" || row.status === "matching"
  ).length;
}

/** Lines no food database could be asked about. */
export function rowsNotLookedUp(rows: IngredientRow[]): number {
  return rows.filter((row) => row.status === "failed").length;
}

/** Suggestions that count although the person has not confirmed them. */
export function rowsCountedUnconfirmed(rows: IngredientRow[]): number {
  return rows.filter((row) => row.status === "review" && rowMacros(row)).length;
}

/**
 * What saving now does with every line that is still open, in the words by
 * the Save button. It has to agree with rowsToInput. Typed grams that are no
 * amount are not among them: Save refuses those and names the line (#563).
 */
export function savingNotes(rows: IngredientRow[]): string[] {
  const matching = rowsMatching(rows);
  const failed = rowsNotLookedUp(rows);
  const noGrams = rows.filter(
    (row) => row.status === "review" && row.grams.trim() === ""
  ).length;
  const unconfirmed = rowsCountedUnconfirmed(rows);
  const leftOut = (count: number, one: string, more: string) =>
    count === 0
      ? []
      : count === 1
        ? [`1 ingredient ${one}: saving now leaves it out.`]
        : [`${count} ingredients ${more}: saving now leaves them out.`];
  return [
    ...leftOut(matching, "is still being matched", "are still being matched"),
    ...leftOut(failed, "couldn't be looked up", "couldn't be looked up"),
    ...leftOut(noGrams, "has no grams", "have no grams"),
    ...(unconfirmed === 0
      ? []
      : unconfirmed === 1
        ? ["1 suggestion isn't confirmed: it's saved as shown."]
        : [
            `${unconfirmed} suggestions aren't confirmed: they're saved as shown.`,
          ]),
  ];
}

/** What this row adds to the recipe, or null when it isn't counted. */
export function rowMacros(row: IngredientRow): RecipeMacros | null {
  const grams = rowGrams(row);
  if (row.status !== "confirmed" && row.status !== "review") {
    return null;
  }
  if (!(row.food && grams)) {
    return null;
  }
  return macrosForGrams(row.food.per100g, grams);
}

/** Running totals, counting suggestions not yet confirmed too. */
export function rowsTotals(rows: IngredientRow[]): RecipeMacros {
  const totals = { ...ZERO_MACROS };
  for (const row of rows) {
    const macros = rowMacros(row);
    if (!macros) {
      continue;
    }
    totals.caloriesKcal += macros.caloriesKcal;
    totals.proteinG += macros.proteinG;
    totals.carbsG += macros.carbsG;
    totals.fatG += macros.fatG;
    totals.fiberG += macros.fiberG;
  }
  return {
    caloriesKcal: round2(totals.caloriesKcal),
    proteinG: round2(totals.proteinG),
    carbsG: round2(totals.carbsG),
    fatG: round2(totals.fatG),
    fiberG: round2(totals.fiberG),
  };
}

/**
 * The rows as the API takes them, exactly as the form shows and counts
 * them: a confirmed match or an open suggestion with grams is saved as a
 * match (keeping how its grams were found, so estimates stay marked);
 * everything else, including a line still being matched, is saved as not
 * counted.
 */
export function rowsToInput(rows: IngredientRow[]): RecipeIngredientInput[] {
  const ingredients: RecipeIngredientInput[] = [];
  for (const row of rows) {
    const grams = rowGrams(row);
    if (rowMacros(row) && row.food && grams) {
      ingredients.push({
        text: row.text,
        match: {
          foodId: row.food.foodId,
          foodName: row.food.foodName,
          foodSource: row.food.foodSource,
          per100g: row.food.per100g,
          grams,
          gramsSource: row.gramsSource ?? "manual",
        },
      });
    } else {
      ingredients.push({ text: row.text, match: null });
    }
  }
  return ingredients;
}
