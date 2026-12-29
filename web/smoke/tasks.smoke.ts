import type { Page } from "playwright-core";
import { expect } from "vitest";
import { type Account, newAccount, profileOf, sql, visit } from "./browser";
import { flow } from "./flow";
import { addTask } from "./tasks";

const TASKS = "/dashboard/productivity";

async function openInbox(titles: string[]) {
  const account = await newAccount("Tara");
  const context = await profileOf(account);
  for (const title of titles) {
    await addTask(context, { content: title });
  }
  const page = await context.newPage();
  await visit(page, `${TASKS}?view=inbox`);
  await row(page, titles.at(-1)!).waitFor();
  return { account, context, page };
}

const row = (page: Page, title: string) =>
  page.locator("[data-task-row]").filter({ hasText: title });

/** Those that are completed, once nothing more is on its way. */
async function completed(page: Page, account: Account): Promise<string[]> {
  await page.waitForLoadState("networkidle");
  // Longer than a second, wrong completion would take to be sent.
  await page.waitForTimeout(700);
  const rows = await sql`
    SELECT content FROM tasks WHERE user_id = ${account.id} AND checked
    ORDER BY content`;
  return rows.map((task) => task.content);
}

flow("add a task, and complete it with the tick", async () => {
  const { account, page } = await openInbox(["Alpha"]);
  await page.getByRole("button", { name: "Add task" }).first().click();
  const title = page.getByRole("combobox", { name: "Task name" });
  await title.fill("Buy stamps");
  await title.press("Enter");
  await row(page, "Buy stamps").waitFor();
  await row(page, "Buy stamps")
    .getByRole("button", { name: "Complete task" })
    .click();
  await row(page, "Buy stamps").waitFor({ state: "detached" });
  expect(await completed(page, account)).toEqual(["Buy stamps"]);
});

flow("E completes the task under the pointer", async () => {
  const { account, page } = await openInbox(["Alpha", "Bravo", "Charlie"]);
  await row(page, "Bravo").hover();
  await page.keyboard.press("e");
  await row(page, "Bravo").waitFor({ state: "detached" });
  expect(await completed(page, account)).toEqual(["Bravo"]);
});

flow("E on one task and then on another completes those two", async () => {
  const { account, page } = await openInbox([
    ...["Alpha", "Bravo", "Charlie", "Delta"],
  ]);
  await row(page, "Alpha").hover();
  await page.keyboard.press("e");
  await row(page, "Alpha").waitFor({ state: "detached" });
  await row(page, "Charlie").hover();
  await page.keyboard.press("e");
  expect(await completed(page, account)).toEqual(["Alpha", "Charlie"]);
});

flow(
  "E after a task was opened and closed completes the one under the pointer",
  async () => {
    const { account, page } = await openInbox(["Alpha", "Bravo", "Charlie"]);
    await row(page, "Alpha").getByText("Alpha").click();
    const dialog = page.getByRole("dialog");
    await dialog.waitFor();
    await dialog.getByRole("button", { name: "Close" }).first().click();
    await dialog.waitFor({ state: "detached" });
    await row(page, "Bravo").hover();
    await page.keyboard.press("e");
    expect(await completed(page, account)).toEqual(["Bravo"]);
  }
);

flow("E held down completes one task", async () => {
  const { account, page } = await openInbox([
    ...["Alpha", "Bravo", "Charlie", "Delta"],
  ]);
  await row(page, "Alpha").hover();
  // Down again without up is what a browser sends while a key is held.
  for (let i = 0; i < 40; i++) {
    await page.keyboard.down("e");
    await page.waitForTimeout(40);
  }
  await page.keyboard.up("e");
  expect(
    await completed(page, account),
    "completed while E was held on Alpha"
  ).toEqual(["Alpha"]);
});
