import { expect } from "vitest";
import { newAccount, PHONE, profileOf, sql, visit } from "./browser";
import { overlappingControls } from "./controls";
import { flow } from "./flow";
import { addWorkout, makeFriends, setUpNutrition } from "./social";
import { addTask } from "./tasks";

const INBOX = "/dashboard/productivity?view=inbox";

flow(
  "phone: the arrow of a task shows its subtasks, and completes nothing",
  async () => {
    const paul = await newAccount("Paul");
    const context = await profileOf(paul, PHONE);
    const trip = await addTask(context, { content: "Pack bags" });
    await addTask(context, { content: "Passport", parentTaskId: trip });
    const page = await context.newPage();
    await visit(page, INBOX);
    const subtask = page.getByText("Passport");
    await subtask.waitFor();

    // In the middle, and at each side, where a neighbour could reach over it.
    for (const across of [0.5, 0.05, 0.95]) {
      for (const [label, state] of [
        ["Hide subtasks", "detached"],
        ["Show subtasks", "visible"],
      ] as const) {
        const arrow = page.getByRole("button", { name: label });
        const box = (await arrow.boundingBox())!;
        await page.touchscreen.tap(
          box.x + box.width * across,
          box.y + box.height / 2
        );
        await subtask.waitFor({ state });
        // A completed task takes its subtask off the page as well.
        await page.waitForLoadState("networkidle");
        expect(
          await sql`SELECT content FROM tasks
          WHERE user_id = ${paul.id} AND checked`,
          `completed by a tap on "${label}"`
        ).toHaveLength(0);
      }
    }
  }
);

flow("phone: no control's tap area covers a neighbour's", async () => {
  const paul = await newAccount("Paul");
  const olga = await newAccount("Olga");
  await makeFriends(paul, olga);
  await addWorkout(paul, "Morning run");
  await addWorkout(olga, "Evening run");
  const context = await profileOf(paul, PHONE);
  const trip = await addTask(context, { content: "Pack bags" });
  await addTask(context, { content: "Passport", parentTaskId: trip });
  await addTask(context, { content: "Water the plants" });
  const page = await context.newPage();

  await visit(page, INBOX);
  await page.getByText("Passport").waitFor();
  const tasks = await overlappingControls(page);

  await visit(page, "/dashboard/feed");
  const post = page.getByRole("article", { name: "Evening run" });
  await post.getByRole("button", { name: "comments" }).tap();
  await post.getByPlaceholder("Add a comment...").fill("Nice");
  await post.getByRole("button", { name: "Comment", exact: true }).tap();
  await post.getByRole("button", { name: /^1 comments?$/ }).waitFor();
  const feed = await overlappingControls(page);

  await visit(page, "/dashboard/health");
  await setUpNutrition(page);
  await page.waitForLoadState("networkidle");
  const health = await overlappingControls(page);

  expect({ tasks, feed, health }).toEqual({ tasks: [], feed: [], health: [] });
});
