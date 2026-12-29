import { describe, expect, it } from "vitest";
import {
  nutritionRedirect,
  parseHealthTab,
  foodPhotoPath,
  validateHealthSearch,
} from "./page-search";

describe("parseHealthTab", () => {
  it("opens Food first", () => {
    expect(parseHealthTab(undefined)).toBe("food");
    expect(parseHealthTab("")).toBe("food");
    expect(parseHealthTab("nope")).toBe("food");
    expect(parseHealthTab(3)).toBe("food");
  });

  it("knows the five tabs", () => {
    expect(parseHealthTab("food")).toBe("food");
    expect(parseHealthTab("recipes")).toBe("recipes");
    expect(parseHealthTab("strategy")).toBe("strategy");
    expect(parseHealthTab("measurements")).toBe("measurements");
    expect(parseHealthTab("whoop")).toBe("whoop");
  });

  it("opens Measurements for the old Progress tab", () => {
    expect(parseHealthTab("progress")).toBe("measurements");
  });
});

describe("validateHealthSearch", () => {
  it("keeps a real date and the add flag", () => {
    expect(
      validateHealthSearch({ tab: "food", date: "2026-12-09", add: true })
    ).toEqual({ tab: "food", date: "2026-12-09", add: true });
    expect(validateHealthSearch({ add: "true" }).add).toBe(true);
  });

  it("drops a bad date and a false add flag", () => {
    expect(
      validateHealthSearch({ date: "2026-02-30", add: false })
    ).toMatchObject({ tab: "food", date: undefined, add: undefined });
    expect(validateHealthSearch({ date: 20261209 }).date).toBeUndefined();
  });

  it("keeps the Recipes tab's scope and search, and only there", () => {
    expect(
      validateHealthSearch({ tab: "recipes", scope: "friends", q: "soup" })
    ).toMatchObject({ tab: "recipes", scope: "friends", q: "soup" });
    expect(
      validateHealthSearch({ tab: "recipes", scope: "everyone", q: "   " })
    ).toMatchObject({ tab: "recipes", scope: undefined, q: undefined });
    expect(
      validateHealthSearch({ tab: "recipes", q: "x".repeat(300) }).q
    ).toHaveLength(100);
    const food = validateHealthSearch({
      tab: "food",
      scope: "friends",
      q: "a",
    });
    expect(food).not.toHaveProperty("scope");
    expect(food).not.toHaveProperty("q");
  });

  it("keeps the date on every tab", () => {
    expect(
      validateHealthSearch({ tab: "whoop", date: "2026-12-09" })
    ).toMatchObject({ tab: "whoop", date: "2026-12-09" });
  });
});

describe("photo links", () => {
  const a = "0b8a6c3e-1f2a-4b5c-8d9e-0f1a2b3c4d5e";
  const b = "1c9b7d4f-2a3b-4c5d-9e0f-1a2b3c4d5e6f";

  it("builds the Add photo address for a day and its entries", () => {
    expect(foodPhotoPath("2026-12-09", [a, b])).toBe(
      `/dashboard/health?tab=food&date=2026-12-09&photo=${a}%2C${b}`
    );
  });

  it("keeps only entry ids from the address", () => {
    expect(validateHealthSearch({ photo: `${a},${b}` }).photo).toEqual([a, b]);
    expect(validateHealthSearch({ photo: [a, a.toUpperCase()] }).photo).toEqual(
      [a]
    );
    expect(
      validateHealthSearch({ photo: "../admin,<script>" }).photo
    ).toBeUndefined();
    expect(validateHealthSearch({}).photo).toBeUndefined();
  });
});

describe("nutritionRedirect", () => {
  it("sends the log, or no tab, to Food", () => {
    expect(nutritionRedirect({})).toEqual({
      to: "/dashboard/health",
      search: { tab: "food" },
    });
    expect(nutritionRedirect({ tab: "log" })).toEqual({
      to: "/dashboard/health",
      search: { tab: "food" },
    });
  });

  it("keeps date and add", () => {
    expect(
      nutritionRedirect({ tab: "log", date: "2026-12-09", add: true })
    ).toEqual({
      to: "/dashboard/health",
      search: { tab: "food", date: "2026-12-09", add: true },
    });
    expect(nutritionRedirect({ add: "true" })).toEqual({
      to: "/dashboard/health",
      search: { tab: "food", add: true },
    });
  });

  it("sends Strategy to Strategy", () => {
    expect(nutritionRedirect({ tab: "strategy", date: "2026-12-09" })).toEqual({
      to: "/dashboard/health",
      search: { tab: "strategy", date: "2026-12-09" },
    });
  });

  it("sends Foods to My foods", () => {
    expect(nutritionRedirect({ tab: "foods" })).toEqual({
      to: "/dashboard/health/foods",
    });
    expect(
      nutritionRedirect({ tab: "foods", date: "2026-12-09", add: true })
    ).toEqual({ to: "/dashboard/health/foods" });
  });

  it("drops a bad date and an unknown tab", () => {
    expect(nutritionRedirect({ tab: "x", date: "soon" })).toEqual({
      to: "/dashboard/health",
      search: { tab: "food" },
    });
  });
});
