/** Upcoming scrolls under its dates, which stick to the top of the page. */
import type { Page } from "playwright-core";
import { expect } from "vitest";
import { newAccount, PHONE, profileOf, visit } from "./browser";
import { overlappingControls, standStill } from "./controls";
import { flow } from "./flow";
import { addTask } from "./tasks";

const DAYS = 12;

/** In the time zone of the browser. */
const dayFromNow = (days: number) =>
  new Date(Date.now() + days * 86_400_000).toLocaleDateString("sv", {
    timeZone: "Europe/Oslo",
  });

/** Where things are, and what is wrong with it, at this place of the page. */
async function look(page: Page) {
  // The week that is marked follows the page.
  await page.waitForTimeout(150);
  return await page.evaluate(() => {
    const wrong: string[] = [];
    const strip = document.querySelector("[data-slot=upcoming-strip]")!;
    const chrome = document.querySelector("[data-slot=app-chrome]")!;
    const dates = strip.getBoundingClientRect();
    const bar = chrome.getBoundingClientRect();
    const isPhone = window.innerWidth < 1024;
    const search = chrome
      .querySelector("[aria-label='Quick actions'] button")!
      .getBoundingClientRect();
    const at = (x: number, y: number) => document.elementFromPoint(x, y);

    if (
      !/^(rgb\(|oklch\([^/]*\)$|color\([^/]*\)$)/.test(
        getComputedStyle(strip).backgroundColor
      )
    ) {
      wrong.push("the dates are see-through");
    }
    // Nothing of a task shows from where the dates start upwards.
    const isStuck =
      window.scrollY > 0 && dates.top <= (isPhone ? bar.bottom + 4 : 1);
    if (isStuck) {
      for (let y = isPhone ? bar.top + 1 : 1; y < dates.bottom; y += 3) {
        for (const across of [0.05, 0.3, 0.6, 0.95]) {
          const row = at(dates.left + dates.width * across, y)?.closest(
            "[data-task-row]"
          );
          if (row) {
            wrong.push(
              `"${(row as HTMLElement).innerText.trim()}" shows at ${y} px, above or behind the dates`
            );
          }
        }
      }
    }
    // What can be seen of ticks and of the bar's buttons can be pressed.
    const tabs = document
      .querySelector("nav[aria-label=Primary]")!
      .getBoundingClientRect();
    const bottom = tabs.height > 0 ? tabs.top : window.innerHeight;
    let ticks = 0;
    for (const tick of document.querySelectorAll(
      "[data-task-row] button[aria-label^='Complete']"
    )) {
      const { left, top, width, height } = tick.getBoundingClientRect();
      if (
        (isStuck && top < dates.bottom) ||
        top < 0 ||
        top + height > Math.min(bottom, window.innerHeight) - 2
      ) {
        continue;
      }
      ticks++;
      const hit = at(left + width / 2, top + height / 2);
      if (!hit || !(tick.contains(hit) || hit === tick)) {
        wrong.push(
          `${hit?.tagName} "${hit?.getAttribute("aria-label") ?? hit?.className}" covers the tick of ${tick.getAttribute("aria-label")}`
        );
      }
    }
    for (const button of chrome.querySelectorAll("button")) {
      const { left, top, width, height } = button.getBoundingClientRect();
      if (width > 0 && top >= 0) {
        const hit = at(left + width / 2, top + height / 2);
        if (!hit || !button.contains(hit)) {
          wrong.push(
            `${hit?.tagName} covers "${button.getAttribute("aria-label") ?? button.innerText}" of the bar`
          );
        }
      }
    }
    return {
      wrong,
      ticks,
      isStuck,
      datesTop: Math.round(dates.top),
      barBottom: Math.round(bar.bottom),
      searchBottom: Math.round(search.bottom),
      scrolled: Math.round(window.scrollY),
    };
  });
}

for (const [device, options] of [
  ["a phone", PHONE],
  ["a laptop", { viewport: { width: 1280, height: 800 } }],
] as const) {
  flow(`upcoming: on ${device}, tasks scroll under the dates`, async () => {
    const uma = await newAccount("Uma");
    const context = await profileOf(uma, options);
    await Promise.all(
      Array.from({ length: DAYS * 2 }, (_, i) =>
        addTask(context, {
          content: `Task ${i + 1}`,
          due: { date: dayFromNow(Math.floor(i / 2)) },
        })
      )
    );
    const page = await context.newPage();
    await visit(page, "/dashboard/productivity?view=upcoming");
    await page.getByText("Task 1", { exact: true }).waitFor();
    expect(await overlappingControls(page)).toEqual([]);

    const wrong: string[] = [];
    let last = await look(page);
    expect(last.searchBottom, "the search shows at first").toBeGreaterThan(0);
    let ticks = 0;
    for (let to = 0; to <= 1200; to += 60) {
      await page.evaluate(
        (top) => window.scrollTo({ top, behavior: "instant" }),
        to
      );
      last = await look(page);
      ticks += last.ticks;
      wrong.push(
        ...last.wrong.map((what) => `scrolled by ${last.scrolled} px: ${what}`)
      );
    }
    await standStill(page);
    expect(wrong).toEqual([]);
    expect(ticks, "ticks looked at").toBeGreaterThan(40);
    expect(last.scrolled).toBeGreaterThan(600);
    expect(last.isStuck, "the dates stick").toBe(true);
    if (device === "a laptop") {
      expect(last.datesTop).toBe(0);
      expect(last.searchBottom, "the search has scrolled away").toBeLessThan(0);
    } else {
      expect(Math.abs(last.datesTop - last.barBottom)).toBeLessThanOrEqual(4);
    }
  });
}
