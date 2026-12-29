import { expect } from "vitest";
import { newAccount, profileOf } from "./browser";
import { flow } from "./flow";

flow(
  "keeps personal responses out of HTTP caches in the built app",
  async () => {
    const signedIn = await profileOf(await newAccount("Pat"));
    const signedOut = await profileOf(null);
    for (const [client, path, status] of [
      [signedIn, "/api/auth/get-session", 200],
      [signedIn, "/dashboard", 200],
      [signedIn, "/api/notifications/unread-count", 200],
      [signedIn, "/api/nutrition/day?date=2026-12-22", 200],
      [signedOut, "/api/notifications/unread-count", 401],
      [signedOut, "/dashboard", 200],
      [signedOut, "/api/dashboard/bootstrap", 401],
      [signedIn, "/api/dashboard/bootstrap", 200],
    ] as const) {
      const response = await client.request.get(path, { maxRedirects: 0 });
      expect(response.status(), path).toBe(status);
      expect(response.headers()["cache-control"], path).toMatch(
        /\bno-store\b/i
      );
    }
    // The static document must be identical regardless of the cookie.
    const guest = await signedOut.request.get("/dashboard");
    const member = await signedIn.request.get("/dashboard");
    expect(await member.text()).toBe(await guest.text());
    const manifest = await signedIn.request.get("/manifest.json");
    expect(manifest.headers()["cache-control"]).toContain("public");
  }
);

flow(
  "finishes a missing playlist response before leaving the page",
  async () => {
    const page = await (await profileOf(await newAccount("Nia"))).newPage();
    const endpoint = "/api/integrations/spotify/playlists/none";
    const statuses: number[] = [];
    const finished: string[] = [];
    page.on("response", (response) => {
      if (new URL(response.url()).pathname === endpoint)
        statuses.push(response.status());
    });
    page.on("requestfinished", (request) => {
      if (new URL(request.url()).pathname === endpoint)
        finished.push(request.method());
    });
    await page.goto("/dashboard/music/playlists/none");
    await page
      .getByRole("heading", { name: "Playlist not found", exact: true })
      .waitFor();
    expect(statuses).toEqual([404]);
    await expect.poll(() => [...finished], { timeout: 4_000 }).toEqual(["GET"]);
    await page.waitForLoadState("networkidle", { timeout: 4_000 });
  }
);
