/** Tables whose content depends on who looks. */
import { expect } from "vitest";
import { newAccount, profileOf, sql, visit } from "./browser";
import { flow } from "./flow";

flow("Integrations: no Apple Health for who never connected it", async () => {
  const hana = await newAccount("Hana");
  const page = await (await profileOf(hana)).newPage();
  await visit(page, "/dashboard/integrations");
  await page.getByText("Todoist").first().waitFor();
  // The catalog also contains WHOOP but the fixture has no credentials for it.
  expect(
    await page.getByRole("row").filter({ hasText: /whoop/i }).count()
  ).toBe(0);
  const row = page.getByRole("row").filter({ hasText: "Apple Health" });
  expect(await row.count()).toBe(0);

  // The same account once it has: or the line above would prove nothing.
  await sql`INSERT INTO apple_health_connections (user_id) VALUES (${hana.id})`;
  await visit(page, "/dashboard/integrations");
  await row.waitFor();
});
