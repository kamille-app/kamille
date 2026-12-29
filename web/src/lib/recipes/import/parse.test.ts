import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import * as parser from "./parse";
import { pageBudget } from "./scan";
import * as plain from "./text";

const { findRecipeInHtml, IMPORT_LIMITS, parseJsonLd, tidyIngredientLine } =
  parser;
const { decodeEntities } = plain;
const budget = pageBudget(Infinity);
const parseDurationMinutes = (value: unknown) =>
  parser.parseDurationMinutes(value, budget);
const parseYield = (value: unknown) => parser.parseYield(value, budget);
const readImage = (value: unknown, base: string) =>
  parser.readImage(value, base, budget);
const readNutrition = (value: unknown) => parser.readNutrition(value, budget);
const readSteps = (value: unknown) => parser.readSteps(value, budget);
const readTimes = (node: Parameters<typeof parser.readTimes>[0]) =>
  parser.readTimes(node, budget);
const cleanLine = (value: unknown) => plain.cleanLine(value, budget);
const htmlToText = (value: string) => plain.htmlToText(value, budget);

const page = (name: string) =>
  readFileSync(join(__dirname, "fixtures", name), "utf8");

/** A page with these JSON-LD blocks, "</" escaped as sites do. */
function ldPage(...blocks: string[]): string {
  return `<!doctype html><html><head><title>Fallback title</title>${blocks
    .map(
      (block) =>
        `<script type="application/ld+json">${block.replaceAll("</", "<\\/")}</script>`
    )
    .join("")}</head><body></body></html>`;
}

const BASE = "https://recipes.example.test/dish/";

