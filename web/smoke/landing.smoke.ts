import { expect } from "vitest";
import { PHONE, profileOf, visit } from "./browser";
import { standStill } from "./controls";
import { flow } from "./flow";
import { slipsOf } from "./looks";

flow("a visitor can explore the illustrated week on a phone", async () => {
  const context = await profileOf(null, {
    ...PHONE,
    colorScheme: "dark",
    reducedMotion: "reduce",
  });
  const page = await context.newPage();
  await visit(page, "/");

  // A fresh visitor used to load the dashboard shell and calendar too.
  // Count decoded bytes so gzip settings and chunk names do not matter.
  const initialJs = await page.evaluate(() =>
    (performance.getEntriesByType("resource") as PerformanceResourceTiming[])
      .filter((entry) => new URL(entry.name).pathname.endsWith(".js"))
      .reduce((total, entry) => total + entry.decodedBodySize, 0)
  );
  const saturday = page.getByRole("radio", { name: "Sat 16" });
  await page.locator("label").filter({ has: saturday }).tap();
  await page.getByRole("button", { name: "Open Saturday’s diary" }).tap();
  await page.getByRole("button", { name: /Trail run/ }).waitFor();
  await standStill(page);
  const trail = page.locator('[data-layer="trail"]');
  const opacity = () => trail.evaluate((el) => getComputedStyle(el).opacity);
  expect(await opacity()).toBe("1");
  expect(await slipsOf(page)).toEqual([]);

  await page.getByRole("button", { name: /Fill the water bottle/ }).tap();
  expect(await opacity()).toBe("0");
  await page.getByRole("button", { name: "Back to the week" }).tap();
  await page.getByText("1 of 2", { exact: true }).waitFor();
  expect(await saturday.isChecked()).toBe(true);
  expect(await opacity()).toBe("1");

  expect(initialJs).toBeGreaterThan(0);
  expect(initialJs).toBeLessThan(540_000);
});
