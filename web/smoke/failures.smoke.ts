/** What did not load is not shown as "there is none", and what was not saved says so. */
import type { Cookie, Page } from "playwright-core";
import { expect } from "vitest";
import { newAccount, OUTPUT, profileOf, sql, visit } from "./browser";
import { flow } from "./flow";
import { addWorkout, makeFriends, setUpNutrition } from "./social";

/** What the server answers instead. Some places show its words. */
const DOWN = { status: 500, json: { error: "The server is having a bad day" } };

type Load = {
  page: string;
  /** The request that fails. */
  api: string;
  says: string;
  /** What it may not show then, such as a count of what it does not know. */
  never?: RegExp;
};

const LOADS: Load[] = [
  {
    page: "/dashboard",
    api: "/api/integrations/accounts",
    says: "Couldn't load your connected services.",
  },
  {
    page: "/dashboard",
    api: "/api/dashboard/media",
    says: "Couldn't load your recent media.",
  },
  {
    page: "/dashboard/health?tab=strategy",
    api: "/api/nutrition/strategy",
    says: "Couldn't load your strategy.",
  },
  {
    page: "/dashboard/health/foods",
    api: "/api/nutrition/foods/custom",
    says: "Couldn't load your foods.",
  },
  {
    page: "/dashboard/analytics",
    api: "/api/analytics/fitness/overview",
    says: "Couldn't load your workout totals.",
  },
  {
    page: "/dashboard/settings/weather",
    api: "/api/settings/weather",
    says: "Couldn't load your weather settings.",
  },
  {
    page: "/dashboard/settings/fitness",
    api: "/api/fitness/preferences",
    says: "Couldn't load your units",
  },
  {
    page: "/dashboard/feed",
    api: "/api/feed",
    says: "Couldn't load your Feed.",
  },
  {
    page: "/dashboard/productivity?view=inbox",
    api: "/api/tasks",
    says: "Couldn't load your tasks.",
    never: new RegExp(DOWN.json.error),
  },
  {
    page: "/dashboard/productivity?view=inbox",
    api: "/api/tasks/projects",
    says: "Couldn't load your tasks.",
  },
  {
    page: "/dashboard/fitness",
    api: "/api/fitness/summary",
    says: "Couldn't load your activities.",
  },
  {
    page: "/dashboard/health",
    api: "/api/nutrition/day",
    says: "Couldn't load this day.",
  },
  {
    page: "/dashboard/health?tab=recipes",
    api: "/api/recipes",
    says: "Couldn't load recipes.",
  },
  {
    page: "/dashboard/books",
    api: "/api/reading/entries",
    says: "Couldn't load your books.",
    never: /\b\d+ books?\b|\b(reading|read|Paused|finish) \d/i,
  },
  {
    page: "/dashboard/movies",
    api: "/api/watching/entries",
    says: "Couldn't load your films.",
    never: /\b(Overview|Watched|Watchlist|Watching|Finished) \d/,
  },
  {
    page: "/dashboard/settings/account",
    api: "/api/profile/get-picture",
    says: "Couldn't check who can see your picture.",
    never: /Checking who can see/,
  },
];

/** What a page says when there is nothing. */
const NOTHING_THERE =
  /\bno (open )?(tasks|recipes|activities|workouts|foods|posts|books|films|updates)\b[^.]{0,30}/i;

/** In a new browser: one that has been used keeps some answers. */
async function openWithout(cookies: Cookie[], path: string, api: string) {
  const context = await profileOf(null);
  await context.addCookies(cookies);
  const page = await context.newPage();
  await page.clock.install();
  const isIt = (url: URL) => url.pathname === api;
  await page.route(isIt, (route) => route.fulfill(DOWN));
  await visit(page, path);
  return { page, repair: () => page.unroute(isIt) };
}

/** Lets the page's own three tries pass, which take seven seconds. */
async function giveUp(page: Page, isDone: () => Promise<boolean>) {
  for (let i = 0; i < 20 && !(await isDone()); i++) {
    await page.clock.fastForward(2000);
    await page.waitForTimeout(50);
  }
}

const mainText = async (page: Page) =>
  (await page.getByRole("main").first().innerText()).replace(/\s+/g, " ");

flow(
  "failures: what did not load says so, and can be tried again",
  async () => {
    const fay = await newAccount("Fay");
    const first = await (await profileOf(fay)).newPage();
    await visit(first, "/dashboard/health");
    await setUpNutrition(first);

    // Reuse this flow's session, without sharing cache or local storage.
    // Four parallel password checks exceed the native verifier's capacity.
    const cookies = await first.context().cookies();
    const wrong: string[] = [];
    const check = async (load: Load) => {
      const { page, repair } = await openWithout(cookies, load.page, load.api);
      const where = `${load.page} without ${load.api}`;
      const notice = page.getByText(load.says).first();
      await giveUp(page, () => notice.isVisible());
      if (!(await notice.isVisible())) {
        wrong.push(`${where} does not say "${load.says}"`);
        const name = load.api.replace(/[^a-z]+/g, "-");
        await page.screenshot({ path: `${OUTPUT}/failures${name}.png` });
        return;
      }
      const text = await mainText(page);
      const lie =
        text.match(NOTHING_THERE) ?? (load.never && text.match(load.never));
      if (lie) {
        wrong.push(`${where} also says "${lie[0]}"`);
      }
      const again = page
        .getByRole("alert")
        .filter({ hasText: load.says })
        .getByRole("button", { name: "Try again" });
      await repair();
      await again.click();
      await notice.waitFor({ state: "detached", timeout: 5000 }).catch(() => {
        wrong.push(`${where} still fails after Try again`);
      });
      await page.close();
    };
    const work = LOADS.map((load) => () => check(load));
    const next = async () => {
      for (let one = work.shift(); one; one = work.shift()) {
        await one();
      }
    };
    await Promise.all([next(), next(), next(), next()]);
    expect(wrong).toEqual([]);
  }
);

