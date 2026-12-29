/**
 * Every page, on a phone and on a laptop, in light and in dark: it does not
 * scroll sideways, no button cuts its text off, and what buttons and form
 * fields show can be made out.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { BrowserContextOptions, Page } from "playwright-core";
import { expect } from "vitest";
import {
  type Account,
  APP,
  newAccount,
  ORIGIN,
  OUTPUT,
  profileOf,
  sql,
  visit,
} from "./browser";
import { standStill } from "./controls";
import { addBenchPress, benchField } from "./fitness";
import { slipsOf } from "./looks";
import { addWorkout, makeFriends, setUpNutrition } from "./social";
import { addTask } from "./tasks";

/**
 * What is known to be wrong, until it is put right: by an open pull request,
 * or after a report. Nothing else belongs here.
 */
const KNOWN: { what: string; until: string; slip: RegExp }[] = [];

/** Names that people typed. They may end in "…" where there is no room. */
const LONG_NAME = "Everything for the long trip along the coast in summer";
const LONG_LABEL = "things_to_buy_before_we_leave_for_the_coast";

/** Signed in, the first goes on to the dashboard. */
const FOR_GUESTS = ["/", "/privacy", "/terms", "/reset-password"];

/** Addresses without a page of their own in the built app. */
const NO_PAGE = [
  /^\/(api|oauth|mcp|\.well-known)\b/,
  // Signs out.
  /^\/logout$/,
  // Only while developing.
  /^\/preview\//,
];

/** Something on every page: people, workouts, tasks, food, a film. */
async function setUp(ada: Account) {
  const ben = await newAccount("Ben");
  await makeFriends(ada, ben);
  await addWorkout(ada, "Morning run");
  await addWorkout(ben, "Evening run along the river with a rather long name");
  const [film] = await sql`
    INSERT INTO screen_titles
      (kind, tmdb_id, title, year, overview, fetched_at, detail_fetched_at, created_at, updated_at)
    VALUES ('movie', ${Math.floor(Math.random() * 1e9)}, 'A Film', 1999, 'A story.', now(), now(), now(), now())
    RETURNING id`;
  await sql`
    INSERT INTO watch_entries (user_id, title_id, kind, status, rating, created_at, updated_at)
    VALUES (${ada.id}, ${film!.id}, 'movie', 'watched', 8, now(), now())`;

  const context = await profileOf(ada);
  const post = async (path: string, data: object) => {
    const answer = await context.request.post(path, {
      data,
      headers: { origin: ORIGIN },
    });
    if (!answer.ok()) {
      throw new Error(`${path}: ${answer.status()} ${await answer.text()}`);
    }
    return await answer.json();
  };
  const trip = await addTask(context, { content: "Pack bags for the trip" });
  await addTask(context, { content: "Passport", parentTaskId: trip });
  // The faintest colour that a person can pick.
  await post("/api/tasks/projects", { name: LONG_NAME, color: "grey" });
  await post("/api/tasks/labels", { name: LONG_LABEL, color: "grey" });
  const { recipe } = await post("/api/recipes", {
    name: "Porridge",
    servings: 2,
    prepMinutes: 5,
    steps: ["Boil the oats."],
    ingredients: [{ text: "100 g oats", match: null }],
  });

  const page = await context.newPage();
  await visit(page, "/dashboard/health");
  await setUpNutrition(page);
  await visit(page, "/dashboard/fitness/log");
  await page.getByLabel("Name").fill("Push day");
  await page.getByLabel("Duration").fill("45");
  await addBenchPress(page);
  await benchField(page, "kg").fill("60");
  await benchField(page, "Reps").fill("5");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.waitForURL("**/dashboard/fitness/workouts/*");
  const workout = new URL(page.url()).pathname.split("/").at(-1)!;
  const routine = await post(`/api/fitness/workouts/${workout}/routine`, {
    id: crypto.randomUUID(),
  });

  await page.close();
  return {
    "/u/$username": `/u/${ben.username}`,
    "/u/id/$id": `/u/id/${ben.id}`,
    "/dashboard/fitness/exercises/$name": `/dashboard/fitness/exercises/${encodeURIComponent("Bench Press (Barbell)")}`,
    "/dashboard/fitness/log/$id": `/dashboard/fitness/log/${workout}`,
    "/dashboard/fitness/workouts/$id": `/dashboard/fitness/workouts/${workout}`,
    "/dashboard/fitness/routines/$id": `/dashboard/fitness/routines/${routine.id}`,
    "/dashboard/health/recipes/$id/": `/dashboard/health/recipes/${recipe.id}`,
    "/dashboard/health/recipes/$id/edit": `/dashboard/health/recipes/${recipe.id}/edit`,
    // Shows what it says without a connection to Spotify.
    "/dashboard/music/playlists/$id": "/dashboard/music/playlists/none",
  } as Record<string, string>;
}

