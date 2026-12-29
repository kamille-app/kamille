import { describe, expect, it } from "vitest";
import type {
  IngredientCandidate,
  IngredientSuggestion,
  RecipeIngredientView,
} from "@/lib/recipes/types";
import {
  applySuggestion,
  canConfirm,
  confirmAll,
  confirmableRows,
  type IngredientRow,
  newRow,
  pickCandidate,
  rowsFromRecipe,
  rowsCountedUnconfirmed,
  rowsMatching,
  rowsNotLookedUp,
  rowsToInput,
  rowsTotals,
  type RowStatus,
  savingNotes,
  setRowGrams,
} from "./form-model";

const per100 = (caloriesKcal: number, proteinG = 0) => ({
  caloriesKcal,
  proteinG,
  carbsG: 0,
  fatG: 0,
  fiberG: 0,
});

const egg: IngredientCandidate = {
  foodId: null,
  name: "Egg, whole, raw",
  brand: null,
  source: "usda",
  per100g: per100(143, 12.6),
  servings: [
    { label: "1 large", gramWeight: 50 },
    { label: "1 medium", gramWeight: 44 },
  ],
};

const oil: IngredientCandidate = {
  foodId: "1f0e9b5c-6d1c-4a52-9a77-2f3a3c4d5e6f",
  name: "Olive oil",
  brand: "Grove",
  source: "custom",
  per100g: per100(884),
  servings: [],
};

function suggestion(
  text: string,
  extra: Partial<IngredientSuggestion>
): IngredientSuggestion {
  return {
    text,
    amount: null,
    amountMax: null,
    unit: null,
    name: text,
    searchTerm: text,
    match: null,
    best: null,
    gramsNote: null,
    candidates: [],
    ...extra,
  };
}

