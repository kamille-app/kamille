import { describe, expect, it } from "vitest";
import {
  formatAmount,
  formatQuantity,
  guessGrams,
  guessIngredientGrams,
  parseIngredientLine,
  type ServingLike,
  splitIngredientLines,
  unclearAmountNote,
} from "./ingredients";

function read(line: string) {
  const parsed = parseIngredientLine(line);
  return {
    amount: parsed.amount,
    amountMax: parsed.amountMax,
    unit: parsed.unit,
    name: parsed.name,
  };
}

describe("parseIngredientLine", () => {
  it.each([
    ["2 tbsp olive oil", 2, null, "tbsp", "olive oil"],
    ["1 1/2 cups flour", 1.5, null, "cup", "flour"],
    ["1½ cups milk", 1.5, null, "cup", "milk"],
    ["1 ½ cups milk", 1.5, null, "cup", "milk"],
    ["½ onion", 0.5, null, null, "onion"],
    ["1/4 tsp salt", 0.25, null, "tsp", "salt"],
    ["2-3 cloves garlic", 2, 3, "clove", "garlic"],
    ["2 – 3 cloves garlic", 2, 3, "clove", "garlic"],
    ["2 to 3 tbsp water", 2, 3, "tbsp", "water"],
    ["a pinch of salt", 1, null, "pinch", "salt"],
    ["A pinch salt", 1, null, "pinch", "salt"],
    ["400g chopped tomatoes", 400, null, "g", "chopped tomatoes"],
    ["400 g chopped tomatoes", 400, null, "g", "chopped tomatoes"],
    ["1kg potatoes", 1, null, "kg", "potatoes"],
    ["1.5 l stock", 1.5, null, "l", "stock"],
    ["1,5 dl cream", 1.5, null, "dl", "cream"],
    ["3 large eggs", 3, null, null, "large eggs"],
    ["an onion", 1, null, null, "onion"],
    ["half an avocado", 0.5, null, null, "avocado"],
    ["a couple of bay leaves", 2, null, null, "bay leaves"],
    ["2 cups of rice", 2, null, "cup", "rice"],
    ["1 T sugar", 1, null, "tbsp", "sugar"],
    ["1 t baking soda", 1, null, "tsp", "baking soda"],
    ["8 fl oz milk", 8, null, "fl oz", "milk"],
    ["1 lb. ground beef", 1, null, "lb", "ground beef"],
    ["- 2 tbsp honey", 2, null, "tbsp", "honey"],
    ["• 1 lime", 1, null, null, "lime"],
  ])("%s", (line, amount, amountMax, unit, name) => {
    expect(read(line)).toEqual({ amount, amountMax, unit, name });
  });

  it("keeps a line without an amount as it is", () => {
    expect(read("Salt and pepper to taste")).toEqual({
      amount: null,
      amountMax: null,
      unit: null,
      name: "Salt and pepper to taste",
    });
    expect(read("a few sprigs of thyme").amount).toBeNull();
    expect(read("Apple slices").amount).toBeNull();
    expect(read("tomatoes").amount).toBeNull();
  });

  it("does not read the start of a word as a range", () => {
    expect(read("2 tomatoes")).toEqual({
      amount: 2,
      amountMax: null,
      unit: null,
      name: "tomatoes",
    });
  });

  it("drops a range that runs backwards", () => {
    expect(read("3-2 eggs").amountMax).toBeNull();
  });

  it("reads a weight given for each unit", () => {
    const before = parseIngredientLine("1 (400 g) can chickpeas, drained");
    expect(before.unit).toBe("can");
    expect(before.statedWeight).toMatchObject({ grams: 400, per: "unit" });
    expect(before.name).toBe("chickpeas, drained");
    const after = parseIngredientLine("2 cans (14 oz) coconut milk");
    expect(after.unit).toBe("can");
    expect(after.statedWeight?.grams).toBeCloseTo(396.89, 1);
    expect(after.statedWeight?.per).toBe("unit");
    expect(after.name).toBe("coconut milk");
  });

  it("drops a second measure after a slash", () => {
    expect(read("400g/14oz tomatoes")).toEqual({
      amount: 400,
      amountMax: null,
      unit: "g",
      name: "tomatoes",
    });
  });

  it("gives a short search term", () => {
    expect(
      parseIngredientLine("2 large red onions, finely chopped").searchTerm
    ).toBe("red onions");
    expect(
      parseIngredientLine("1 cup (240 ml) whole milk (optional)").searchTerm
    ).toBe("whole milk");
    expect(parseIngredientLine("3 large eggs").size).toBe("large");
  });
});

