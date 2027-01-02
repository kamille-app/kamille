// Exercise only the published directory, without Vite or a backend.
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { createHash } from "node:crypto";
import {
  MAP_TILES,
  connectSources,
  enforcedContentSecurityPolicy,
} from "../../src/lib/http/content-security-policy.ts";
import { resolve, sep } from "node:path";
import { directPage } from "./edge/handler.ts";
import { hsts } from "./headers.ts";
import { chromium } from "playwright-core";
import { sourceCodeUrl } from "../../src/lib/source-code-url.ts";

const client = resolve(import.meta.dirname, "../../dist/spa/client");
const origin = "https://spa.invalid";
const api = process.env.VITE_KAMILLE_API_ORIGIN || origin;
const storage = process.env.VITE_KAMILLE_STORAGE_ORIGIN;
const shell = readFileSync(resolve(client, "index.html"), "utf8");
const [pattern, ...rules] = readFileSync(resolve(client, "_headers"), "utf8")
  .trim()
  .split("\n");
assert.equal(pattern, "/*");
const headers: Record<string, string> = {};
for (const rule of rules) {
  const separator = rule.indexOf(": ");
  assert.ok(separator > 0);
  headers[rule.slice(0, separator).trim()] = rule.slice(separator + 2);
}
assert.equal(
  headers["Strict-Transport-Security"],
  hsts(process.env.VITE_KAMILLE_HSTS)
);
const policy = headers["Content-Security-Policy"];
assert.equal(
  policy.replace(/ 'sha256-[A-Za-z0-9+/=]+'/g, ""),
  enforcedContentSecurityPolicy(
    undefined,
    connectSources(storage, process.env.VITE_KAMILLE_API_ORIGIN)
  )
);
assert.doesNotMatch(shell, /\bnonce=|csp-nonce/i);
const browser = await chromium.launch({
  args: ["--host-resolver-rules=MAP * ~NOTFOUND"],
});
try {
  const context = await browser.newContext({ serviceWorkers: "block" });
  const page = await context.newPage();
  page.setDefaultTimeout(8000);
  const failures: string[] = [];
  page.on("pageerror", (error) => failures.push(error.name));
  await page.addInitScript(() => {
    document.addEventListener("securitypolicyviolation", (event) => {
      console.error(
        "SPA CSP violation",
        event.effectiveDirective,
        event.blockedURI
      );
    });
  });
  page.on("console", (message) => {
    if (message.text().startsWith("SPA CSP violation"))
      failures.push(message.text());
  });

  // Verify the browser's own parsing of the published HTML independently.
  const scripts = await page.evaluate((html) => {
    const doc = new DOMParser().parseFromString(html, "text/html");
    return Array.from(
      doc.querySelectorAll("script:not([src])"),
      (tag) => tag.textContent
    );
  }, shell);
  assert.ok(scripts.length);
  const expected = scripts.map(
    (text) => `'sha256-${createHash("sha256").update(text).digest("base64")}'`
  );
  assert.deepEqual(policy.match(/'sha256-[^']+'/g), [...new Set(expected)]);

  // The JavaScript of a first visit, before compression, with a little room.
  const limits: [path: string, ready: string, limit: number][] = [
    ["/", "Bring your apps along.", 540_000],
    ["/privacy", "Privacy on this server", 530_000],
    ["/oauth/consent?state=test", "Not found", 520_000],
    ["/dashboard", "Complete Your Profile", 860_000],
  ];
  const chunkRule = readFileSync(
    resolve(import.meta.dirname, "../../Caddyfile"),
    "utf8"
  ).match(/@chunk \{[^}]*path_regexp (\S+)/)?.[1];
  assert.ok(chunkRule, "The Caddyfile names the files it caches for a year");
  for (const file of readdirSync(resolve(client, "assets"))) {
    if (/\.(?:js|css|wasm)$/.test(file))
      assert.match("/assets/" + file, new RegExp(chunkRule));
  }
  await Promise.all(
    limits.map(async ([path, ready, limit]) => {
      const visitor = await browser.newContext({ serviceWorkers: "block" });
      const tab = await visitor.newPage();
      let size = 0;
      const landing: string[] = [];
      await tab.route("**/*", (route) => {
        const { pathname } = new URL(route.request().url());
        if (route.request().isNavigationRequest())
          return route.fulfill({
            body: shell,
            contentType: "text/html; charset=utf-8",
            headers,
          });
        if (pathname === "/api/dashboard/bootstrap" && path === "/dashboard")
          return route.fulfill({
            json: { user: { id: "spa-test", name: "Test", email: "" } },
          });
        if (pathname.startsWith("/api/"))
          return route.fulfill({
            status: pathname === "/api/dashboard/bootstrap" ? 401 : 404,
            json: { error: "Not found" },
          });
        const file = resolve(client, "." + pathname);
        assert.ok(file.startsWith(client + sep) && existsSync(file), pathname);
        if (file.endsWith(".js")) size += statSync(file).size;
        if (/\/assets\/routes-[\w-]{8}\.(?:js|css)$/.test(pathname))
          landing.push(pathname);
        return route.fulfill({ path: file, headers });
      });
      await tab.goto(origin + path);
      await tab.getByText(ready).first().waitFor({ timeout: 8000 });
      await tab.waitForLoadState("networkidle");
      console.log(`${path} loads ${size} of at most ${limit} bytes of script`);
      assert.ok(size > 0, `${path} loads no script`);
      assert.ok(
        size <= limit,
        `${path} loads ${size} bytes of script on a first visit. The limit is ${limit}, ` +
          `so it is ${size - limit} bytes over. Look for a new import in the root layout ` +
          "or in this page, and load it when it is needed. Raise the limit in " +
          "scripts/spa/smoke.ts only for code that every visitor to this page needs."
      );
      // The shell comes from the landing page. Others must not load its files.
      assert.equal(landing.length, path === "/" ? 2 : 0, `${path}: ${landing}`);
      await visitor.close();
    })
  );

  let signedIn = false;
  let missingWorkout = false;
  const fixtures = new Map<string, unknown>([
    ["/api/reading/entries", { entries: [] }],
    ["/api/reading/catalog", { available: false }],
    ["/api/integrations/accounts", { accounts: [] }],
    ["/api/profile/get-picture", { picture: null }],
    [
      "/api/streak",
      {
        today: "2026-01-01",
        done: false,
        current: 0,
        longest: 0,
        total: 0,
        ended: null,
        days: [],
      },
    ],
    ["/api/notifications/unread-count", { unreadCount: 0 }],
  ]);
  await page.route("**/*", (route) => {
    const request = route.request();
    const { origin: host, pathname } = new URL(request.url());
    if (
      host === (pathname.startsWith("/api/") ? api : origin) &&
      request.method() === "GET"
    ) {
      if (pathname === "/api/dashboard/bootstrap") {
        if (signedIn) {
          return route.fulfill({
            json: {
              user: { id: "spa-test", name: "Test", email: "spa@example.com" },
            },
          });
        }
        return route.fulfill({ status: 401, json: {} });
      }
      if (pathname === "/api/profile/address") {
        assert.equal(new URL(request.url()).searchParams.get("id"), "test-id");
        return route.fulfill({ json: { username: "missing" } });
      }
      if (pathname === "/api/social/profile/missing") {
        return route.fulfill({ status: 404, json: {} });
      }
      if (pathname === "/api/oauth/consent") {
        assert.equal(new URL(request.url()).searchParams.get("state"), "a+b");
        return route.fulfill({
          status: 400,
          json: { error: "Invalid request" },
        });
      }
      if (signedIn && pathname === "/api/fitness/live") {
        return route.fulfill({
          status: 404,
          json: { error: missingWorkout ? "Workout not found" : "Not found" },
        });
      }
      if (signedIn && fixtures.has(pathname)) {
        return route.fulfill({ json: fixtures.get(pathname) });
      }
      if (request.isNavigationRequest() && directPage(pathname)) {
        return route.fulfill({
          body: shell,
          contentType: "text/html; charset=utf-8",
          headers,
        });
      }
      const file = resolve(client, "." + pathname);
      if (file.startsWith(client + sep) && existsSync(file)) {
        return route.fulfill({ path: file, headers });
      }
    }
    failures.push(request.method() + " " + pathname);
    return route.abort();
  });

  await page.goto(origin + "/privacy");
  await page
    .getByRole("heading", { name: "Privacy on this server", exact: true })
    .waitFor();
  await page.getByText(/Open Food Facts/).waitFor();
  assert.equal(await page.locator('a[href^="mailto:"]').count(), 0);

  const source = page.getByRole("link", { name: "Source code" });
  await source.waitFor();
  assert.equal(
    await source.getAttribute("href"),
    sourceCodeUrl(
      process.env.VITE_KAMILLE_REVISION,
      process.env.VITE_KAMILLE_SOURCE_URL
    )
  );

  await page.goto(origin + "/terms");
  await page
    .getByRole("heading", { name: "Using this server", exact: true })
    .waitFor();
  await page.getByText(/Ask this server’s administrator/).waitFor();
  assert.equal(await page.locator('a[href^="mailto:"]').count(), 0);

  // A release replaces the files of a page while this tab is open.
  const opened: string[] = [];
  page.on("request", (request) => {
    if (request.isNavigationRequest())
      opened.push(new URL(request.url()).pathname);
  });
  let released = false;
  const terms = /\/assets\/terms-[\w-]{8}\.js$/;
  await page.route(terms, (route) =>
    released && opened.length
      ? route.fallback()
      : route.fulfill({ status: 404, body: "" })
  );
  const openTerms = async (heading: string, onLine = true) => {
    await page.goto(origin + "/privacy");
    await page.evaluate(
      (value) => Object.defineProperty(navigator, "onLine", { value }),
      onLine
    );
    opened.length = 0;
    const missed = page.waitForResponse(
      (response) => terms.test(response.url()) && response.status() === 404
    );
    const link = page.getByRole("link", { name: "Terms", exact: true }).first();
    await link.hover();
    await missed;
    // Loading the page early for a link under the pointer must not reload.
    await page.waitForTimeout(200);
    assert.deepEqual(opened, []);
    await link.click();
    await page.getByRole("heading", { name: heading, exact: true }).waitFor();
    assert.equal(new URL(page.url()).pathname, "/terms");
  };
  // Without a connection there is nothing newer to load.
  await openTerms("Something went wrong", false);
  await page.waitForTimeout(500);
  assert.deepEqual(opened, []);
  released = true;
  await openTerms("Using this server");
  assert.deepEqual(opened, ["/terms"]);
  // The file is still missing after the reload, and again soon after that.
  released = false;
  await page.evaluate(() => sessionStorage.clear());
  await openTerms("Something went wrong");
  await page.waitForTimeout(500);
  assert.deepEqual(opened, ["/terms"]);
  await openTerms("Something went wrong");
  await page.waitForTimeout(500);
  assert.deepEqual(opened, []);
  await page.unroute(terms);

  // The code of the sign-in dialogs and the theme menu comes with the first
  // press, which still has to open them.
  await page.goto(origin + "/");
  const themes = page.getByRole("button", { name: "Toggle theme" });
  await themes.focus();
  await page.keyboard.press("Enter");
  const light = page.getByRole("menuitemcheckbox", { name: "Light" });
  await light.and(page.locator(":focus")).waitFor();
  await page.keyboard.press("Escape");
  await themes.and(page.locator(":focus")).waitFor();
  await themes.click();
  await light.click();
  await page.locator("html:not(.dark)").waitFor();
  await page.goto(origin + "/");
  await page.getByRole("button", { name: "Sign Up" }).first().click();
  await page.getByRole("dialog", { name: "Create Account" }).waitFor();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Sign In" }).last().click();
  await page.getByRole("dialog", { name: "Sign In" }).waitFor();
  await page.goto(origin + "/?auth=reset-password");
  await page.getByRole("dialog", { name: "Reset password" }).waitFor();
  assert.equal(await page.locator('[role="dialog"]').count(), 1);

  // Without a connection a press leaves the page as it is and says why. The
  // same button works once the connection is back.
  await page.goto(origin + "/");
  await page.locator("#integrations").waitFor();
  await context.setOffline(true);
  await page.getByRole("button", { name: "Sign In" }).first().click();
  await page.getByRole("alert").getByText("You're offline.").waitFor();
  assert.ok(await page.locator("#integrations").isVisible());
  await context.setOffline(false);
  await page.getByRole("button", { name: "Sign In" }).first().click();
  await page.getByRole("dialog", { name: "Sign In" }).waitFor();

  // A tab from before a release reloads for a missing dialog, then opens it.
  await page.goto(origin + "/");
  await page.evaluate(() => sessionStorage.clear());
  opened.length = 0;
  const dialogs = /\/assets\/auth-modals-[\w-]{8}\.js$/;
  await page.route(dialogs, (route) =>
    opened.length ? route.fallback() : route.fulfill({ status: 404, body: "" })
  );
  const signIn = page.getByRole("button", { name: "Sign In" }).first();
  const reloaded = page.waitForEvent("load");
  await signIn.click();
  await reloaded;
  assert.deepEqual(opened, ["/"]);
  await signIn.click();
  await page.getByRole("dialog", { name: "Sign In" }).waitFor();
  await page.unroute(dialogs);

  // These are document loads after backend redirects, including the
  // query strings the browser must retain across the static rewrite.
  await page.goto(origin + "/reset-password?token=local-test");
  await page.getByLabel("New password", { exact: true }).waitFor();
  await page.goto(origin + "/reset-password?error=INVALID_TOKEN");
  await page
    .getByText("This reset link is missing or no longer valid.")
    .waitFor();
  await page.goto(origin + "/oauth/consent?state=a%2Bb");
  await page.getByText("Invalid request", { exact: true }).waitFor();
  await page.goto(origin + "/u/id/test-id");
  await page.waitForURL(origin + "/u/missing");
  await page.getByText("Page not found", { exact: true }).first().waitFor();
  await page.goto(origin + "/logout");
  await page.getByText("You're not signed in.").waitFor();

  await page.goto(origin + "/dashboard/books");
  await page.waitForURL(
    (url) =>
      url.pathname === "/" &&
      url.searchParams.get("redirect") === "/dashboard/books"
  );
  await page.locator("#integrations").waitFor();

  signedIn = true;
  // A routing error must never trigger a POST for a fresh workout.
  await page.goto(origin + "/dashboard/fitness/live?start=true");
  await page
    .getByRole("heading", { name: "Workout isn't available" })
    .waitFor();
  missingWorkout = true;
  await page.goto(origin + "/dashboard/fitness/live");
  await page.getByRole("heading", { name: "No workout in progress" }).waitFor();

  await page.goto(origin + "/dashboard/books");
  await page
    .getByText("No books on this shelf yet.", { exact: false })
    .first()
    .waitFor();
  // The search window loads with its shortcut and keeps what is typed.
  await context.setOffline(true);
  await page.keyboard.press("Control+k");
  await page.locator("[data-sonner-toast]", { hasText: "offline" }).waitFor();
  assert.equal(await page.getByRole("dialog").count(), 0);
  await context.setOffline(false);
  await page.keyboard.press("Control+k");
  await page.keyboard.type("m");
  await page.getByRole("dialog", { name: "Search and commands" }).waitFor();
  assert.equal(await page.getByRole("combobox").inputValue(), "m");
  await page.keyboard.press("Escape");
  await page.getByRole("dialog").waitFor({ state: "detached" });
  // A second document announces logout. Only the fresh bootstrap 401
  // authorizes the tab to discard the open account.
  const other = await page.context().newPage();
  await other.route("**/*", (route) =>
    route.fulfill({ contentType: "text/html", body: "<!doctype html>" })
  );
  await other.goto(origin);
  signedIn = false;
  await other.evaluate(() => {
    const channel = new BroadcastChannel("kamille.account");
    channel.postMessage(null);
    channel.close();
  });
  await page.waitForURL((url) => url.pathname === "/");
  await page.locator("#integrations").waitFor();
  assert.equal(await page.getByText("No books on this shelf yet.").count(), 0);
  await other.close();
  assert.deepEqual(failures, []);
  // The page reaches the hosts it needs. Once storage is named, it reaches
  // no others. Without that setting every HTTPS host stays allowed.
  await page.route(
    (url) => url.pathname === "/connection",
    (route) =>
      route.fulfill({ headers: { "Access-Control-Allow-Origin": "*" } })
  );
  const connect = (url: string) =>
    page.evaluate(
      (address) =>
        new Promise<string>((resolve) => {
          document.addEventListener(
            "securitypolicyviolation",
            (event) => resolve(event.effectiveDirective),
            { once: true }
          );
          fetch(address).then(
            () => resolve("allowed"),
            () => setTimeout(() => resolve("failed"), 1000)
          );
        }),
      url
    );
  for (const host of [api, MAP_TILES, storage || "https://storage.invalid"])
    assert.equal(await connect(host + "/connection"), "allowed", host);
  const refused = storage ? "https://other.invalid/connection" : "data:,";
  assert.equal(await connect(refused), "connect-src", refused);
  // A control confirms Chromium actually enforces the response policy.
  const blocked = await page.evaluate(
    () =>
      new Promise<boolean>((resolve) => {
        document.addEventListener(
          "securitypolicyviolation",
          (event) => {
            resolve(
              event.blockedURI === "inline" &&
                event.effectiveDirective === "script-src-elem"
            );
          },
          { once: true }
        );
        const script = document.createElement("script");
        script.textContent = "document.title = 'Unexpected inline script'";
        document.head.appendChild(script);
        setTimeout(() => resolve(false), 1000);
      })
  );
  assert.ok(blocked, "An unlisted inline script must trigger CSP");
  console.log(
    "SPA passed CSP, connections, Privacy, script sizes, missing page files, sign-in dialogs, no connection, search, password reset, consent, profile redirect, live workouts, Books and logout."
  );
} finally {
  await browser.close();
}
