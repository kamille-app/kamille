import { describe, expect, it } from "vitest";
import type { RecipeImportView } from "@/lib/recipes/import/types";
import {
  draftFromImport,
  draftFromLink,
  photoFile,
  servingsNumber,
  siteNutritionLine,
  yieldSaysMore,
} from "./import-draft";

const view: RecipeImportView = {
  sourceUrl: "https://recipes.example.test/soup",
  host: "recipes.example.test",
  recipe: {
    name: "Bean soup",
    description: "Warm.",
    imageUrl: "https://recipes.example.test/soup.jpg",
    ingredients: ["2 cans black beans", "1 onion"],
    steps: ["Simmer."],
    prepMinutes: 10,
    cookMinutes: null,
    servings: null,
    yieldText: "a big pot",
    siteNutrition: {
      caloriesKcal: 410.4,
      proteinG: 25,
      carbsG: null,
      fatG: null,
      fiberG: null,
      servingSize: null,
    },
    format: "json-ld",
  },
  // A 1×1 WebP.
  photo: {
    dataUrl:
      "data:image/webp;base64,UklGRiQAAABXRUJQVlA4IBgAAAAwAQCdASoBAAEAAwA0JaQAA3AA/vuUAAA=",
    width: 1,
    height: 1,
  },
  duplicates: [{ id: "r1", name: "Bean soup" }],
  isCutShort: true,
};

describe("import drafts", () => {
  it("carries the page's recipe, link, photo and duplicates into the form", () => {
    const draft = draftFromImport(view);
    expect(draft).toMatchObject({
      name: "Bean soup",
      sourceUrl: "https://recipes.example.test/soup",
      ingredients: ["2 cans black beans", "1 onion"],
      steps: ["Simmer."],
      prepMinutes: 10,
      servings: null,
      yieldText: "a big pot",
      host: "recipes.example.test",
      duplicates: [{ id: "r1", name: "Bean soup" }],
      isCutShort: true,
    });
    expect(draft.photo?.type).toBe("image/webp");
    expect(draft.photo?.size).toBeGreaterThan(0);
  });

  it("only turns an image data URL into a photo", () => {
    expect(photoFile("data:text/html;base64,PHA+aGk8L3A+")).toBeNull();
    expect(photoFile("https://recipes.example.test/soup.jpg")).toBeNull();
    expect(photoFile("data:image/png;base64,***")).toBeNull();
  });

  it("fills in only the link for writing it yourself", () => {
    expect(draftFromLink("https://recipes.example.test/soup")).toMatchObject({
      name: "",
      sourceUrl: "https://recipes.example.test/soup",
      ingredients: [],
      servings: 4,
      host: null,
      duplicates: [],
    });
  });

  it("words the site's nutrition as a reference, never as the recipe's", () => {
    expect(siteNutritionLine(view.recipe.siteNutrition)).toBe(
      "The site says 410 kcal · 25g protein per serving"
    );
    expect(
      siteNutritionLine({
        caloriesKcal: 512,
        proteinG: null,
        carbsG: null,
        fatG: null,
        fiberG: null,
        servingSize: null,
      })
    ).toBe("The site says 512 kcal per serving");
    expect(siteNutritionLine(null)).toBeNull();
  });
});

describe("yieldSaysMore", () => {
  it.each([
    ["4 servings", 4, false],
    ["Serves 4", 4, false],
    ["4", 4, false],
    ["Makes 4 portions", 4, false],
    ["4 servings", 6, true],
    ["4 dozen cookies", 4, true],
    ["16 XL cookies or 20 medium", 16, true],
    ["4-6 servings", 4, true],
    ["4 servings", null, true],
    [null, null, true],
    [null, 4, false],
  ] as const)("%s with %s in the field: %s", (text, servings, shown) => {
    expect(yieldSaysMore(text, servings)).toBe(shown);
  });

  it("reads the servings field", () => {
    expect(servingsNumber("4")).toBe(4);
    expect(servingsNumber(" ")).toBeNull();
    expect(servingsNumber("0")).toBeNull();
    expect(servingsNumber("2.5")).toBeNull();
  });
});
