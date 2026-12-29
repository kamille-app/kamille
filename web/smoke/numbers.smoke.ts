/** "12,5" is twelve and a half. What can't be read is refused, never guessed. */
import type { Page } from "playwright-core";
import { expect } from "vitest";
import { newAccount, ORIGIN, profileOf, sql, visit } from "./browser";
import { flow } from "./flow";
import { setUpNutrition } from "./social";

/** Not a number, or one that can be read in two ways. */
const UNCLEAR = ["1,500", "a lot"];
const HEALTH = "/dashboard/health";

/** Does something, and waits until the page says this once more. */
async function isTold(
  page: Page,
  message: string | RegExp,
  act: () => Promise<void>
) {
  const toasts = page
    .locator("[data-sonner-toast]")
    .filter({ hasText: message });
  const before = await toasts.count();
  await act();
  await expect
    .poll(() => toasts.count(), {
      timeout: 5000,
      message: `it says "${message}"`,
    })
    .toBeGreaterThan(before);
}

flow("numbers: a food's quantity, a quick add and a body weight", async () => {
  const nora = await newAccount("Nora");
  const context = await profileOf(nora);
  const page = await context.newPage();
  await visit(page, HEALTH);
  await setUpNutrition(page);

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
  const { food } = await post("/api/nutrition/foods/custom", {
    name: "Rye bread",
    basis: "per_100g",
    servingLabel: "slice",
    servingGrams: 100,
    caloriesKcal: 200,
    proteinG: 8,
    carbsG: 40,
    fatG: 2,
    fiberG: 6,
  });
  const localDate = new Date().toLocaleDateString("sv", {
    timeZone: "Europe/Oslo",
  });
  await post("/api/nutrition/entries", {
    kind: "food",
    foodId: food.id,
    localDate,
    loggedHour: 8,
    servingLabel: "slice",
    servingQuantity: 1,
  });
  await visit(page, HEALTH);

  // -- The amount of a food in the day's log.
  const savedAmount = async () => {
    const [row] = await sql`SELECT serving_quantity FROM nutrition_log_entries
      WHERE user_id = ${nora.id} AND food_name = 'Rye bread'`;
    return Number(row!.serving_quantity);
  };
  const sheet = page.getByRole("dialog", { name: "Rye bread" });
  const amount = sheet.getByLabel("Amount");
  const openSheet = async () => {
    await page
      .getByRole("button", { name: /^Change the amount of Rye bread/ })
      .click();
    await amount.waitFor();
  };
  await openSheet();
  for (const [typed, message] of [
    ...UNCLEAR.map(
      (typed) => [typed, /^Enter an amount as a plain number/] as const
    ),
    ["", /^Enter an amount$/] as const,
    ["0", /^Enter an amount above 0/] as const,
  ]) {
    await amount.fill(typed);
    await sheet.getByRole("button", { name: "Save" }).click();
    await sheet.getByRole("alert").filter({ hasText: message }).waitFor();
    expect(await amount.inputValue()).toBe(typed);
  }
  expect(await savedAmount(), "saved although it was refused").toBe(1);
  await page.keyboard.press("Escape");
  await sheet.waitFor({ state: "detached" });
  await openSheet();
  expect(await amount.inputValue(), "the saved amount again").toBe("1");
  await amount.fill("12,5");
  await sheet.getByRole("button", { name: "Save" }).click();
  await sheet.waitFor({ state: "detached" });
  expect(await savedAmount()).toBe(12.5);
  await openSheet();
  expect(await amount.inputValue()).toBe("12.5");
  await page.keyboard.press("Escape");
  await sheet.waitFor({ state: "detached" });

  // -- Quick add.
  const quickAdds = async () =>
    (
      await sql`SELECT calories_kcal, protein_g FROM nutrition_log_entries
        WHERE user_id = ${nora.id} AND entry_kind = 'quick_add'`
    ).map((row) => [Number(row.calories_kcal), Number(row.protein_g)]);
  await page.getByRole("button", { name: "Add food", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: /^Add to / });
  await dialog.getByRole("button", { name: "Quick add" }).click();
  const calories = dialog.getByLabel("Calories");
  const save = dialog.getByRole("button", { name: "Log quick add" });
  for (const [typed, message] of [
    ...UNCLEAR.map(
      (typed) => [typed, "Enter calories as a plain number"] as const
    ),
    ["", /^Enter calories$/] as const,
  ]) {
    await calories.fill(typed);
    await isTold(page, message, () => save.click());
    expect(await calories.inputValue()).toBe(typed);
  }
  await calories.fill("12,5");
  await dialog.getByLabel("Protein").fill("a lot");
  await isTold(page, "Enter protein as a plain number", () => save.click());
  expect(await quickAdds(), "saved although it was refused").toEqual([]);
  await dialog.getByLabel("Protein").fill("0,5");
  await save.click();
  await dialog.waitFor({ state: "detached" });
  expect(await quickAdds()).toEqual([[12.5, 0.5]]);

  // -- The day's weight.
  const weight = page.getByLabel("Weight in kg");
  const log = page.getByRole("button", { name: "Log weight" });
  const weights = async () =>
    (
      await sql`SELECT value FROM fitness_progress_measurements m
        JOIN fitness_progress_entries e ON e.id = m.entry_id
        WHERE e.user_id = ${nora.id} AND m.kind = 'weight' ORDER BY m.created_at`
    ).map((row) => Number(row.value));
  const openWeight = async () => {
    await page.getByRole("button", { name: "Weight", exact: true }).click();
    await weight.waitFor();
  };
  await openWeight();
  const before = await weights();
  const shown = await weight.getAttribute("placeholder");
  for (const [typed, message] of [
    ...UNCLEAR.map(
      (typed) => [typed, "Enter a weight as a plain number"] as const
    ),
    ["", /^Enter a weight$/] as const,
  ]) {
    await weight.fill(typed);
    await isTold(page, message, () => log.click());
  }
  expect(await weights(), "saved although it was refused").toEqual(before);
  await visit(page, HEALTH);
  await openWeight();
  expect(await weight.getAttribute("placeholder")).toBe(shown);
  await weight.fill("72,5");
  await isTold(page, "Weight logged", () => log.click());
  expect((await weights()).at(-1)).toBe(72.5);
  await visit(page, HEALTH);
  await openWeight();
  // The setup logged 70 today. The last one of a day counts, so that a
  // corrected weight is not averaged with the mistake (`dailyWeights`).
  await expect.poll(() => weight.getAttribute("placeholder")).toBe("72.5");
});
