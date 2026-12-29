import { expect } from "vitest";
import { newAccount, profileOf } from "./browser";
import { flow } from "./flow";

flow(
  "the pinned SPA script policy allows only listed inline scripts",
  async () => {
    for (const account of [null, await newAccount("Sam")]) {
      const page = await (await profileOf(account)).newPage();
      await page.addInitScript(() => {
        const blocked: string[] = [];
        Object.assign(window, { blocked });
        document.addEventListener("securitypolicyviolation", (event) => {
          if (event.disposition === "enforce")
            blocked.push(event.effectiveDirective);
        });
      });
      const response = await page.goto(account ? "/dashboard" : "/");
      expect(response?.status()).toBe(200);
      const headers = response!.headers();
      const policy = headers["content-security-policy"]!;
      expect(policy).toContain("script-src-attr 'none'");
      const scripts = policy
        .split(";")
        .find((s) => s.trim().startsWith("script-src "))!;
      expect(scripts).not.toContain("'unsafe-inline'");
      expect(scripts).not.toContain("'unsafe-eval'");
      expect(scripts).not.toContain("'nonce-");
      expect(scripts).toContain("'wasm-unsafe-eval'");
      expect(scripts).toMatch(/'sha256-[A-Za-z0-9+/]{43}='/);
      expect(headers["cache-control"]).toContain("no-store");
      if (account)
        await page.getByRole("button", { name: account.name }).waitFor();
      else await page.locator("#integrations").waitFor();
      const blocked = () =>
        page.evaluate(
          () =>
            (window as Window & typeof globalThis & { blocked: string[] })
              .blocked
        );
      expect(await blocked()).toEqual([]);
      expect(
        await page.locator('[nonce], meta[property="csp-nonce"]').count()
      ).toBe(0);
      await page.evaluate(() => {
        const script = document.createElement("script");
        script.text = "document.title = 'Unexpected inline script'";
        document.head.appendChild(script);
      });
      await expect.poll(blocked).toEqual(["script-src-elem"]);
      expect(await page.title()).not.toBe("Unexpected inline script");
    }
  }
);

flow(
  "static files use the SPA policy and Rust errors are private JSON",
  async () => {
    const { request } = await profileOf(null);
    const manifest = await request.get("/manifest.json");
    expect(manifest.status()).toBe(200);
    const policy = manifest.headers()["content-security-policy"];
    expect(policy).toContain("script-src-attr 'none'");
    expect(policy).toContain("'sha256-");
    expect(policy).not.toContain("nonce-");
    const response = await request.get("/api/notifications/unread-count");
    expect(response.status()).toBe(401);
    const headers = response.headers();
    expect(headers["content-type"]).toContain("application/json");
    expect(headers["cache-control"]).toContain("no-store");
    expect(headers["x-content-type-options"]).toBe("nosniff");
  }
);