describe("findRecipeInHtml: JSON-LD shapes", () => {
  it("reads a Recipe inside @graph, with sections, a list of images and nutrition", () => {
    const recipe = findRecipeInHtml(page("graph.html"), BASE);
    expect(recipe).toMatchObject({
      name: "Lemon Herb Chicken Traybake",
      description:
        "Crispy chicken thighs, potatoes & lemon on one tray. Weeknight easy.",
      imageUrl: "https://recipes.example.test/media/traybake-1x1.jpg",
      prepMinutes: 15,
      cookMinutes: 40,
      servings: 4,
      yieldText: "4 servings",
      format: "json-ld",
    });
    expect(recipe?.ingredients).toEqual([
      "600 g chicken thighs",
      "500 g baby potatoes, halved",
      "2 tbsp olive oil",
      "1 lemon",
      "3 cloves garlic",
      "1 tsp dried oregano",
      "Salt & pepper to taste",
    ]);
    expect(recipe?.steps).toEqual([
      "Prepare: Heat the oven to 200°C.",
      "Toss the potatoes with half the oil and spread on a tray.",
      "Roast: Add the chicken, lemon wedges, garlic and oregano. Drizzle with the rest of the oil.",
      "Roast for 40 minutes, until golden.",
    ]);
    expect(recipe?.siteNutrition).toEqual({
      caloriesKcal: 512,
      proteinG: 38,
      carbsG: 27,
      fatG: 26,
      fiberG: null,
      servingSize: "1 plate",
    });
  });

  it("reads a top-level array, a relative image, a list of strings and a total time only", () => {
    const recipe = findRecipeInHtml(
      page("array.html"),
      "https://bakes.example.test/muffins"
    );
    expect(recipe).toMatchObject({
      name: "Banana Oat Muffins",
      imageUrl: "https://bakes.example.test/img/muffins.jpg",
      servings: 12,
      yieldText: "Makes 12 muffins",
      prepMinutes: null,
      cookMinutes: 60,
      siteNutrition: null,
    });
    expect(recipe?.steps).toHaveLength(3);
    expect(recipe?.ingredients).toHaveLength(6);
  });

  it("skips a broken block and repairs a commented one with raw line breaks and trailing commas", () => {
    const recipe = findRecipeInHtml(
      page("broken.html"),
      "https://soup.example.test/"
    );
    expect(recipe).toMatchObject({
      name: "Smoky Black Bean Soup",
      description: "A pantry soup with a little heat. Ready in under an hour.",
      imageUrl: "https://soup.example.test/bean-soup.jpg",
      servings: 6,
      prepMinutes: 10,
      cookMinutes: 35,
    });
    expect(recipe?.ingredients).toEqual([
      "2 cans black beans",
      "1 onion, diced",
      "1 tsp smoked paprika",
      "1 l vegetable stock",
    ]);
    // 1,050 kJ is about 251 kcal.
    expect(recipe?.siteNutrition?.caloriesKcal).toBe(251);
  });

  it("reads a single object whose @type is a list, with a schema.org URL type", () => {
    const recipe = findRecipeInHtml(
      ldPage(
        JSON.stringify({
          "@context": "http://schema.org",
          "@type": ["NewsArticle", "http://schema.org/Recipe"],
          name: "Quick &amp; Easy Flatbreads",
          recipeIngredient: "250 g flour\n150 g yogurt\n<p>1 pinch salt</p>",
          recipeInstructions:
            "<p>Mix everything.</p><p>Knead for 2 minutes.</p><ol><li>Roll out.</li><li>Cook in a hot pan.</li></ol>",
          recipeYield: 4,
        })
      ),
      BASE
    );
    expect(recipe?.name).toBe("Quick & Easy Flatbreads");
    expect(recipe?.ingredients).toEqual([
      "250 g flour",
      "150 g yogurt",
      "1 pinch salt",
    ]);
    expect(recipe?.steps).toEqual([
      "Mix everything.",
      "Knead for 2 minutes.",
      "Roll out.",
      "Cook in a hot pan.",
    ]);
    expect(recipe?.servings).toBe(4);
  });

  it("finds a Recipe nested under a WebPage's mainEntity, across several blocks", () => {
    const recipe = findRecipeInHtml(
      ldPage(
        JSON.stringify({ "@type": "WebSite", name: "Site" }),
        JSON.stringify({
          "@type": "WebPage",
          mainEntity: {
            "@type": "Recipe",
            name: "Nested Rice Bowl",
            recipeIngredient: ["1 cup rice"],
            recipeInstructions: [
              { "@type": "HowToStep", name: "Cook the rice." },
            ],
          },
        })
      ),
      BASE
    );
    expect(recipe?.name).toBe("Nested Rice Bowl");
    expect(recipe?.steps).toEqual(["Cook the rice."]);
  });

  it("prefers the fullest recipe when a page has several", () => {
    const recipe = findRecipeInHtml(
      ldPage(
        JSON.stringify({
          "@type": "Recipe",
          name: "Teaser",
          recipeIngredient: ["1 egg"],
        }),
        JSON.stringify({
          "@type": "Recipe",
          name: "Full omelette",
          recipeIngredient: ["2 eggs", "10 g butter", "1 pinch salt"],
          recipeInstructions: ["Beat.", "Cook."],
        })
      ),
      BASE
    );
    expect(recipe?.name).toBe("Full omelette");
  });

  it("falls back to the page title when the recipe has no name", () => {
    const recipe = findRecipeInHtml(
      ldPage(
        JSON.stringify({ "@type": "Recipe", recipeIngredient: ["1 egg"] })
      ),
      BASE
    );
    expect(recipe?.name).toBe("Fallback title");
  });

  it("finds nothing on a page without a recipe, or with a recipe that has no lines", () => {
    expect(findRecipeInHtml(page("no-recipe.html"), BASE)).toBeNull();
    expect(
      findRecipeInHtml(
        ldPage(JSON.stringify({ "@type": "Recipe", name: "Empty" })),
        BASE
      )
    ).toBeNull();
    expect(findRecipeInHtml("", BASE)).toBeNull();
  });
});

