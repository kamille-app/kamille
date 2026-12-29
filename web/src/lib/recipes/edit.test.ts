import { describe, expect, it } from "vitest";
import {
  applyStepChanges,
  planIngredientChanges,
  RecipeEditError,
} from "@/lib/recipes/edit";

const lines = [
  { id: "a", text: "600 g chicken thighs" },
  { id: "b", text: "2 tbsp olive oil" },
  { id: "c", text: "1 lemon" },
];

function shape(
  plan: ReturnType<typeof planIngredientChanges<(typeof lines)[number]>>
) {
  return plan.map((item) =>
    item.kind === "add"
      ? `+${item.change.text}`
      : item.kind === "change"
        ? `~${item.line.id}`
        : item.line.id
  );
}

describe("planIngredientChanges", () => {
  it("keeps every line not named, in its place", () => {
    expect(shape(planIngredientChanges(lines, []))).toEqual(["a", "b", "c"]);
    expect(
      shape(
        planIngredientChanges(lines, [{ action: "change", id: "b", grams: 40 }])
      )
    ).toEqual(["a", "~b", "c"]);
  });

  it("adds after a line or at the end, and removes by id, whatever the order of the changes", () => {
    const plan = planIngredientChanges(lines, [
      { action: "add", text: "salt" },
      { action: "remove", id: "a" },
      { action: "add", text: "200 g rice", after: "a" },
      { action: "add", text: "1 onion", after: "b" },
      { action: "add", text: "pepper" },
    ]);
    expect(shape(plan)).toEqual([
      "+200 g rice",
      "b",
      "+1 onion",
      "c",
      "+salt",
      "+pepper",
    ]);
  });

  it("refuses unknown ids, a line named twice, and empty changes", () => {
    expect(() =>
      planIngredientChanges(lines, [{ action: "remove", id: "zzz" }])
    ).toThrow(/not in this recipe. Use the line ids from get_recipe/);
    expect(() =>
      planIngredientChanges(lines, [{ action: "add", text: "x", after: "zzz" }])
    ).toThrow(RecipeEditError);
    expect(() =>
      planIngredientChanges(lines, [
        { action: "change", id: "a", text: "700 g chicken thighs" },
        { action: "remove", id: "a" },
      ])
    ).toThrow(/more than once/);
    expect(() =>
      planIngredientChanges(lines, [{ action: "change", id: "a" }])
    ).toThrow(/needs a new text, foodId or grams/);
    expect(() => planIngredientChanges(lines, [{ action: "remove" }])).toThrow(
      /pass its id/
    );
    expect(() => planIngredientChanges(lines, [{ action: "add" }])).toThrow(
      /needs its text/
    );
  });
});

describe("applyStepChanges", () => {
  const steps = ["Heat the oven.", "Toss everything.", "Roast 40 minutes."];

  it("changes one step and keeps the others", () => {
    expect(
      applyStepChanges(steps, [
        { action: "change", number: 3, text: "Roast 45 minutes." },
      ])
    ).toEqual(["Heat the oven.", "Toss everything.", "Roast 45 minutes."]);
  });

  it("reads every number as the steps were listed, whatever the order", () => {
    expect(
      applyStepChanges(steps, [
        { action: "remove", number: 1 },
        { action: "change", number: 2, text: "Toss with the oil." },
        { action: "add", after: 0, text: "Line a tray." },
        { action: "add", after: 2, text: "Shake the tray." },
        { action: "add", text: "Rest 5 minutes." },
      ])
    ).toEqual([
      "Line a tray.",
      "Toss with the oil.",
      "Shake the tray.",
      "Roast 40 minutes.",
      "Rest 5 minutes.",
    ]);
  });

  it("refuses a step that isn't there, a step named twice, and a change without text", () => {
    expect(() =>
      applyStepChanges(steps, [{ action: "change", number: 4, text: "x" }])
    ).toThrow(/There is no step 4: this recipe has steps 1 to 3/);
    expect(() =>
      applyStepChanges(steps, [{ action: "add", after: 5, text: "x" }])
    ).toThrow(/no step 5/);
    expect(() =>
      applyStepChanges(steps, [
        { action: "remove", number: 2 },
        { action: "change", number: 2, text: "x" },
      ])
    ).toThrow(/more than once/);
    expect(() =>
      applyStepChanges(steps, [{ action: "change", number: 1 }])
    ).toThrow(/needs its new text/);
    expect(() =>
      applyStepChanges([], [{ action: "remove", number: 1 }])
    ).toThrow(/no steps yet/);
    expect(applyStepChanges([], [{ action: "add", text: "Mix." }])).toEqual([
      "Mix.",
    ]);
  });
});
