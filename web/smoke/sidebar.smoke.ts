import type { Page } from "playwright-core";
import { expect } from "vitest";
import { newAccount, ORIGIN, profileOf, visit } from "./browser";
import { flow } from "./flow";

const SIDEBAR = "[data-slot=sidebar-container]";
/** The width animation is over well within this. */
const OPENING_MS = 400;

/** How far down each icon, the logo and the picture are, in pixels. */
const heights = (page: Page) =>
  page.locator(SIDEBAR).evaluate((sidebar) =>
    Array.from(
      sidebar.querySelectorAll(
        "[data-slot=kamille-mark], [data-sidebar=content] a svg, [data-slot=avatar]"
      ),
      (icon) => {
        const { top, height } = icon.getBoundingClientRect();
        return {
          name: icon.closest("a")?.getAttribute("href") ?? "account",
          middle: Math.round(top + height / 2),
        };
      }
    )
  );

const shows = (page: Page, state: "collapsed" | "expanded") =>
  page.locator(`${SIDEBAR}[data-state=${state}]`).waitFor();

/** Same place now, and all the while the sidebar gets wider or narrower. */
async function expectStill(
  page: Page,
  before: Awaited<ReturnType<typeof heights>>
) {
  for (const until = Date.now() + OPENING_MS; Date.now() < until;) {
    expect(await heights(page)).toEqual(before);
  }
}

for (const height of [900, 480]) {
  flow(
    `the sidebar opens without moving an icon at 1280×${height}`,
    async () => {
      const ada = await newAccount("Ada");
      const context = await profileOf(ada, {
        viewport: { width: 1280, height },
      });
      await context.addCookies([
        { name: "sidebar_state", value: "false", url: ORIGIN },
      ]);
      const page = await context.newPage();
      await visit(page, "/dashboard/integrations");
      await shows(page, "collapsed");

      const icon = page.locator(`${SIDEBAR} a[href="/dashboard/settings"] svg`);
      if (height < 900) {
        // Far down the list, which scrolls before the sidebar opens.
        await page
          .locator(`${SIDEBAR} [data-sidebar=content]`)
          .evaluate((list) => list.scrollTo(0, list.scrollHeight));
      }
      const rail = await heights(page);
      // The mark, eleven page links and the account picture.
      expect(rail).toHaveLength(13);

      // Pointed at on the rail, clicked once it has opened.
      const { x, y, width, height: tall } = (await icon.boundingBox())!;
      await page.mouse.move(x + width / 2, y + tall / 2);
      await shows(page, "expanded");
      await expectStill(page, rail);

      await page.keyboard.press("Escape");
      await shows(page, "collapsed");
      await expectStill(page, rail);

      await page.keyboard.press("ControlOrMeta+b");
      await shows(page, "expanded");
      await expectStill(page, rail);

      await page.mouse.down();
      await page.mouse.up();
      await page.waitForURL((url) =>
        url.pathname.startsWith("/dashboard/settings")
      );
    }
  );
}