describe("findRecipeInHtml: microdata", () => {
  it("reads a microdata recipe with nested steps and nutrition, ignoring other items' names", () => {
    const recipe = findRecipeInHtml(
      page("microdata.html"),
      "https://family.example.test/pasta"
    );
    expect(recipe).toMatchObject({
      name: "Tomato Butter Pasta",
      description: "Four ingredients, twenty minutes.",
      imageUrl: "https://family.example.test/photos/tomato-pasta.jpg",
      prepMinutes: 5,
      cookMinutes: 15,
      servings: 2,
      format: "microdata",
    });
    expect(recipe?.ingredients).toEqual([
      "200 g spaghetti",
      "400 g tinned tomatoes",
      "40 g butter",
      "1 onion, halved",
    ]);
    expect(recipe?.steps).toEqual([
      "Simmer the tomatoes, butter and onion for 15 minutes.",
      "Cook the spaghetti and toss it with the sauce.",
    ]);
    expect(recipe?.siteNutrition?.caloriesKcal).toBe(620);
  });

  it("uses JSON-LD over microdata when a page has both", () => {
    const html = page("microdata.html").replace(
      "</head>",
      `<script type="application/ld+json">${JSON.stringify({
        "@type": "Recipe",
        name: "From JSON-LD",
        recipeIngredient: ["1 egg"],
      })}</script></head>`
    );
    expect(findRecipeInHtml(html, BASE)?.format).toBe("json-ld");
  });
});

describe("times and yields", () => {
  it.each([
    ["PT30M", 30],
    ["PT1H30M", 90],
    ["pt90m", 90],
    ["P0DT1H5M", 65],
    ["PT1H30M0S", 90],
    ["PT0.5H", 30],
    ["PT45S", 1],
    ["P1DT2H", 1560],
    ["PT2H ", 120],
    ["45", 45],
    [25, 25],
    ["1 hour 15 mins", 75],
    ["20 minutes", 20],
    ["1h30", 90],
    [["PT10M", "PT20M"], 10],
  ])("reads %j as %d minutes", (value, minutes) => {
    expect(parseDurationMinutes(value)).toBe(minutes);
  });

  it.each([
    ["PT0M"],
    ["PT"],
    ["P1M"],
    ["P1Y"],
    ["P8D"],
    ["soon"],
    [""],
    [null],
    [-5],
    [{ value: "PT10M" }],
  ])("reads %j as no time", (value) => {
    expect(parseDurationMinutes(value)).toBeNull();
  });

  it("splits a total time into prep and cook when one is missing", () => {
    expect(readTimes({ totalTime: "PT50M" })).toEqual({
      prepMinutes: null,
      cookMinutes: 50,
    });
    expect(readTimes({ prepTime: "PT10M", totalTime: "PT50M" })).toEqual({
      prepMinutes: 10,
      cookMinutes: 40,
    });
    expect(readTimes({ cookTime: "PT30M", totalTime: "PT45M" })).toEqual({
      prepMinutes: 15,
      cookMinutes: 30,
    });
    expect(
      readTimes({ prepTime: "PT10M", cookTime: "PT20M", totalTime: "PT2H" })
    ).toEqual({ prepMinutes: 10, cookMinutes: 20 });
  });

  it.each([
    [4, 4, "4"],
    ["4", 4, "4"],
    ["4 servings", 4, "4 servings"],
    ["Serves 4-6", 4, "Serves 4-6"],
    ["Makes 12", 12, "Makes 12"],
    ["Makes 12 cookies", 12, "Makes 12 cookies"],
    [["6", "6 servings"], 6, "6 servings"],
    [["1 loaf", "10 slices"], 1, "1 loaf"],
    [["12 cookies", "Serves 6"], 6, "12 cookies"],
    ["2.5", 3, "2.5"],
    ["1 (9-inch) pie", 1, "1 (9-inch) pie"],
  ])("reads the yield %j as %d servings", (value, servings, text) => {
    expect(parseYield(value)).toEqual({ servings, text });
  });

  it("leaves servings empty when the yield has no number or is more than Kamille takes", () => {
    expect(parseYield("a big pot")).toEqual({
      servings: null,
      text: "a big pot",
    });
    expect(parseYield("Makes 120 cookies")).toEqual({
      servings: null,
      text: "Makes 120 cookies",
    });
    expect(parseYield("0")).toEqual({ servings: null, text: "0" });
    expect(parseYield(undefined)).toEqual({ servings: null, text: null });
    expect(parseYield([])).toEqual({ servings: null, text: null });
  });
});

