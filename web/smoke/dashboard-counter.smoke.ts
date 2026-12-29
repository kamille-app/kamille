import { expect } from "vitest";
import { newAccount, profileOf, sql, visit } from "./browser";
import { flow } from "./flow";

for (const width of [390, 1280]) {
  flow("Private dashboard counter at " + width + "px", async () => {
    const me = await newAccount("Alice");
    const context = await profileOf(me, { viewport: { width, height: 860 } });
    const page = await context.newPage();
    await visit(page, "/dashboard");
    const today = page.getByTestId("today-row");
    const summary = page.getByTestId("week-summary");
    const tile = page
      .locator('li[aria-current="date"]')
      .getByTestId("day-tile");
    const log = today.getByRole("button", { name: /Log bowel movements now/i });
    await today.waitFor();
    expect(await page.getByText(/Bowel movements/i).count()).toBe(0);
    await sql`insert into account_feature_flags (user_id,flag,enabled_at) values (${me.id},'bowel_movement_tracking',now())`;
    await visit(page, "/dashboard");
    await log.waitFor();
    expect(await today.innerText()).toContain("None logged today");
    await log.click();
    await expect
      .poll(() => summary.textContent())
      .toContain("Bowel movements 1");
    await expect.poll(() => tile.textContent()).toContain("Bowel movements1");
    expect(await today.innerText()).toContain("Last at");
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth)
    ).toBeLessThanOrEqual(width);
    await today.getByRole("button", { name: "Undo", exact: true }).click();
    await expect
      .poll(() => summary.textContent())
      .toContain("Bowel movements 0");
    await log.click();
    await expect
      .poll(() => summary.textContent())
      .toContain("Bowel movements 1");
    await page.getByRole("button", { name: "Previous week" }).click();
    await expect
      .poll(() => summary.textContent())
      .toContain("Bowel movements 0");
    expect(await today.textContent()).toContain("Bowel movements 1");
    await log.click();
    await expect.poll(() => today.textContent()).toContain("Bowel movements 2");
    expect(await summary.textContent()).toContain("Bowel movements 0");
    await page.getByRole("button", { name: "This week", exact: true }).click();
    await expect
      .poll(() => summary.textContent())
      .toContain("Bowel movements 2");
    await sql`delete from account_feature_flags where user_id=${me.id}`;
    await visit(page, "/dashboard");
    await today.waitFor();
    expect(await page.getByText(/Bowel movements/i).count()).toBe(0);
    const [row] =
      await sql`select count(*)::int as n from bowel_movements where user_id=${me.id}`;
    expect(row!.n).toBe(2);
  });
}
