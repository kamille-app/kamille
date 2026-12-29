/** A weight is saved as it was meant: 225 typed as pounds is 102.06 kg. */
import type { BrowserContext, Page } from "playwright-core";
import { expect } from "vitest";
import { comeBackTo, newAccount, profileOf, sql, visit } from "./browser";
import {
  addBenchPress,
  benchField,
  LIVE,
  startWorkout,
  useUnits,
} from "./fitness";
import { flow } from "./flow";
import { signInByHand, signOutByHand } from "./sign-in";

const LOG = "/dashboard/fitness/log";
const UNITS = "**/api/fitness/preferences";

async function personWithPounds() {
  const account = await newAccount("Pia");
  const context = await profileOf(account);
  await useUnits(context, "lbs");
  return { account, context, page: await context.newPage() };
}

/** Presses Save and returns the weight that went to the server. */
async function savedWeight(page: Page): Promise<number> {
  const sent = page.waitForRequest(
    (request) =>
      request.method() === "POST" &&
      new URL(request.url()).pathname === "/api/fitness/workouts"
  );
  await page.getByRole("button", { name: "Save", exact: true }).click();
  const { exercises } = (await sent).postDataJSON();
  await page.waitForURL("**/dashboard/fitness/workouts/*");
  // As a text, "102.06".
  return Number(exercises[0].sets[0].weightKg);
}

async function fillIn(page: Page) {
  await page.getByLabel("Name").fill("Push day");
  await page.getByLabel("Duration").fill("45");
  await addBenchPress(page);
  await benchField(page, "Reps").fill("5");
}

flow("units: 225 typed in pounds is saved as 102.06 kg", async () => {
  const { page } = await personWithPounds();
  await visit(page, LOG);
  await fillIn(page);
  await benchField(page, "lbs").fill("225");
  expect(await savedWeight(page)).toBeCloseTo(102.06, 1);
});

flow(
  "units: a workout form without them says so, takes no weight, and tries again",
  async () => {
    const { account, page } = await personWithPounds();
    await page.route(UNITS, (route) =>
      route.fulfill({ status: 500, json: { error: "Down" } })
    );
    await visit(page, LOG);
    const notice = page.getByText("Couldn't load your units");
    await expect
      .poll(() => notice.isVisible(), {
        timeout: 5000,
        message: "the form says that the units could not be loaded",
      })
      .toBe(true);
    expect(
      await page.getByRole("button", { name: "Save", exact: true }).count()
    ).toBe(0);
    expect(
      await sql`SELECT 1 FROM activities WHERE user_id = ${account.id}`
    ).toHaveLength(0);

    await page.unroute(UNITS);
    await page.getByRole("button", { name: "Try again" }).click();
    await fillIn(page);
    await benchField(page, "lbs").fill("225");
    expect(await savedWeight(page)).toBeCloseTo(102.06, 1);
  }
);

flow(
  "units: a workout under way uses the stored ones while the server is silent",
  async () => {
    const { page } = await personWithPounds();
    await startWorkout(page);
    await benchField(page, "lbs").waitFor();
    await page.waitForLoadState("networkidle");

    // Held open, as on a train: neither an answer nor an error.
    const gaveUpAfter: number[] = [];
    await page.route(UNITS, (route) => {
      const began = Date.now();
      page.on("requestfailed", (request) => {
        if (request === route.request()) {
          gaveUpAfter.push(Date.now() - began);
        }
      });
    });
    await page.goto(LIVE);
    const weight = benchField(page, "lbs");
    await expect
      .poll(
        async () => (await weight.count()) === 1 && (await weight.isEnabled()),
        { timeout: 5000, message: "the weight can be typed in pounds" }
      )
      .toBe(true);
    await weight.fill("225");
    await expect
      .poll(() => gaveUpAfter.length, {
        timeout: 12_000,
        message: "the request for the units gives up",
      })
      .toBeGreaterThan(0);
    expect(gaveUpAfter[0]).toBeGreaterThan(7000);
    expect(gaveUpAfter[0]).toBeLessThan(10_000);
    expect(await weight.inputValue()).toBe("225");
  }
);

flow(
  "units: changed in another window, they do not change what is typed",
  async () => {
    const { context, page } = await personWithPounds();
    await page.clock.install();
    await visit(page, LOG);
    await fillIn(page);
    await benchField(page, "lbs").fill("225");
    await useUnits(context, "kg");
    // Longer than any answer about units is kept.
    await page.clock.fastForward("06:00");
    const asked = page.waitForResponse(UNITS, { timeout: 3000 });
    await comeBackTo(page);
    await asked.catch(() => {});
    await page.waitForLoadState("networkidle");
    expect(await savedWeight(page)).toBeCloseTo(102.06, 1);
  }
);

type LiveSet = { weightKg: string | null; reps: number | null };

/** The sets that the server has of the account's workout under way. */
async function liveSets(accountId: string) {
  const [row] = await sql`
    SELECT document FROM fitness_live_workouts WHERE user_id = ${accountId}`;
  const exercises: { sets: LiveSet[] }[] = row?.document.exercises ?? [];
  return exercises.flatMap(({ sets }) =>
    sets.map(({ weightKg, reps }) => ({
      weightKg: weightKg === null ? null : Number(weightKg),
      reps,
    }))
  );
}

/** Lets a workout load, and its sets not be saved. */
async function loseConnection(context: BrowserContext) {
  await context.route("**/api/fitness/live/*", (route) =>
    route.request().method() === "PATCH" ? route.abort() : route.continue()
  );
}

flow("two accounts in one browser keep their unsent sets apart", async () => {
  const ada = await newAccount("Ada");
  const bob = await newAccount("Bob");
  const context = await profileOf(ada);
  const page = await context.newPage();
  await startWorkout(page);
  await expect.poll(() => liveSets(ada.id)).toHaveLength(1);
  // The database can commit before the browser receives the new version.
  // Drop the connection only once the initial, empty set is acknowledged.
  const pending = page.getByText("Not saved yet");
  await pending.waitFor({ state: "hidden" });

  await loseConnection(context);
  const failedSave = page.waitForEvent(
    "requestfailed",
    (request) =>
      request.method() === "PATCH" &&
      new URL(request.url()).pathname.startsWith("/api/fitness/live/")
  );
  await benchField(page, "kg").fill("77");
  await benchField(page, "Reps").fill("7");
  await failedSave;
  await pending.waitFor();
  await visit(page, "/dashboard");
  await signOutByHand(page, ada);
  await context.unroute("**/api/fitness/live/*");

  await signInByHand(page, bob);
  await startWorkout(page);
  expect(await benchField(page, "kg").inputValue()).toBe("");
  await benchField(page, "kg").fill("33");
  await benchField(page, "Reps").fill("3");
  await expect
    .poll(() => liveSets(bob.id), { timeout: 10_000 })
    .toEqual([{ weightKg: 33, reps: 3 }]);
  expect(await liveSets(ada.id)).toEqual([{ weightKg: null, reps: null }]);
  await visit(page, "/dashboard");
  await signOutByHand(page, bob);

  await signInByHand(page, ada);
  await visit(page, LIVE);
  await expect
    .poll(() => benchField(page, "kg").inputValue(), {
      timeout: 5000,
      message: "Ada's sets that were not sent are still there",
    })
    .toBe("77");
  await expect
    .poll(() => liveSets(ada.id), { timeout: 10_000 })
    .toEqual([{ weightKg: 77, reps: 7 }]);
  expect(await liveSets(bob.id)).toEqual([{ weightKg: 33, reps: 3 }]);
});
