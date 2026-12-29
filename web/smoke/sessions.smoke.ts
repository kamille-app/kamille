/** Who is let in, and who no longer is. */
import { request } from "playwright-core";
import { expect } from "vitest";
import {
  freshNetwork,
  newAccount,
  ORIGIN,
  PASSWORD,
  profileOf,
  visit,
} from "./browser";
import { flow } from "./flow";

flow(
  "a new password signs the other window out on its next request",
  async () => {
    const nell = await newAccount("Nell");
    const here = await (await profileOf(nell)).newPage();
    // Another browser, with a sign-in of its own.
    const there = await (await profileOf(nell)).newPage();
    await visit(there, "/dashboard");

    await visit(here, "/dashboard/settings/account");
    await here.getByLabel("Current Password").fill(PASSWORD);
    await here
      .getByLabel("New Password", { exact: true })
      .fill("another syrup 43");
    await here.getByLabel("Confirm New Password").fill("another syrup 43");
    await here.locator("form:has(#current-password) [type=submit]").click();
    await here.getByText(/^Password changed/).waitFor();

    const next = await there.request.get("/api/notifications/unread-count");
    expect(next.status(), "the other window's next request").toBe(401);
    await there.goto("/dashboard");
    await there.getByRole("button", { name: "Sign In" }).first().waitFor();
    // The window that changed it stays signed in.
    await visit(here, "/dashboard");
    await here.getByRole("button", { name: nell.name }).waitFor();
  }
);

flow(
  "after five wrong passwords, the sixth try is told to wait or to reset",
  async () => {
    const will = await newAccount("Will");
    const context = await profileOf(null);
    const page = await context.newPage();
    await page.goto("/");
    await page.getByRole("button", { name: "Sign In" }).first().click();
    const dialog = page.getByRole("dialog");
    await dialog.getByLabel("Email").fill(will.email);
    const messages: string[] = [];
    for (let i = 1; i <= 6; i++) {
      // Another network for each: one network gets three tries in 10 seconds.
      await freshNetwork();
      await dialog.getByLabel("Password").fill(`wrong password ${i}`);
      const answered = page.waitForResponse("**/api/auth/sign-in/email");
      await dialog
        .getByRole("button", { name: "Sign In", exact: true })
        .click();
      messages.push((await (await answered).json()).message);
    }
    expect(new Set(messages.slice(0, 5)).size).toBe(1);
    expect(messages[5], "the sixth message").toMatch(
      /^Too many wrong passwords\. Try again in \d+ seconds?.*reset your password/
    );
    await page.getByText(messages[5]!).first().waitFor();
    await dialog.getByRole("button", { name: "Forgot password?" }).waitFor();
  }
);

flow(
  "the website's cookie does not open the app's API, nor the app's token the website",
  async () => {
    const iris = await newAccount("Iris");
    const context = await profileOf(iris);
    const cookie = (await context.cookies()).find(({ name }) =>
      name.endsWith("session_token")
    );
    if (!cookie) {
      throw new Error("There is no session cookie");
    }
    // As an app asks: without what a browser, or Node's fetch, adds.
    const asApp = async (headers: Record<string, string>) =>
      await request.newContext({
        baseURL: ORIGIN,
        extraHTTPHeaders: headers,
      });
    const home = async (headers: Record<string, string>) =>
      (await asApp(headers)).get("/api/v1/home?timeZone=Europe/Oslo");

    await freshNetwork();
    const signedIn = await (
      await asApp({})
    ).post("/api/auth/sign-in/email", {
      data: { email: iris.email, password: PASSWORD },
    });
    const token = signedIn.headers()["set-auth-token"];
    if (!token) {
      throw new Error(`No token: ${signedIn.status()}`);
    }
    expect((await home({ authorization: `Bearer ${token}` })).status()).toBe(
      200
    );

    const asCookie = await home({ cookie: `${cookie.name}=${cookie.value}` });
    expect(asCookie.status(), "the cookie as a cookie").toBe(401);

    const app = await (await profileOf(null)).newPage();
    await app.context().addCookies([{ ...cookie, value: token }]);
    await app.goto("/dashboard");
    await app.locator("#integrations").waitFor();
    expect(
      new URL(app.url()).pathname,
      "a page opened with the app's token as the cookie"
    ).toBe("/");
    expect(
      (await app.request.get("/api/notifications/unread-count")).status()
    ).toBe(401);
    const asToken = await home({ authorization: `Bearer ${cookie.value}` });
    expect(asToken.status(), "the cookie's value as a token").toBe(401);
  }
);