describe("a long search term", () => {
  it("is cut between characters", () => {
    // A letter outside the first 65,536 takes two code units.
    const start = "a".repeat(99);
    expect(parseIngredientLine(`1 cup ${start}𠮷𠮷`).searchTerm).toBe(start);
  });
});

describe("splitIngredientLines", () => {
  it("drops blanks, bullets and headings", () => {
    expect(
      splitIngredientLines(
        "For the sauce:\n- 2 tbsp soy sauce\n\n  * 1 tsp honey  \n• 1 lime"
      )
    ).toEqual(["2 tbsp soy sauce", "1 tsp honey", "1 lime"]);
  });
});

describe("guessGrams", () => {
  const eggServings = [
    { label: "1 large", gramWeight: 50 },
    { label: "1 medium", gramWeight: 44 },
    { label: "100 g", gramWeight: 100 },
  ];

  it("takes a written weight as it is", () => {
    expect(guessGrams(parseIngredientLine("600 g chicken breast"))).toEqual({
      grams: 600,
      source: "weight",
      note: "Weight from the line",
    });
    expect(guessGrams(parseIngredientLine("1 lb beef"))?.grams).toBe(454);
    expect(
      guessGrams(parseIngredientLine("1 (400 g) can tomatoes"))
    ).toMatchObject({ grams: 400, source: "weight" });
  });

  it("uses the food's serving in the same unit", () => {
    expect(
      guessGrams(parseIngredientLine("2 cups rice"), [
        { label: "1 cup", gramWeight: 185 },
      ])
    ).toMatchObject({ grams: 370, source: "serving" });
    expect(
      guessGrams(parseIngredientLine("3 tbsp butter"), [
        { label: "2 tbsp", gramWeight: 28 },
      ])
    ).toMatchObject({ grams: 42, source: "serving" });
  });

  it("uses the same-size piece for a count", () => {
    expect(
      guessGrams(parseIngredientLine("3 large eggs"), eggServings)
    ).toMatchObject({ grams: 150, source: "serving" });
  });

  it("marks a piece of another size as an estimate", () => {
    expect(guessGrams(parseIngredientLine("2 eggs"), eggServings)).toEqual({
      grams: 88,
      source: "estimate",
      note: 'Estimated from the food\'s "1 medium" serving',
    });
  });

  it("estimates a volume at 1 g per ml when the food has no such serving", () => {
    expect(guessGrams(parseIngredientLine("2 tbsp olive oil"))).toEqual({
      grams: 30,
      source: "estimate",
      note: "Estimated as 1 g per ml",
    });
  });

  it("marks the middle of a range as an estimate", () => {
    expect(guessGrams(parseIngredientLine("200-300 g pasta"))).toMatchObject({
      grams: 250,
      source: "estimate",
    });
  });

  it("estimates a pinch", () => {
    expect(guessGrams(parseIngredientLine("a pinch of salt"))).toMatchObject({
      grams: 0.4,
      source: "estimate",
    });
  });

  it("gives up rather than guess", () => {
    expect(guessGrams(parseIngredientLine("3 cloves garlic"))).toBeNull();
    expect(guessGrams(parseIngredientLine("Salt to taste"))).toBeNull();
    expect(guessGrams(parseIngredientLine("1 lime"), [])).toBeNull();
  });
});

