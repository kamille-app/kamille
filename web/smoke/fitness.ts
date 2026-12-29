import type { BrowserContext, Page } from "playwright-core";
import { ORIGIN, visit } from "./browser";

export const LIVE = "/dashboard/fitness/live";

export async function useUnits(context: BrowserContext, weight: "kg" | "lbs") {
  const answer = await context.request.post("/api/fitness/preferences", {
    data: { fitnessWeightUnit: weight },
    headers: { origin: ORIGIN },
  });
  if (!answer.ok()) {
    throw new Error(`Saving units: ${answer.status()} ${await answer.text()}`);
  }
}

/** In a workout that is under way, or in the form for one that is over. */
export async function addBenchPress(page: Page) {
  await page.getByRole("button", { name: "+ Add exercise" }).click();
  await page.getByLabel("Search exercises").fill("bench press");
  await page.getByRole("button", { name: /^Bench Press \(Barbell\)/ }).click();
}

export async function startWorkout(page: Page) {
  await visit(page, LIVE);
  await page.getByRole("button", { name: "Start workout" }).click();
  await addBenchPress(page);
}

export const benchField = (
  page: Page,
  column: "kg" | "lbs" | "Reps",
  set = 1
) =>
  page.getByLabel(`Bench Press (Barbell) set ${set} ${column}`, {
    exact: true,
  });