describe("images, nutrition and steps", () => {
  it("reads an image from a string, a list or an ImageObject, and only http(s)", () => {
    expect(readImage("photo.jpg", BASE)).toBe(
      "https://recipes.example.test/dish/photo.jpg"
    );
    expect(
      readImage(
        [
          {
            "@type": "ImageObject",
            contentUrl: "https://cdn.example.test/a.webp",
          },
        ],
        BASE
      )
    ).toBe("https://cdn.example.test/a.webp");
    expect(readImage({ url: ["//cdn.example.test/b.jpg"] }, BASE)).toBe(
      "https://cdn.example.test/b.jpg"
    );
    expect(readImage("javascript:alert(1)", BASE)).toBeNull();
    expect(readImage("data:image/png;base64,AAAA", BASE)).toBeNull();
    expect(
      readImage("https://user:pass@cdn.example.test/c.jpg", BASE)
    ).toBeNull();
    expect(readImage(42, BASE)).toBeNull();
  });

  it("reads site nutrition in kcal, kJ, mg and with thousands separators", () => {
    expect(
      readNutrition({
        calories: "1,200 calories",
        proteinContent: "500 mg",
        fatContent: "12.5g",
      })
    ).toMatchObject({ caloriesKcal: 1200, proteinG: 0.5, fatG: 12.5 });
    expect(readNutrition({ calories: 410 })?.caloriesKcal).toBe(410);
    expect(readNutrition({ calories: "99999 kcal" })).toBeNull();
    expect(readNutrition({ servingSize: "1 bowl" })).toBeNull();
    // Cut at 80, and never inside an emoji.
    expect(
      readNutrition({ calories: 1, servingSize: `${"a".repeat(79)}🍲` })
        ?.servingSize
    ).toBe("a".repeat(79));
    expect(readNutrition("410")).toBeNull();
  });

  it("splits numbered text into steps and drops repeated numbers", () => {
    expect(
      readSteps("1. Mix the dry things. 2. Add the milk. 3. Bake.")
    ).toEqual(["Mix the dry things.", "Add the milk.", "Bake."]);
    expect(readSteps(["Step 1: Boil.", "2) Drain.", "Drain."])).toEqual([
      "Boil.",
      "Drain.",
    ]);
    expect(readSteps("Cook for 1. 5 hours.")).toEqual(["Cook for 1. 5 hours."]);
  });

  it("uses a step's text over its name, and its name when it has no text", () => {
    expect(
      readSteps([
        { "@type": "HowToStep", name: "Short", text: "The whole step." },
        { "@type": "HowToStep", name: "Only a name" },
        {
          "@type": "HowToStep",
          itemListElement: [
            { "@type": "HowToDirection", text: "Nested direction." },
          ],
        },
      ])
    ).toEqual(["The whole step.", "Only a name", "Nested direction."]);
  });

  it("doesn't prefix the steps of a single section with its name", () => {
    expect(
      readSteps([
        {
          "@type": "HowToSection",
          name: "Instructions",
          itemListElement: [{ text: "One." }, { text: "Two." }],
        },
      ])
    ).toEqual(["One.", "Two."]);
  });
});