describe("bare counts", () => {
  const grams = (line: string, servings: Array<[string, number]>) =>
    guessGrams(
      parseIngredientLine(line),
      servings.map(([label, gramWeight]) => ({ label, gramWeight }))
    );

  it("never turn a count into servings that don't name a piece", () => {
    expect(grams("8 small corn tortillas", [["1 serving", 50]])).toBeNull();
    expect(grams("2 onions", [["1 container", 150]])).toBeNull();
    expect(grams("3 yogurts", [["1 package", 170]])).toBeNull();
    expect(grams("2 apples", [["1 NLEA serving", 242]])).toBeNull();
  });

  it("use a serving that names a piece: a size, a piece word or the noun", () => {
    expect(grams("2 onions", [["1 medium", 110]])).toMatchObject({
      grams: 220,
      source: "estimate",
    });
    expect(grams("1 lime", [["1 fruit", 67]])).toMatchObject({ grams: 67 });
    expect(grams("2 eggs", [["1 large egg", 50]])).toMatchObject({
      grams: 100,
    });
    expect(
      grams("8 small corn tortillas", [
        ["1 serving", 50],
        ["1 small tortilla", 26],
      ])
    ).toMatchObject({ grams: 208, source: "serving" });
    expect(grams("4 tortillas", [["1 tortilla", 45]])).toMatchObject({
      grams: 180,
    });
  });
});

describe("an amount that can be thousands or decimals", () => {
  const guess = (line: string, servings: ServingLike[] = []) =>
    guessGrams(parseIngredientLine(line), servings);

  it.each([
    ["28.350 g butter", 28],
    ["1.250 kg flour", 1250],
    ["0,125 kg flour", 125],
    ["12,5 g yeast", 13],
    ["1 egg (62,5 g)", 63],
  ])("%s weighs %s g", (line, grams) => {
    expect(guess(line)).toMatchObject({ grams, source: "weight" });
  });

  it.each([
    ["1,200 g potatoes", 1200],
    ["1,200g potatoes", 1200],
    ["12,000 g flour", 12_000],
    ["2 bags (1,200 g each) potatoes", 2400],
    ["1 bag potatoes (1,200 g)", 1200],
    ["2 cups potatoes (1,200 g)", 1200],
    ["2 x 1,200g bags potatoes", 2400],
    // Decimals where the page is from, which nobody can tell.
    ["7,125 g salt", 7125],
    ["12,500 g fresh yeast", 12_500],
  ])("%s weighs %s g, to be checked", (line, grams) => {
    const found = guess(line);
    expect(found).toMatchObject({ grams, source: "estimate" });
    expect(found?.note).toContain("Check the grams.");
  });

  it("shows the whole amount", () => {
    const parsed = parseIngredientLine("1,200 g potatoes");
    expect(parsed).toMatchObject({ amount: 1200, unit: "g", name: "potatoes" });
    expect(formatQuantity(parsed.amount, null, parsed.unit)).toBe("1200 g");
    expect(parseIngredientLine("1,200 ml stock").amount).toBe(1200);
    expect(read("1,200-1,500 g beef")).toMatchObject({
      amount: 1200,
      amountMax: 1500,
    });
    expect(read("800-1,200 g beef")).toMatchObject({
      amount: 800,
      amountMax: 1200,
    });
  });

  it("asks to check the likelier reading in a large unit", () => {
    expect(guess("1,250 kg flour")).toEqual({
      grams: 1250,
      source: "estimate",
      note: "Read as 1.25 kg. Check the grams.",
    });
    expect(guess("1 bag flour (1,250 kg)")).toMatchObject({
      grams: 1250,
      source: "estimate",
    });
    expect(
      guess("1,500 cups flour", [{ label: "1 cup", gramWeight: 120 }])
    ).toMatchObject({ grams: 180, source: "estimate" });
  });

  it.each([
    ["1.500 g Mehl", "Mehl"],
    ["25,000 g flour", "flour"],
    ["1,200 potatoes", "potatoes"],
    ["1,234,500 g flour", "flour"],
  ])("does not count %s", (line, food) => {
    const parsed = parseIngredientLine(line);
    expect(parsed).toMatchObject({ amount: null, unit: null, name: line });
    expect(parsed.searchTerm).toContain(food);
    expect(guess(line, [{ label: "1 medium", gramWeight: 150 }])).toBeNull();
    expect(unclearAmountNote(parsed)).toContain("can be read two ways");
  });
});