describe("recipe form rows", () => {
  it("does not leave a line out because a food database did not answer", () => {
    const row = applySuggestion(
      newRow("2 large eggs"),
      suggestion("2 large eggs", { incomplete: "no_answer" })
    );
    expect(row.status).toBe("failed");
    expect(row.note).toMatch(/a food database didn't answer/);
    expect(rowsNotLookedUp([row])).toBe(1);
    // Found anyway: it is suggested as usual.
    expect(
      applySuggestion(
        newRow("2 large eggs"),
        suggestion("2 large eggs", {
          best: egg,
          candidates: [egg],
          incomplete: "no_answer",
        })
      ).status
    ).toBe("review");
    expect(applySuggestion(newRow("salt"), suggestion("salt", {})).status).toBe(
      "skipped"
    );
  });

  it("saves an unconfirmed suggestion as shown and counted", () => {
    const row = applySuggestion(
      newRow("2 large eggs"),
      suggestion("2 large eggs", {
        best: egg,
        candidates: [egg],
        gramsNote: 'From the food\'s "1 large" serving',
        match: {
          foodId: null,
          foodName: egg.name,
          foodSource: "usda",
          per100g: egg.per100g,
          grams: 100,
          gramsSource: "serving",
        },
      })
    );
    expect(row.status).toBe("review");
    expect(row.grams).toBe("100");
    expect(canConfirm(row)).toBe(true);
    expect(rowsCountedUnconfirmed([row])).toBe(1);
    const expected = [
      {
        text: "2 large eggs",
        match: {
          foodId: null,
          foodName: "Egg, whole, raw",
          foodSource: "usda",
          per100g: egg.per100g,
          grams: 100,
          gramsSource: "serving",
        },
      },
    ];
    // Not confirmed: saved anyway, exactly as the totals count it.
    expect(rowsTotals([row]).caloriesKcal).toBe(143);
    expect(rowsToInput([row])).toEqual(expected);
    const confirmed = { ...row, status: "confirmed" as const };
    expect(rowsToInput([confirmed])).toEqual(expected);
  });

  it("keeps an estimate marked on an unconfirmed suggestion", () => {
    const row = applySuggestion(
      newRow("2 tbsp olive oil"),
      suggestion("2 tbsp olive oil", {
        best: oil,
        candidates: [oil],
        match: {
          foodId: oil.foodId,
          foodName: "Olive oil (Grove)",
          foodSource: "custom",
          per100g: oil.per100g,
          grams: 30,
          gramsSource: "estimate",
        },
      })
    );
    expect(rowsToInput([row])[0]?.match?.gramsSource).toBe("estimate");
    expect(confirmAll([row])[0]?.gramsSource).toBe("estimate");
  });

  it("confirms every open suggestion that has grams in one go", () => {
    const eggs = applySuggestion(
      newRow("2 large eggs"),
      suggestion("2 large eggs", {
        best: egg,
        candidates: [egg],
        match: {
          foodId: null,
          foodName: egg.name,
          foodSource: "usda",
          per100g: egg.per100g,
          grams: 100,
          gramsSource: "serving",
        },
      })
    );
    const noGrams = applySuggestion(
      newRow("olive oil"),
      suggestion("olive oil", { best: oil, candidates: [oil] })
    );
    const saffron = applySuggestion(
      newRow("a pinch of saffron"),
      suggestion("a pinch of saffron", {})
    );
    const waiting = newRow("1 lemon");
    const rows = [eggs, noGrams, saffron, waiting];
    expect(confirmableRows(rows).map((row) => row.text)).toEqual([
      "2 large eggs",
    ]);
    expect(confirmAll(rows).map((row) => row.status)).toEqual([
      "confirmed",
      "review",
      "skipped",
      "queued",
    ]);
    // Saved without waiting: the line still matching and the suggestion
    // without grams are not counted, as the form shows them.
    expect(rowsMatching(rows)).toBe(1);
    expect(
      rowsToInput(rows).map((ingredient) => ingredient.match != null)
    ).toEqual([true, false, false, false]);
  });

  it("leaves out a line with no food found and says so", () => {
    const row = applySuggestion(
      newRow("a pinch of saffron"),
      suggestion("a pinch of saffron", {})
    );
    expect(row.status).toBe("skipped");
    expect(row.note).toMatch(/No food found/);
    expect(rowsToInput([row])).toEqual([
      { text: "a pinch of saffron", match: null },
    ]);
    expect(rowsTotals([row]).caloriesKcal).toBe(0);
  });

  it("asks for grams when the line doesn't say how much", () => {
    const row = applySuggestion(
      newRow("olive oil"),
      suggestion("olive oil", { best: oil, candidates: [oil] })
    );
    expect(row.status).toBe("review");
    expect(row.grams).toBe("");
    expect(canConfirm(row)).toBe(false);
    const typed = setRowGrams(row, "14");
    expect(typed.gramsSource).toBe("manual");
    expect(canConfirm(typed)).toBe(true);
  });

  it("works the grams out again for a food picked instead", () => {
    const row = applySuggestion(
      newRow("2 tbsp olive oil"),
      suggestion("2 tbsp olive oil", {})
    );
    const picked = pickCandidate(row, oil);
    expect(picked.status).toBe("confirmed");
    expect(picked.food?.foodName).toBe("Olive oil (Grove)");
    expect(picked.food?.foodId).toBe(oil.foodId);
    // Volume without a matching serving: an estimate, and marked as one.
    expect(picked.gramsSource).toBe("estimate");
    expect(Number(picked.grams)).toBe(30);
  });

  it("keeps grams the person typed when they pick another food", () => {
    const row = setRowGrams(
      applySuggestion(
        newRow("2 eggs"),
        suggestion("2 eggs", { best: egg, candidates: [egg] })
      ),
      "120"
    );
    const picked = pickCandidate(row, oil);
    expect(picked.grams).toBe("120");
    expect(picked.gramsSource).toBe("manual");
  });

  it("sends a confirmed match back to review when its grams are cleared", () => {
    const row = pickCandidate(newRow("2 tbsp olive oil"), oil);
    expect(row.status).toBe("confirmed");
    const cleared = setRowGrams(row, "");
    expect(cleared.status).toBe("review");
    expect(rowsToInput([cleared])[0]?.match).toBeNull();
  });

  it("adds up confirmed and suggested rows, not skipped ones", () => {
    const counted = pickCandidate(newRow("100 g olive oil"), oil);
    const skipped = { ...newRow("salt"), status: "skipped" as const };
    expect(rowsTotals([counted, skipped]).caloriesKcal).toBe(884);
  });

  it("leaves a recipe picked for a count unweighed and not counted", () => {
    const homemade: IngredientCandidate = {
      foodId: "7c1f0f7a-5d2e-4c11-8f3e-9a0b1c2d3e4f",
      name: "Homemade corn tortillas",
      brand: null,
      source: "recipe",
      per100g: per100(365, 9),
      servings: [{ label: "1 serving", gramWeight: 50 }],
    };
    const picked = pickCandidate(newRow("8 small corn tortillas"), homemade);
    expect(picked.status).toBe("review");
    expect(picked.grams).toBe("");
    expect(picked.note).toMatch(/only counted by weight/);
    expect(rowsTotals([picked]).caloriesKcal).toBe(0);
    expect(rowsToInput([picked])[0]?.match).toBeNull();
    // Weighed in the line, it counts.
    const weighed = pickCandidate(newRow("400 g corn tortillas"), homemade);
    expect(weighed).toMatchObject({ status: "confirmed", grams: "400" });
  });

  it("starts an edit from the saved matches", () => {
    const saved: RecipeIngredientView[] = [
      {
        id: "a",
        position: 0,
        text: "100 g olive oil",
        amount: 100,
        amountMax: null,
        unit: "g",
        name: "olive oil",
        matched: true,
        grams: 100,
        gramsSource: "weight",
        macros: per100(884),
        match: {
          foodId: null,
          foodName: "Olive oil",
          foodSource: null,
          per100g: per100(884),
          grams: 100,
          gramsSource: "weight",
        },
      },
      {
        id: "b",
        position: 1,
        text: "Salt to taste",
        amount: null,
        amountMax: null,
        unit: null,
        name: "Salt to taste",
        matched: false,
        grams: null,
        gramsSource: null,
        macros: null,
        match: null,
      },
    ];
    const rows = rowsFromRecipe(saved);
    expect(rows.map((row) => row.status)).toEqual(["confirmed", "skipped"]);
    const input = rowsToInput(rows);
    expect(input[0]?.match?.grams).toBe(100);
    expect(input[1]?.match).toBeNull();
  });

  it("says what saving now does with each open line", () => {
    const row = (status: RowStatus, grams = "100"): IngredientRow => ({
      ...newRow("1 tin chickpeas"),
      status,
      grams,
      food: {
        foodId: null,
        foodName: "Chickpeas",
        foodSource: null,
        per100g: per100(100),
        servings: [],
      },
    });
    const all = [
      row("queued"),
      row("matching"),
      row("failed"),
      row("review", ""),
      row("review"),
      row("confirmed"),
      row("skipped"),
    ];
    expect(savingNotes(all)).toEqual([
      "2 ingredients are still being matched: saving now leaves them out.",
      "1 ingredient couldn't be looked up: saving now leaves it out.",
      "1 ingredient has no grams: saving now leaves it out.",
      "1 suggestion isn't confirmed: it's saved as shown.",
    ]);
    // It agrees with what is sent: a food for the suggestion and the match.
    expect(
      rowsToInput(all).map((ingredient) => ingredient.match !== null)
    ).toEqual([false, false, false, false, true, true, false]);
    expect(savingNotes([row("confirmed"), row("skipped")])).toEqual([]);
  });
});