flow(
  "failures: what was not saved says so, and keeps what was typed",
  async () => {
    const sam = await newAccount("Sam");
    const max = await newAccount("Max");
    await makeFriends(sam, max);
    await addWorkout(max, "Lunch run");
    const context = await profileOf(sam);
    const page = await context.newPage();
    const told = (message: string | RegExp) =>
      page
        .locator("[data-sonner-toast]")
        .filter({ hasText: message })
        .first()
        .waitFor({ timeout: 5000 });
    /** Every request that would change something. */
    const refuse = (how: "refused" | "dropped") =>
      page.route("**/api/**", (route) =>
        route.request().method() === "GET"
          ? route.fallback()
          : how === "refused"
            ? route.fulfill(DOWN)
            : route.abort("connectionreset")
      );
    const accept = () => page.unroute("**/api/**");

    // -- A comment, whose list did not load either at first.
    await page.clock.install();
    await page.route("**/comments", (route) => route.fulfill(DOWN));
    await visit(page, "/dashboard/feed");
    const post = page.getByRole("article", { name: "Lunch run" });
    await post.getByRole("button", { name: "0 comments" }).click();
    const list = post
      .getByRole("alert")
      .filter({ hasText: "Couldn't load the comments." });
    await giveUp(page, () => list.isVisible());
    expect(await post.getByText("No comments yet.").count()).toBe(0);
    await page.unroute("**/comments");
    await list.getByRole("button", { name: "Try again" }).click();
    await post.getByText("No comments yet.").waitFor();

    await refuse("refused");
    const comment = post.getByPlaceholder("Add a comment...");
    await comment.fill("Well done!");
    await post.getByRole("button", { name: "Comment", exact: true }).click();
    await told(DOWN.json.error);
    expect(await comment.inputValue()).toBe("Well done!");
    await post.getByText("No comments yet.").waitFor();
    await accept();

    // -- A task.
    await visit(page, "/dashboard/productivity?view=inbox");
    await page.getByRole("button", { name: "Add task" }).first().click();
    await refuse("refused");
    const task = page.getByLabel("Task name").first();
    await task.fill("Water the plants");
    await task.press("Enter");
    await told(DOWN.json.error);
    expect(await task.inputValue()).toBe("Water the plants");
    await accept();

    // -- A quick add, refused, and then without any answer.
    await visit(page, "/dashboard/health");
    await setUpNutrition(page);
    await page.getByRole("button", { name: "Add food", exact: true }).click();
    const dialog = page.getByRole("dialog", { name: /^Add to / });
    await dialog.getByRole("button", { name: "Quick add" }).click();
    await dialog.getByPlaceholder("Label, optional").fill("Porridge");
    await dialog.getByLabel("Calories").fill("320");
    for (const [how, message] of [
      ["refused", DOWN.json.error],
      [
        "dropped",
        "Couldn't tell whether the food was logged: the connection dropped.",
      ],
    ] as const) {
      await refuse(how);
      await dialog.getByRole("button", { name: "Log quick add" }).click();
      await told(message);
      expect(await dialog.getByLabel("Calories").inputValue()).toBe("320");
      expect(
        await dialog.getByPlaceholder("Label, optional").inputValue()
      ).toBe("Porridge");
      await accept();
    }
    await dialog.getByRole("button", { name: "Log quick add" }).click();
    await told("Food logged");

    // -- A recipe.
    await visit(page, "/dashboard/health/recipes/new");
    await page.getByLabel("Name", { exact: true }).fill("Soup");
    await refuse("refused");
    await page.getByRole("button", { name: "Add recipe" }).click();
    await told(DOWN.json.error);
    expect(await page.getByLabel("Name", { exact: true }).inputValue()).toBe(
      "Soup"
    );
    expect(new URL(page.url()).pathname).toBe("/dashboard/health/recipes/new");

    const [saved] = await sql`SELECT
    (SELECT count(*)::int FROM recipes WHERE user_id = ${sam.id}) AS recipes,
    (SELECT count(*)::int FROM tasks WHERE user_id = ${sam.id}) AS tasks,
    (SELECT count(*)::int FROM nutrition_log_entries WHERE user_id = ${sam.id}) AS foods`;
    expect({ ...saved }).toEqual({ recipes: 0, tasks: 0, foods: 1 });
  }
);