describe("guessIngredientGrams", () => {
  const recipe = (servings: Array<[string, number]>) => ({
    source: "recipe",
    servings: servings.map(([label, gramWeight]) => ({ label, gramWeight })),
  });

  it("counts a recipe only by a weight written in the line", () => {
    const servings = recipe([
      ["1 serving", 50],
      ["1 tortilla", 25],
    ]);
    expect(
      guessIngredientGrams(
        parseIngredientLine("8 small corn tortillas"),
        servings
      )
    ).toBeNull();
    expect(
      guessIngredientGrams(parseIngredientLine("2 cups guacamole"), servings)
    ).toBeNull();
    expect(
      guessIngredientGrams(parseIngredientLine("300 g guacamole"), servings)
    ).toMatchObject({ grams: 300, source: "weight" });
    expect(
      guessIngredientGrams(parseIngredientLine("1 can (400 g) chili"), servings)
    ).toMatchObject({ grams: 400, source: "weight" });
  });

  it("keeps the usual guesses for other foods", () => {
    expect(
      guessIngredientGrams(parseIngredientLine("2 cups milk"), {
        source: "usda",
        servings: [{ label: "1 cup", gramWeight: 244 }],
      })
    ).toMatchObject({ grams: 488, source: "serving" });
  });
});

describe("formatAmount and formatQuantity", () => {
  it("writes fractions as a cook reads them", () => {
    expect(formatAmount(1.5, "cup")).toBe("1 ½");
    expect(formatAmount(0.25, "tsp")).toBe("¼");
    expect(formatAmount(2 / 3, "cup")).toBe("⅔");
    expect(formatAmount(3, null)).toBe("3");
    expect(formatAmount(0.7, null)).toBe("0.7");
  });

  it("rounds metric amounts", () => {
    expect(formatAmount(612.4, "g")).toBe("612");
    expect(formatAmount(2.25, "kg")).toBe("2.3");
  });

  it("scales a quantity for another number of servings", () => {
    expect(formatQuantity(2, null, "tbsp", 0.5)).toBe("1 tbsp");
    expect(formatQuantity(1, null, "cup", 1.5)).toBe("1 ½ cups");
    expect(formatQuantity(2, 3, "clove", 2)).toBe("4-6 cloves");
    expect(formatQuantity(600, null, "g", 0.75)).toBe("450 g");
    expect(formatQuantity(null, null, null, 2)).toBe("");
  });
});

/**
 * Made-up lines in the shapes recipe sites write: amount, unit, the grams the
 * line itself gives (null when it gives none) and the words searched.
 */