describe("hostile pages", () => {
  it("strips tags, scripts, entities and direction overrides from every field", () => {
    const recipe = findRecipeInHtml(
      ldPage(
        JSON.stringify({
          "@type": "Recipe",
          name: "<img src=x onerror=alert(1)>Evil &lt;b&gt;soup&lt;/b&gt;‮",
          description: "<script>steal()</script>Nice &amp;amp; warm\u0000",
          image: "javascript:alert(1)",
          recipeIngredient: [
            "<a href='https://bad.example.test'>1 cup</a> rice",
            "<style>body{}</style>2 eggs",
            "   ",
            "",
          ],
          recipeInstructions: [
            "<iframe src='https://bad.example.test'></iframe>Stir.",
          ],
        })
      ),
      BASE
    );
    expect(recipe?.name).toBe("Evil soup");
    expect(recipe?.description).toBe("Nice & warm");
    expect(recipe?.imageUrl).toBeNull();
    expect(recipe?.ingredients).toEqual(["1 cup rice", "2 eggs"]);
    expect(recipe?.steps).toEqual(["Stir."]);
  });

  it("caps every length and count at what the form accepts", () => {
    const long = "word ".repeat(2000);
    const medium = "word ".repeat(200);
    const recipe = findRecipeInHtml(
      ldPage(
        JSON.stringify({
          "@type": "Recipe",
          name: long,
          description: long,
          recipeIngredient: Array.from(
            { length: 150 },
            (_, i) => `${i + 1} g ${medium}`
          ),
          recipeInstructions: [
            long,
            ...Array.from(
              { length: 150 },
              (_, i) => `Step ${i + 1}: Stir pot ${i + 1}.`
            ),
          ],
          recipeYield: "1000000",
          prepTime: "PT9999H",
        })
      ),
      BASE
    );
    expect(recipe?.name.length).toBeLessThanOrEqual(IMPORT_LIMITS.name);
    expect(recipe?.description?.length).toBeLessThanOrEqual(
      IMPORT_LIMITS.description
    );
    expect(recipe?.ingredients).toHaveLength(IMPORT_LIMITS.ingredients);
    for (const line of recipe?.ingredients ?? []) {
      expect(line.length).toBeLessThanOrEqual(IMPORT_LIMITS.ingredientLength);
    }
    expect(recipe?.steps).toHaveLength(IMPORT_LIMITS.steps);
    for (const step of recipe?.steps ?? []) {
      expect(step.length).toBeLessThanOrEqual(IMPORT_LIMITS.stepLength);
    }
    expect(recipe?.servings).toBeNull();
    expect(recipe?.prepMinutes).toBeNull();
  });

  it("survives deep nesting, huge blocks and junk without throwing", () => {
    let deep: unknown = {
      "@type": "Recipe",
      name: "Too deep",
      recipeIngredient: ["1 egg"],
    };
    for (let i = 0; i < 200; i++) {
      deep = { child: deep };
    }
    expect(findRecipeInHtml(ldPage(JSON.stringify(deep)), BASE)).toBeNull();
    expect(findRecipeInHtml(ldPage("{".repeat(10_000)), BASE)).toBeNull();
    expect(
      findRecipeInHtml(
        `<div itemscope itemtype="http://schema.org/Recipe">${"<div>".repeat(5000)}`,
        BASE
      )
    ).toBeNull();
  });

  it("parses JSON-LD only as data: no prototype pollution from __proto__ keys", () => {
    findRecipeInHtml(
      ldPage(
        '{"@type":"Recipe","__proto__":{"polluted":true},"name":"x","recipeIngredient":["1 egg"]}'
      ),
      BASE
    );
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });

  it("decodes entities once or twice, never more, and drops bad code points", () => {
    expect(decodeEntities("&amp;lt;b&amp;gt;")).toBe("&lt;b&gt;");
    expect(htmlToText("&amp;lt;b&amp;gt;bold")).toBe(" bold");
    expect(cleanLine("caf&eacute; &#x1F600; &#55296; &#0;")).toBe("café 😀");
    expect(parseJsonLd("not json", budget)).toBeUndefined();
  });
});

describe("tidyIngredientLine", () => {
  it.each([
    ["2 tsp curry powder ((Note 1))", "2 tsp curry powder"],
    ["1 tsp sumac (see note 3)", "1 tsp sumac"],
    ["1 lemon (Note)", "1 lemon"],
    ["1/2 cup natural yoghurt (, thick)", "1/2 cup natural yoghurt (thick)"],
    ["1 onion ((finely chopped))", "1 onion (finely chopped)"],
    ["1 can sweetcorn ($1.30)", "1 can sweetcorn ($1.30)"],
    ["2 cups (240g) bread flour", "2 cups (240g) bread flour"],
  ])("%s", (line, tidy) => {
    expect(tidyIngredientLine(line)).toBe(tidy);
  });

  it("cleans the lines an import reads", () => {
    const recipe = findRecipeInHtml(
      `<script type="application/ld+json">${JSON.stringify({
        "@type": "Recipe",
        name: "Curry",
        recipeIngredient: [
          "2 tsp curry powder ((Note 1))",
          "1/2 cup yoghurt (, full fat)",
        ],
        recipeInstructions: "Cook.",
      })}</script>`,
      "https://recipes.example.test/curry"
    );
    expect(recipe?.ingredients).toEqual([
      "2 tsp curry powder",
      "1/2 cup yoghurt (full fat)",
    ]);
  });
});
