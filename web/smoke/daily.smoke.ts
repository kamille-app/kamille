import { expect } from "vitest";
import { newAccount, profileOf, sql, visit } from "./browser";
import { flow } from "./flow";
import { addWorkout, makeFriends, setUpNutrition } from "./social";

flow("log a food", async () => {
  const fay = await newAccount("Fay");
  const page = await (await profileOf(fay)).newPage();
  await visit(page, "/dashboard/health");
  await setUpNutrition(page);
  await page.getByRole("button", { name: "Add food", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: /^Add to / });
  await dialog.getByRole("button", { name: "Quick add" }).click();
  await dialog.getByPlaceholder("Label, optional").fill("Porridge");
  await dialog.getByLabel("Calories").fill("320");
  await dialog.getByRole("button", { name: "Log quick add" }).click();
  await page.getByText("Porridge").first().waitFor();
  await page.getByRole("group", { name: /^Calories 320 of/ }).waitFor();
});

flow("start a workout, tick a set and finish it", async () => {
  const walt = await newAccount("Walt");
  const page = await (await profileOf(walt)).newPage();
  // Only the API's explicit “no workout” answer permits starting one.
  const current = page.waitForResponse("**/api/fitness/live");
  await visit(page, "/dashboard/fitness/live");
  const response = await current;
  expect(response.status()).toBe(404);
  expect(await response.json()).toEqual({ error: "Workout not found" });
  await page.getByRole("button", { name: "Start workout" }).click();
  await page.getByRole("button", { name: "+ Add exercise" }).click();
  await page.getByLabel("Search exercises").fill("bench press");
  await page.getByRole("button", { name: /^Bench Press \(Barbell\)/ }).click();
  await page.getByLabel("Bench Press (Barbell) set 1 kg").fill("60");
  await page.getByLabel("Bench Press (Barbell) set 1 Reps").fill("8");
  await page.getByRole("button", { name: "Mark set complete" }).click();
  await page.getByRole("button", { name: "Finish", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Finish workout" });
  await dialog.getByLabel("Name").fill("Push day");
  await dialog.getByRole("button", { name: "Save workout" }).click();
  await page.waitForURL("**/dashboard/fitness/workouts/*");
  await page.getByRole("heading", { name: "Push day" }).first().waitFor();
  expect(
    await sql`SELECT title, visibility FROM activities WHERE user_id = ${walt.id}`
  ).toMatchObject([{ title: "Push day" }]);
  expect(
    await sql`SELECT 1 FROM fitness_live_workouts WHERE user_id = ${walt.id}`
  ).toHaveLength(0);
});

flow("like and comment on a friend's post", async () => {
  const lena = await newAccount("Lena");
  const max = await newAccount("Max");
  await makeFriends(lena, max);
  await addWorkout(max, "Lunch run");
  const page = await (await profileOf(lena)).newPage();
  await visit(page, "/dashboard/feed");
  const post = page.getByRole("article", { name: "Lunch run" });
  await post.getByRole("button", { name: "0 likes" }).click();
  await post.getByRole("button", { name: /^1 likes?$/ }).waitFor();
  await post.getByRole("button", { name: "0 comments" }).click();
  await post.getByPlaceholder("Add a comment...").fill("Well done!");
  await post.getByRole("button", { name: "Comment", exact: true }).click();
  await post.getByRole("paragraph").getByText("Well done!").waitFor();
  await post.getByRole("button", { name: /^1 comments?$/ }).waitFor();

  // What the friend finds.
  const other = await (await profileOf(max)).newPage();
  await visit(other, "/dashboard/feed");
  const own = other.getByRole("article", { name: "Lunch run" });
  await own.getByRole("button", { name: /^1 likes?$/ }).waitFor();
  await own.getByRole("button", { name: /^1 comments?$/ }).click();
  await own.getByText("Well done!").waitFor();
});
