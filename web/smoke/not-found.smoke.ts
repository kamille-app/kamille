import { expect } from "vitest";
import { newAccount, profileOf } from "./browser";
import { flow } from "./flow";

flow(
  "a missing page still offers the right home inside and outside the app",
  async () => {
    for (const account of [null, await newAccount("Alex")]) {
      const page = await (await profileOf(account)).newPage();
      const unknown = await page.request.get("/this-page-does-not-exist");
      expect(unknown.status()).toBe(404);
      expect(unknown.headers()["content-type"]).toContain("application/json");
      // A known SPA route with a missing resource renders the home link.
      const response = await page.goto("/u/nobody-smoke");
      expect(response?.status()).toBe(200);
      await page
        .getByRole("heading", { name: "Page not found", exact: true })
        .waitFor();
      const message = page
        .getByRole("button", { name: "Go back", exact: true })
        .locator("..");
      const home = message.getByRole("link", { name: "Home", exact: true });
      await expect
        .poll(() => home.getAttribute("href"))
        .toBe(account ? "/dashboard" : "/");
      await home.click();
      await page.waitForURL(account ? "/dashboard" : "/");
    }
  }
);