/** From the app's own list, so a new page is looked at without being added. */
function everyPage(examples: Record<string, string>): string[] {
  const tree = readFileSync(join(APP, "src/routeTree.gen.ts"), "utf8");
  const list = tree
    .slice(tree.indexOf("interface FileRoutesByFullPath"))
    .split("\n}")[0]!;
  return [...list.matchAll(/^ {2}'([^']+)'/gm)]
    .map(([, path]) => path!)
    .filter((path) => !NO_PAGE.some((none) => none.test(path)))
    .map((path) => {
      if (path.includes("$") && !examples[path]) {
        throw new Error(`Add an example of ${path} to setUp()`);
      }
      return examples[path] ?? path;
    });
}

async function slipsIn(page: Page, path: string, theme: "light" | "dark") {
  await page.emulateMedia({ colorScheme: theme });
  await page.waitForFunction(
    (dark) => document.documentElement.classList.contains("dark") === dark,
    theme === "dark"
  );
  await standStill(page);
  // Colours fade from one theme to the other.
  await page.waitForFunction(() =>
    document
      .getAnimations()
      .every(
        (one) => !(one instanceof CSSTransition) || one.playState !== "running"
      )
  );
  return (await slipsOf(page, [LONG_NAME, LONG_LABEL])).map(
    ({ what, where, detail }) =>
      `${path} (${theme}): ${what}: ${where}: ${detail}`
  );
}

/** What is wrong, on which page and in which theme. Empty when all is well. */
export async function lookAtEveryPage(
  width: string,
  options: BrowserContextOptions
): Promise<string[]> {
  // One account opening the entire site in under a minute can exhaust
  // Rust's per-account read quota and end up measuring error screens.
  const prepare = async (half: number) => {
    const ada = await newAccount("Ada");
    const all = everyPage(await setUp(ada));
    expect(all.length).toBeGreaterThan(40);
    const paths = all.filter((_, index) => index % 2 === half);
    const page = await (await profileOf(ada, options)).newPage();
    const guest = await (await profileOf(null, options)).newPage();
    return { page, guest, paths };
  };
  const found: string[] = [];
  const seen = new Set<string>();

  const look = async ({
    page,
    guest,
    paths,
  }: Awaited<ReturnType<typeof prepare>>) => {
    for (const tab of [page, guest]) {
      tab.on("response", (response) => {
        if (response.status() === 429 || response.status() >= 500) {
          found.push(
            `${new URL(response.url()).pathname}: answers ${response.status()}`
          );
        }
      });
    }
    for (let path = paths.shift(); path; path = paths.shift()) {
      const tab = FOR_GUESTS.includes(path) ? guest : page;
      await tab.emulateMedia({ colorScheme: "light" });
      const answer = await tab.goto(path);
      // An answer that a page does not read to its end keeps this waiting.
      await tab
        .waitForLoadState("networkidle", { timeout: 8000 })
        .catch(() => console.log(`Looked at while it was loading: ${path}`));
      // Some only send on to another one.
      const { pathname } = new URL(tab.url());
      if (seen.has(pathname)) {
        continue;
      }
      seen.add(pathname);
      if (answer && answer.status() >= 400) {
        found.push(`${pathname}: answers ${answer.status()}`);
      }
      for (const theme of ["light", "dark"] as const) {
        const slips = await slipsIn(tab, pathname, theme);
        found.push(...slips);
        if (slips.length > 0) {
          const name = `looks${pathname.replace(/[^a-z0-9]+/gi, "-")}`;
          await tab.screenshot({
            path: join(OUTPUT, `${name}-${width}-${theme}.png`),
            fullPage: true,
          });
        }
      }
    }
  };
  const first = await prepare(0);
  const second = await prepare(1);
  await Promise.all([look(first), look(second)]);
  console.log(`Looked at ${seen.size} pages at ${width} px`);
  for (const { what, until, slip } of KNOWN) {
    const known = found.filter((one) => slip.test(one));
    if (known.length === 0) {
      found.push(`Put right: ${what}. Remove it from KNOWN`);
    }
    for (const one of new Set(known)) {
      console.log(`KNOWN until ${until}: ${one}`);
    }
  }
  return [...new Set(found)]
    .filter((one) => !KNOWN.some(({ slip }) => slip.test(one)))
    .sort();
}
