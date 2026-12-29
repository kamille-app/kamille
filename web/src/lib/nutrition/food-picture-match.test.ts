import { describe, expect, it } from "vitest";
import {
  cleanFoodName,
  foodPictureKey,
  foodSearchName,
  listsIngredients,
  looksLikeProduct,
  matchPicture,
  normalizeWords,
  pickPicture,
  shouldLookUpByName,
  type PictureCandidate,
} from "@/lib/nutrition/food-picture-match";
import { parsePictureProduct } from "@/lib/nutrition/providers/open-food-facts";
// Synthetic search results exercise the provider parser without saved API responses.
import fixtures from "@/lib/nutrition/fixtures/off-search-hand-built.json";

function products(body: { products: unknown[] }): PictureCandidate[] {
  return body.products.flatMap((product) => {
    const parsed = parsePictureProduct(product);
    return parsed ? [parsed] : [];
  });
}

function pick(name: string, body: { products: unknown[] }) {
  return pickPicture(foodSearchName(name), products(body))?.code ?? null;
}

it("cuts names between characters", () => {
  const long = (length: number) => "a".repeat(length);
  expect(cleanFoodName(`${long(119)}🍲`)).toBe(long(119));
  expect(foodSearchName(long(114), "b🍲 cd")).toBe(`b🍲 cd ${long(113)}`);
  expect(foodSearchName(`${long(100)}🍲`, long(18))).toBe(
    `${long(18)} ${long(100)}`
  );
  expect(
    parsePictureProduct({
      code: "12345678",
      product_name: `${long(199)}🍲`,
      brands: `${long(79)}🍲`,
    })
  ).toMatchObject({ name: long(199), brands: [long(79)] });
});

describe("cleanFoodName", () => {
  it.each([
    ["Celsius Astro Vibe", "Celsius Astro Vibe"],
    [
      "IZZE Sparkling Cherry Lime (8.4 fl oz can)",
      "IZZE Sparkling Cherry Lime",
    ],
    [
      "IZZE sparkling juice, 8.4 fl oz (cherry lime)",
      "IZZE sparkling juice cherry lime",
    ],
    ["IZZE sparkling juice (1 can)", "IZZE sparkling juice"],
    ["Limonati by Borjomi (330 mL can)", "Limonati by Borjomi"],
    [
      "Fairlife Core Power Elite 42g Strawberry",
      "Fairlife Core Power Elite 42g Strawberry",
    ],
    [
      "Kirkland Italian-Style Beef Meatballs (10)",
      "Kirkland Italian-Style Beef Meatballs",
    ],
    ["Light string cheese (2 sticks)", "Light string cheese"],
    ["3 hard-boiled eggs", "hard-boiled eggs"],
    ["2% milk (1/2 cup, in coffee)", "2% milk"],
    ["Skim cappuccino (12 oz)", "Skim cappuccino"],
    ["Celsius Astro Vibe 12 fl oz", "Celsius Astro Vibe"],
    ["2x Celsius lemon lime", "Celsius lemon lime"],
    ["7UP", "7UP"],
    ["12 oz Celsius Astro Vibe", "Celsius Astro Vibe"],
    // Amounts that are guesses, fractions, and words about the amount.
    ["Skim cappuccino (~12 oz)", "Skim cappuccino"],
    ["Cherry tomatoes (10, ~170 g)", "Cherry tomatoes"],
    ["Fresh mozzarella (1/3 pack, ~151 g)", "Fresh mozzarella"],
    [
      "Oikos Triple Zero plain (level cup, ~227 g / 1.33 servings)",
      "Oikos Triple Zero plain",
    ],
    [
      "Store brand chicken breast cutlets (whole 0.97 lb pack, ~440 g raw)",
      "Store brand chicken breast cutlets",
    ],
    [
      "Deli turkey, thin sliced (1/3 of 1 lb pack, ~151 g)",
      "Deli turkey thin sliced",
    ],
    ["Chicken breast, cooked, 2 breasts (~344 g)", "Chicken breast cooked"],
    ["Rice (about 1 cup, cooked)", "Rice"],
    ["Greek yogurt (≈200 g)", "Greek yogurt"],
    ["Granola (approx. 40 g)", "Granola"],
    ["Pasta (est. 90 g dry)", "Pasta"],
    ["~12 oz Celsius Astro Vibe", "Celsius Astro Vibe"],
    // A flavour stays, wherever it is.
    [
      "IZZE sparkling juice (cherry lime, 8.4 fl oz)",
      "IZZE sparkling juice cherry lime",
    ],
    ["Celsius, Sparkling Lemon Lime (1 can)", "Celsius Sparkling Lemon Lime"],
    // Other scripts are names too.
    ["Грузинский лимонад (0,5 л)", "Грузинский лимонад"],
    ["Лимонад тархун (330 ml)", "Лимонад тархун"],
  ])("%s -> %s", (raw, cleaned) => {
    expect(cleanFoodName(raw)).toBe(cleaned);
  });
});

