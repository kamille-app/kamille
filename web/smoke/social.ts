import type { Page } from "playwright-core";
import { type Account, justNow, sql } from "./browser";

/** Two people are friends when each follows the other. */
export async function makeFriends(a: Account, b: Account) {
  for (const [from, to] of [
    [a, b],
    [b, a],
  ] as const) {
    await sql`INSERT INTO follows ${sql({
      follower_id: from.id,
      followed_id: to.id,
      ...justNow(),
    })}`;
  }
}

export async function addWorkout(
  account: Account,
  title: string,
  visibility: "public" | "followers" | "private" = "followers"
): Promise<string> {
  const start = new Date(Date.now() - 3_600_000);
  const [row] = await sql`INSERT INTO activities ${sql({
    user_id: account.id,
    source: "manual",
    sport: "run",
    title,
    visibility,
    start_time: start,
    end_time: new Date(start.getTime() + 1_800_000),
    duration_sec: 1800,
    distance_m: 5000,
    ...justNow(),
  })} RETURNING id`;
  return row!.id;
}

/** Past the first screen of Health, which asks for height and weight. */
export async function setUpNutrition(page: Page) {
  await page.getByLabel("Height (cm)").fill("175");
  await page.getByLabel("Weight (kg)").fill("70");
  await page.getByRole("button", { name: "Start tracking" }).click();
  await page.getByRole("region", { name: "Macros" }).waitFor();
}