describe("lines from recipe pages", () => {
  type Row = [
    line: string,
    amount: number | null,
    unit: string | null,
    grams: number | null,
    exact: boolean,
    search: string,
  ];
  const rows: Row[] = [
    // A weight in brackets after a measure is the whole amount.
    ["2 cups (240g) bread flour", 2, "cup", 240, true, "bread flour"],
    ["3 tablespoons (26g) flaky salt", 3, "tbsp", 26, true, "flaky salt"],
    ["3/4 cup (150g) caster sugar", 0.75, "cup", 150, true, "caster sugar"],
    ["1 1/2 teaspoons (3g) fennel seeds", 1.5, "tsp", 3, true, "fennel seeds"],
    ["1 lb (450 g) carrots", 1, "lb", 453.6, true, "carrots"],
    ["8 fl oz (240 ml) cream", 8, "fl oz", null, false, "cream"],
    // For containers and pieces it is each one.
    ["2 cans (400 g) chickpeas", 2, "can", 800, true, "chickpeas"],
    ["2 (400 g) cans butter beans", 2, "can", 800, true, "butter beans"],
    // After a piece word the bracket is usually the total, so a guess.
    ["3 slices (25 g) rye bread", 3, "slice", 25, false, "rye bread"],
    // Words in the bracket win.
    ["2 cans (800 g total) passata", 2, "can", 800, true, "passata"],
    ["2 cups (120 g each) spinach", 2, "cup", 240, true, "spinach"],
    // A bare count: the total, as an estimate when it could be each.
    ["2 duck legs (500 g)", 2, null, 500, false, "duck legs"],
    ["1 aubergine (300 g)", 1, null, 300, true, "aubergine"],
    ["2 duck legs (250 g each)", 2, null, 500, true, "duck legs"],
    // Ranges never give more than the bracket says.
    ["2-3 tbsp (30-45 g) honey", 2, "tbsp", 38, false, "honey"],
    ["2-3 tbsp (30 g) honey", 2, "tbsp", 30, false, "honey"],
    ["2-3 cans (400 g) tomatoes", 2, "can", 1000, false, "tomatoes"],
    // A whole number and a fraction, joined.
    [
      "2 and 1/4 cups (281g) plain flour",
      2.25,
      "cup",
      281,
      true,
      "plain flour",
    ],
    [
      "1 and 1/2 teaspoons potato starch*",
      1.5,
      "tsp",
      null,
      false,
      "potato starch",
    ],
    ["2 & 1/4 cups oat milk", 2.25, "cup", null, false, "oat milk"],
    ["2-1/4 cups rolled oats", 2.25, "cup", null, false, "rolled oats"],
    ["1 and ½ cups rice", 1.5, "cup", null, false, "rice"],
    // "2 x 400g": each one.
    ["2 x 400g tins cherry tomatoes", 2, "tin", 800, true, "cherry tomatoes"],
    ["2 x 400g/14oz cans coconut milk", 2, "can", 800, true, "coconut milk"],
    ["3 x 120g salmon fillets", 3, null, 360, true, "salmon fillets"],
    // An alternative measure inside the bracket.
    [
      "3/4 cup (170g/12 Tbsp) salted butter",
      0.75,
      "cup",
      170,
      true,
      "salted butter",
    ],
    ["1 cup (8 oz / 225 g) ricotta", 1, "cup", 226.8, true, "ricotta"],
    ["1/2 cup (60 ml / 55 g) maple syrup", 0.5, "cup", 55, true, "maple syrup"],
    // A volume in the bracket leaves the name.
    [
      "2 tablespoons (30ml) sunflower oil",
      2,
      "tbsp",
      null,
      false,
      "sunflower oil",
    ],
    [
      "1 quart (900ml) vegetable stock",
      1,
      "quart",
      null,
      false,
      "vegetable stock",
    ],
    // Plugin leftovers and notes stay out of the search words.
    ["2 tsp curry powder ((Note 1))", 2, "tsp", null, false, "curry powder"],
    [
      "1/2 cup natural yoghurt (, thick)",
      0.5,
      "cup",
      null,
      false,
      "natural yoghurt",
    ],
    [
      "1/4 cup extra-finely ground espresso beans",
      0.25,
      "cup",
      null,
      false,
      "espresso beans",
    ],
    ["90g pack smoked ham", 90, "g", 90, true, "smoked ham"],
    ["125g ball burrata torn into pieces", 125, "g", 125, true, "burrata"],
    [
      "2 tbsp rapeseed oil plus extra for the tin",
      2,
      "tbsp",
      null,
      false,
      "rapeseed oil",
    ],
    [
      "3/4 cup packed light or dark muscovado sugar",
      0.75,
      "cup",
      null,
      false,
      "light muscovado sugar",
    ],
    ["1 cup butter or margarine", 1, "cup", null, false, "butter"],
    ["2 whole star anise", 2, null, null, false, "star anise"],
    ["1 cup whole milk", 1, "cup", null, false, "whole milk"],
    ["1 cup plain flour, divided", 1, "cup", null, false, "plain flour"],
    [
      "1/4 cup pure vanilla extract",
      0.25,
      "cup",
      null,
      false,
      "vanilla extract",
    ],
    // A fraction in a bracket is one number, not two choices.
    [
      "3 whole ancho chiles, torn into pieces (about 1/2 ounce)",
      3,
      null,
      14,
      false,
      "ancho chiles",
    ],
    [
      "3 whole ancho chiles, torn into pieces (about 1/8 ounce)",
      3,
      null,
      3.5,
      false,
      "ancho chiles",
    ],
    // "about" before the weight: read it, as a guess.
    ["2 tbsp (about 28 g) butter", 2, "tbsp", 28, false, "butter"],
    ["2 medium onions (about 300g), diced", 2, null, 300, false, "onions"],
    // American cans and packs: the bracket before is each one.
    ["1 (14-ounce) can coconut milk", 1, "can", 396.9, true, "coconut milk"],
    [
      "1 (28-ounce; 794g) can crushed tomatoes",
      1,
      "can",
      793.8,
      true,
      "tomatoes",
    ],
    [
      "2 (15-oz.) cans black beans, drained",
      2,
      "can",
      850,
      true,
      "black beans",
    ],
    [
      "1 (8-ounce) package cream cheese",
      1,
      "pack",
      226.8,
      true,
      "cream cheese",
    ],
    ["4 (6 oz) salmon fillets", 4, null, 680.4, true, "salmon fillets"],
    ["2 (8-ounce) chicken breasts", 2, null, 453.6, true, "chicken breasts"],
    // After a piece word: the total.
    ["2 sticks (226g) butter", 2, "stick", 226, false, "butter"],
    ["4 slices bacon (100g)", 4, "slice", 100, false, "bacon"],
    ["2 scoops (60g) whey protein", 2, "scoop", 60, false, "whey protein"],
    // "or" keeps the first choice unless the first word only describes.
    ["1 cup milk or heavy cream", 1, "cup", null, false, "milk"],
    ["2 cups water or chicken stock", 2, "cup", null, false, "water"],
    ["500 g chicken or turkey mince", 500, "g", 500, true, "chicken mince"],
    ["1 large egg + 1 egg yolk", 1, null, null, false, "egg"],
    // Right before this change, and still right.
    ["2 cups (240g) flour", 2, "cup", 240, true, "flour"],
    ["2 cans (400 g) tomatoes", 2, "can", 800, true, "tomatoes"],
    ["2 (400 g) cans tomatoes", 2, "can", 800, true, "tomatoes"],
    ["2 x 400g tins chopped tomatoes", 2, "tin", 800, true, "tomatoes"],
    [
      "5 pounds (2.3kg) beef short ribs",
      5,
      "lb",
      2268,
      true,
      "beef short ribs",
    ],
    ["1 tablespoon (5.4g) ground coffee", 1, "tbsp", 5.4, true, "coffee"],
    ["20 tablespoons (284g) butter, softened", 20, "tbsp", 284, true, "butter"],
    [
      "1 1/2 tablespoons (9g) whole cumin seeds",
      1.5,
      "tbsp",
      9,
      true,
      "whole cumin seeds",
    ],
    // More lines in the same style.
    [
      "1 (13.5-ounce) can full-fat coconut milk",
      1,
      "can",
      382.7,
      true,
      "full fat coconut milk",
    ],
    [
      "2 (6-ounce) boneless skinless chicken breasts",
      2,
      null,
      340.2,
      true,
      "skinless chicken breasts",
    ],
    [
      "1/2 cup (1 stick; 113g) unsalted butter, melted",
      0.5,
      "cup",
      113,
      true,
      "unsalted butter",
    ],
    ["3 cloves garlic (about 15g), minced", 3, "clove", 15, false, "garlic"],
    [
      "1 pound (450g) ground chicken or turkey",
      1,
      "lb",
      453.6,
      true,
      "ground chicken",
    ],
    ["4 large eggs (200g), at room temperature", 4, null, 200, false, "eggs"],
    ["1 bag (10 oz) baby spinach", 1, "bag", 283, true, "baby spinach"],
    ["2 sprigs fresh rosemary (about 2g)", 2, "sprig", 2, false, "rosemary"],
    [
      "1 1/4 cups (300ml) whole milk, warm",
      1.25,
      "cup",
      null,
      false,
      "whole milk",
    ],
    [
      "6 oz (170g) dark chocolate (70%), chopped",
      6,
      "oz",
      170.1,
      true,
      "dark chocolate",
    ],
    ["1 can sweetcorn ($1.30)", 1, "can", null, false, "sweetcorn"],
  ];

  it.each(rows)("%s", (line, amount, unit, grams, exact, search) => {
    const parsed = parseIngredientLine(line);
    expect(parsed.amount).toBe(amount);
    expect(parsed.unit).toBe(unit);
    expect(parsed.searchTerm).toBe(search);
    const weight = guessGrams(parsed);
    if (grams == null) {
      // Nothing written: only a volume estimate or nothing at all.
      expect(weight?.source ?? "estimate").toBe("estimate");
    } else {
      expect(weight?.grams).toBeCloseTo(grams, 0);
      expect(weight?.source).toBe(exact ? "weight" : "estimate");
    }
  });

  it("keeps the price and notes in the line as shown", () => {
    const parsed = parseIngredientLine("1 can sweetcorn ($1.30)");
    expect(parsed.text).toBe("1 can sweetcorn ($1.30)");
    expect(parsed.searchTerm).not.toContain("1.30");
  });
});