describe("foodPictureKey", () => {
  it("gives one food one key across case, punctuation and portion", () => {
    expect(foodPictureKey("IZZE Sparkling Cherry Lime (8.4 fl oz can)")).toBe(
      "izze sparkling cherry lime"
    );
    expect(foodPictureKey("izze sparkling cherry lime")).toBe(
      foodPictureKey("IZZE Sparkling Cherry Lime (8.4 fl oz can)")
    );
    expect(foodPictureKey("Celsius Lemon-Lime")).toBe(
      foodPictureKey("celsius lemon lime")
    );
  });

  it("never merges different words", () => {
    expect(
      foodPictureKey("IZZE sparkling juice, 8.4 fl oz (cherry lime)")
    ).not.toBe(foodPictureKey("IZZE Sparkling Cherry Lime"));
    expect(foodPictureKey("Celsius Astro Vibe")).not.toBe(
      foodPictureKey("Celsius Fantasy Vibe")
    );
    expect(foodPictureKey("Fairlife Core Power Elite 42g Strawberry")).not.toBe(
      foodPictureKey("Fairlife Core Power Elite 26g Strawberry")
    );
  });

  it("keeps the letters of every script", () => {
    for (const name of ["Гречка с молоком", "抹茶ラテ", "Φρέντο εσπρέσο"]) {
      const key = foodPictureKey(name);
      expect(key, name).not.toBe("");
      expect(normalizeWords(key)).toBe(key);
    }
    expect(foodPictureKey("Гречка с молоком")).toBe("гречка с молоком");
    expect(foodPictureKey("Тархун")).not.toBe(foodPictureKey("Мандарин"));
    // Accents are dropped from Latin letters only.
    expect(foodPictureKey("Crème brûlée")).toBe("creme brulee");
    expect(foodPictureKey("Йогурт")).toBe("йогурт");
    expect(foodPictureKey("ガム")).toBe("ガム");
  });

  it("never cuts a character in half", () => {
    const key = foodPictureKey("𠀋".repeat(200));
    expect(key.length).toBeLessThanOrEqual(160);
    expect(normalizeWords(key)).toBe(key);
  });

  it("puts a food's brand in front when the name lacks it", () => {
    expect(foodSearchName("Sparkling Cherry Lime", "IZZE")).toBe(
      "IZZE Sparkling Cherry Lime"
    );
    expect(foodSearchName("IZZE Sparkling Cherry Lime", "Izze")).toBe(
      "IZZE Sparkling Cherry Lime"
    );
    expect(foodPictureKey("Sparkling Cherry Lime", "IZZE")).toBe(
      foodPictureKey("IZZE Sparkling Cherry Lime")
    );
  });
});

describe("looksLikeProduct", () => {
  it.each([
    "Celsius Astro Vibe",
    "Celsius lemon lime",
    "IZZE sparkling juice",
    "Limonati by Borjomi",
    "Kirkland Italian-Style Beef Meatballs",
    "Fairlife Core Power Elite 42g Strawberry",
  ])("searches for %s", (name) => {
    expect(looksLikeProduct(cleanFoodName(name))).toBe(true);
  });

  it.each([
    "3 hard-boiled eggs",
    "2% milk (1/2 cup, in coffee)",
    "Skim cappuccino (12 oz)",
    "Light string cheese (2 sticks)",
    "Quick add",
    "Grilled chicken breast",
    "Cherry tomatoes (10, ~170 g)",
    "Chocolate cookie",
    "Orange juice with pulp",
    "egg white frittatas",
    "Fresh mozzarella (1/3 pack, ~151 g)",
  ])("does not send %s", (name) => {
    expect(looksLikeProduct(cleanFoodName(name))).toBe(false);
    expect(shouldLookUpByName(name)).toBe(false);
  });
});

describe("listsIngredients", () => {
  it.each([
    "Chicken & egg scramble (1 chicken breast, 2 eggs, spinach)",
    "Veggie stir-fry (olive oil, broccoli, peppers, soy sauce)",
    "Oats + blueberries + whey mix",
    "Eggs, toast, Kerrygold butter",
    "Yogurt bowl, 1 cup Oikos yogurt, 2 tbsp granola",
  ])("knows %s lists a meal's ingredients", (name) => {
    expect(listsIngredients(name)).toBe(true);
    expect(shouldLookUpByName(name)).toBe(false);
  });

  it.each([
    "IZZE sparkling juice, 8.4 fl oz (cherry lime)",
    "Kirkland Signature, Italian Style Beef Meatballs",
    "Celsius, Sparkling, Lemon Lime",
    "Oikos Triple Zero plain (level cup, ~227 g / 1.33 servings)",
    "Fairlife Core Power Elite 42g Strawberry",
    "Ben & Jerry's Half Baked",
  ])("still sends the branded %s", (name) => {
    expect(listsIngredients(name)).toBe(false);
    expect(shouldLookUpByName(name)).toBe(true);
  });
});

