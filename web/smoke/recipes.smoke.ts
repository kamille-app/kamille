/** Stub only the external page preview. Saving still runs through Rust. */
import type { Page } from "playwright-core";
import { expect } from "vitest";
import { newAccount, ORIGIN, profileOf, sql, visit } from "./browser";
import { flow } from "./flow";

const RECIPE_HOST = "recipes.example";
const NEVER_ENDS = "/never-ends";

const CUT_SHORT = "The page was too long to read to its end.";

async function bringIn(page: Page, path: string) {
  const sourceUrl = `http://${RECIPE_HOST}${path}`;
  await page.route(
    "**/api/recipes/import",
    async (route) => {
      expect(route.request().method()).toBe("POST");
      expect(route.request().postDataJSON()).toEqual({ url: sourceUrl });
      if (path === NEVER_ENDS) {
        // Leave the request pending long enough to observe the progress UI.
        await page.getByText("or up to 20 for a slow site").waitFor();
        return route.fulfill({
          status: 504,
          json: {
            code: "timeout",
            error: "The page took too long to load.",
            sourceUrl,
            duplicates: [],
          },
        });
      }
      if (path === "/tangled") {
        return route.fulfill({
          status: 413,
          json: {
            code: "too_large",
            error: "The page is too large for Kamille to read.",
            sourceUrl,
            duplicates: [],
          },
        });
      }
      return route.fulfill({
        json: {
          import: {
            host: RECIPE_HOST,
            sourceUrl,
            duplicates: [],
            isCutShort: path === "/cut-short",
            photo: null,
            recipe: {
              name: "Apple pie",
              servings: 4,
              yieldText: "4 servings",
              prepMinutes: 20,
              cookMinutes: null,
              description: null,
              imageUrl: null,
              siteNutrition: null,
              format: "json-ld",
              ingredients: ["3 apples", "200 g flour"],
              steps: ["Slice the apples.", "Bake it."],
            },
          },
        },
      });
    },
    { times: 1 }
  );
  await visit(page, "/dashboard/health/recipes/import");
  await page.getByLabel("Link to the recipe").fill(sourceUrl);
  await page.getByRole("button", { name: "Bring it in" }).click();
}

const recipesOf = async (accountId: string) =>
  (await sql`SELECT name, servings, prep_minutes, source_url, steps FROM recipes
    WHERE user_id = ${accountId}`) as unknown as Record<string, unknown>[];

flow(
  "recipes: one from a link is filled in, and saved after a look",
  async () => {
    const rita = await newAccount("Rita");
    const page = await (await profileOf(rita)).newPage();
    await bringIn(page, "/pie");
    const name = page.getByLabel("Name", { exact: true });
    await name.waitFor();
    expect(await name.inputValue()).toBe("Apple pie");
    await page.getByRole("button", { name: "Remove 200 g flour" }).waitFor();
    expect(await page.getByText(CUT_SHORT).count()).toBe(0);
    expect(await recipesOf(rita.id), "saved before anyone agreed").toEqual([]);

    await page.getByRole("button", { name: "Add recipe" }).click();
    await page.getByRole("heading", { name: "Apple pie" }).first().waitFor();
    expect(await recipesOf(rita.id)).toMatchObject([
      {
        name: "Apple pie",
        servings: 4,
        prep_minutes: 20,
        source_url: `http://${RECIPE_HOST}/pie`,
        steps: ["Slice the apples.", "Bake it."],
      },
    ]);
  }
);

flow("recipes: a page that was not read to its end says so", async () => {
  const rita = await newAccount("Rita");
  const page = await (await profileOf(rita)).newPage();
  await bringIn(page, "/cut-short");
  await page.getByText(CUT_SHORT).waitFor();
  expect(await page.getByLabel("Name", { exact: true }).inputValue()).toBe(
    "Apple pie"
  );
  await bringIn(page, "/tangled");
  await page.getByText("The page is too large for Kamille to read.").waitFor();
  await page.getByRole("button", { name: "Write it yourself" }).waitFor();
  expect(await recipesOf(rita.id)).toEqual([]);
});

flow("recipes: a timed out preview offers a retry", async () => {
  const rita = await newAccount("Rita");
  const page = await (await profileOf(rita)).newPage();
  await bringIn(page, NEVER_ENDS);
  const notice = page
    .getByRole("alert")
    .filter({ hasText: "took too long to load" });
  await notice.waitFor();
  await notice.getByRole("button", { name: "Try again" }).waitFor();
  expect(await recipesOf(rita.id)).toEqual([]);
});

flow("recipes: Rust refuses a local link without saving it", async () => {
  const rita = await newAccount("Rita");
  const { request } = await profileOf(rita);
  const response = await request.post("/api/recipes/import", {
    headers: { origin: ORIGIN },
    data: { url: "http://127.0.0.1/pie" },
  });
  expect(response.status()).toBe(400);
  expect(await response.json()).toMatchObject({ code: "blocked" });
  expect(await recipesOf(rita.id)).toEqual([]);
});
