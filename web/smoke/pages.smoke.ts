import type { Page } from "playwright-core";
import { expect } from "vitest";
import { newAccount, ORIGIN, profileOf, visit } from "./browser";
import { standStill } from "./controls";
import { flow } from "./flow";
import { addWorkout, makeFriends } from "./social";
import { addTask } from "./tasks";

/** Answers that say "there is none", not that something went wrong. */
const NOT_AN_ERROR = [
  // No workout is in progress.
  { status: 404, path: "/api/fitness/live" },
];

/**
 * Real errors that nobody notices, so they do not fail the suite.
 *
 * Going to an address that sends on to another one (Settings) starts a
 * second page transition while the first one runs. The browser then drops the
 * first, and TanStack Router leaves that promise without a handler.
 */
const HARMLESS = ["threw Transition was skipped"];

/** Everything that goes wrong on the page from now on, by page. */
function watch(page: Page) {
  const wrong: string[] = [];
  const add = (what: string) =>
    wrong.push(`${new URL(page.url()).pathname}: ${what}`);
  page.on("pageerror", (error) => add(`threw ${error.message}`));
  page.on("console", (message) => {
    // A failed request also shows here, without saying which.
    if (
      message.type() === "error" &&
      !message.text().startsWith("Failed to load resource")
    ) {
      add(`logged ${message.text()}`);
    }
  });
  page.on("requestfailed", (request) => {
    const reason = request.failure()?.errorText;
    // Leaving a page ends what it was still loading.
    if (reason !== "net::ERR_ABORTED") {
      add(`${request.method()} ${request.url()} ${reason}`);
    }
  });
  page.on("response", (response) => {
    const { pathname } = new URL(response.url());
    const isFine = NOT_AN_ERROR.some(
      (fine) => fine.path === pathname && fine.status === response.status()
    );
    if (response.status() >= 400 && !isFine) {
      add(`${response.request().method()} ${pathname} ${response.status()}`);
    }
  });
  return wrong;
}

for (const theme of ["light", "dark"] as const) {
  flow(
    `every page in the sidebar loads without an error, ${theme}`,
    async () => {
      const ada = await newAccount("Ada");
      const ben = await newAccount("Ben");
      await makeFriends(ada, ben);
      await addWorkout(ada, "Morning run");
      await addWorkout(ben, "Evening run");
      const context = await profileOf(ada, { colorScheme: theme });
      await addTask(context, { content: "Water the plants" });
      const page = await context.newPage();
      const wrong = watch(page);

      await visit(page, "/dashboard");
      expect(
        await page.evaluate(() =>
          document.documentElement.classList.contains("dark")
        )
      ).toBe(theme === "dark");
      const links = await page
        .locator("[data-slot=sidebar-container] a[href]")
        .evaluateAll((all) =>
          all.map((link) => (link as HTMLAnchorElement).href)
        );
      const paths = [...new Set(links)].map((link) => {
        expect(new URL(link).origin).toBe(ORIGIN);
        return link.slice(ORIGIN.length);
      });
      expect(paths).toEqual(
        expect.arrayContaining([
          "/dashboard",
          "/dashboard/feed",
          "/dashboard/productivity",
          "/dashboard/travel",
          "/dashboard/fitness",
          "/dashboard/health",
          "/dashboard/music",
          "/dashboard/books",
          "/dashboard/movies",
          "/dashboard/analytics",
          "/dashboard/integrations",
          "/dashboard/settings",
        ])
      );

      // Opened by address, and then by a click, which loads other code.
      for (const path of paths) {
        await visit(page, path);
        await page.getByRole("main").first().waitFor();
      }
      for (const path of paths) {
        await page
          .locator(`[data-slot=sidebar-container] a[href="${path}"]`)
          .last()
          .click();
        await page.waitForURL((url) => url.pathname.startsWith(path));
        await page.waitForLoadState("networkidle");
        // Settings goes on to another address after this one.
        await standStill(page);
      }
      const isHarmless = (what: string) =>
        HARMLESS.some((known) => what.includes(known));
      for (const what of wrong.filter(isHarmless)) {
        console.log(`Known and harmless: ${what}`);
      }
      expect(wrong.filter((what) => !isHarmless(what))).toEqual([]);
    }
  );
}