describe("pickPicture", () => {
  const { dawn, dusk, citrus, berry, orchard } = fixtures;

  it("skips a flavoured edition and keeps the first exact match", () => {
    const candidates = products(dawn);
    expect(matchPicture("Fizzlet Dawn Glow", candidates[0]!)).toBeNull();
    expect(pickPicture("Fizzlet Dawn Glow", candidates)).toMatchObject({
      code: "1002",
      imageUrl: "https://images.openfoodfacts.org/test/1002-full.jpg",
    });
  });

  it("skips products without a picture", () => {
    const unpictured = products(dawn).filter((p) => p.code === "1003");
    expect(unpictured).toHaveLength(1);
    expect(pickPicture("Fizzlet Dawn Glow", unpictured)).toBeNull();
  });

  it("uses a small picture when available and never takes another flavour or brand", () => {
    expect(pickPicture("Fizzlet Dusk Glow", products(dusk))).toMatchObject({
      code: "2001",
      imageUrl: "https://images.openfoodfacts.org/test/2001-small.jpg",
    });
    expect(pick("Fizzlet Dusk Glow Orange", dusk)).toBeNull();
    expect(pick("Fizzlet Dawn Glow", dusk)).toBeNull();
    expect(pick("Fizzlet Dusk Glow", dawn)).toBeNull();
    expect(pick("Fizzlet Sparkling Grapefruit Lime", citrus)).toBe("3001");
    expect(pick("Fizzlet grapefruit lime", citrus)).toBe("3001");
    expect(pick("Fizzlet Sparkling Cherry Lime", citrus)).toBeNull();
  });

  it("matches the same flavour across portion and punctuation changes", () => {
    expect(pick("Bubblin Sparkling Berry Lime (8.4 fl oz can)", berry)).toBe(
      "4001"
    );
    expect(pick("Bubblin sparkling juice, 8.4 fl oz (berry lime)", berry)).toBe(
      "4001"
    );
    expect(pick("Bubblin Sparkling Clementine", berry)).toBeNull();
  });

  it("gives no picture when the entry names no flavour", () => {
    expect(pick("Bubblin sparkling juice (1 can)", berry)).toBeNull();
    expect(pick("Fizzlet", dawn)).toBeNull();
  });

  it("refuses every flavour when only the product line and brand are named", () => {
    const candidates = products(orchard);
    expect(candidates).toHaveLength(4);
    const name = foodSearchName("Зоринка by Orchardly (330 mL can)");
    for (const candidate of candidates) {
      expect(matchPicture(name, candidate), candidate.name).toBeNull();
    }
    expect(pickPicture(name, candidates)).toBeNull();
  });

  it("counts a product word in any script against the match", () => {
    const candidates = products(orchard);
    const byCode = (code: string) =>
      candidates.find((candidate) => candidate.code === code)!;
    const short = "Orchardly Зоринка мята";
    const long = "Orchardly Садовый напиток Зоринка мята";
    expect(pick(short, orchard)).toBe("5002");
    expect(matchPicture(short, byCode("5004"))).toBeNull();
    expect(pick(long, orchard)).toBe("5004");
    expect(pick("Orchardly Pear Зоринка", orchard)).toBe("5003");
    expect(matchPicture(long, byCode("5001"))).toBeNull();
  });

  it("requires the size an entry names", () => {
    const body = fixtures["fairlife core power elite 42g strawberry"];
    expect(pick("Fairlife Core Power Elite 42g Strawberry", body)).toBe("6002");
    expect(pick("Fairlife Core Power Elite 26g Strawberry", body)).toBeNull();
  });

  it("knows a brand by its usual name", () => {
    expect(
      pick(
        "Kirkland Italian-Style Beef Meatballs (10)",
        fixtures["kirkland italian style beef meatballs"]
      )
    ).toBe("7001");
  });

  it("requires the brand in the entry", () => {
    expect(pick("Dawn Glow", dawn), "a name without the brand").toBeNull();
    expect(pick("Sparkling Berry Lime", berry)).toBeNull();
  });

  it("prefers the closest name among equal matches", () => {
    const candidates: PictureCandidate[] = [
      {
        code: "1",
        name: "Dawn Glow Sparkling Energy Drink",
        brands: ["Fizzlet"],
        imageUrl: "https://images.openfoodfacts.org/a.jpg",
      },
      {
        code: "2",
        name: "Dawn Glow",
        brands: ["Fizzlet"],
        imageUrl: "https://images.openfoodfacts.org/b.jpg",
      },
    ];
    expect(pickPicture("Fizzlet Dawn Glow", candidates)?.code).toBe("2");
    expect(
      matchPicture("Fizzlet Dawn Glow", candidates[0]!)?.distance
    ).toBeGreaterThan(
      matchPicture("Fizzlet Dawn Glow", candidates[1]!)!.distance
    );
  });

  it("ignores pictures that are not on the Open Food Facts image host", () => {
    const parsed = parsePictureProduct({
      code: "1002",
      brands: "Fizzlet",
      product_name: "Dawn Glow",
      image_front_url: "https://evil.example/dawn.jpg",
    });
    expect(parsed?.imageUrl).toBeNull();
  });
});
