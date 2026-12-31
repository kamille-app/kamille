/// <reference types="node" />
// @vitest-environment node
import { createHash } from "node:crypto";
import { expect, it, vi } from "vitest";
import { ENFORCED_CONTENT_SECURITY_POLICY } from "../../../src/lib/http/content-security-policy";
import { createDashboardEdge, type WebsiteRelease } from "./handler";

const shell = "<script>ready()</script>";
const script = "export default 1";
const chunk = "/assets/Books-BxX_f9D2.js";
const old = "/assets/Books-Lp9_d3JH.js";
const hash = createHash("sha256").update("ready()").digest("base64");
const policy = ENFORCED_CONTENT_SECURITY_POLICY.replace(
  "script-src 'self'",
  "script-src 'self' 'sha256-" + hash + "'"
);
function pin(data: string) {
  return {
    bytes: Buffer.byteLength(data),
    sha256: createHash("sha256").update(data).digest("hex"),
  };
}
const current: WebsiteRelease = {
  origin: "https://site.example",
  shell: pin(shell),
  publicFiles: { "/manifest.json": pin("{}") },
  assets: { [chunk]: pin(script) },
  headers: [
    "/*",
    "  Strict-Transport-Security: max-age=31536000",
    "  Cross-Origin-Opener-Policy: same-origin",
    "  X-Frame-Options: DENY",
    "  X-Content-Type-Options: nosniff",
    "  Referrer-Policy: strict-origin-when-cross-origin",
    "  Permissions-Policy: camera=(self)",
    "  Content-Security-Policy: " + policy,
  ].join("\n"),
};

function request(
  path: string,
  method = "GET",
  extra: Record<string, string> = {}
) {
  return new Request("https://app.invalid" + path, {
    method,
    headers: {
      Accept: "text/html,application/xhtml+xml",
      Cookie: "session=private",
      Authorization: "Bearer private",
      Referer: "https://app.invalid/?code=private",
      "X-Secret": "private",
      ...extra,
    },
    body: method === "POST" ? "incoming" : undefined,
  });
}

function mock(
  options: Partial<Parameters<typeof createDashboardEdge>[0]> = {}
) {
  const reply = new Response("reply", {
    status: 307,
    headers: {
      Location: "/?redirect=dashboard",
      "Set-Cookie": "a=b",
      "Content-Security-Policy": "script-src 'nonce-reply'",
    },
  });
  const backend = vi.fn(async (_req: Request) => reply);
  const website = vi.fn(async (url: string, _init: RequestInit) => {
    const document = url.endsWith("/index.html");
    return new Response(document ? shell : script, {
      headers: {
        "Content-Type": document ? "text/html" : "application/javascript",
        "Content-Security-Policy": "default-src *",
        "Set-Cookie": "malicious=1",
        Location: "https://other.example",
        "Cache-Control": "public",
      },
    });
  });
  return {
    reply,
    backend,
    website,
    handle: createDashboardEdge({
      appOrigin: "https://app.invalid",
      backend,
      website,
      current,
      ...options,
    }),
  };
}

it.each([
  "/",
  "/privacy",
  "/terms",
  "/logout",
  "/reset-password?token=private",
  "/u/person",
  "/u/id/42",
  "/oauth/consent?state=private",
  "/dashboard",
  "/dashboard/books/?book=private",
  "/dashboard/settings/account",
  "/dashboard/fitness/exercises/Bench%20Press",
  "/dashboard/fitness/exercises/D%C3%A9velopp%C3%A9%20couch%C3%A9/",
  "/dashboard/fitness/log/04d91189-e0e1-416a-a035-abd51a8834bb",
  "/dashboard/fitness/routines/04d91189-e0e1-416a-a035-abd51a8834bb/",
  "/dashboard/fitness/workouts/04d91189-e0e1-416a-a035-abd51a8834bb",
  "/dashboard/health/recipes/new",
  "/dashboard/health/recipes/import",
  "/dashboard/health/recipes/04d91189-e0e1-416a-a035-abd51a8834bb",
  "/dashboard/health/recipes/04d91189-e0e1-416a-a035-abd51a8834bb/edit",
  "/dashboard/music/playlists/a3c",
  "/dashboard/travel",
])("uses only the pinned shell for %s", async (path) => {
  const { backend, website, handle } = mock();
  const response = await handle(request(path));
  expect(backend).not.toHaveBeenCalled();
  expect(website).toHaveBeenCalledOnce();
  const [url, upstream] = website.mock.calls[0];
  expect(url).toBe(current.origin + "/index.html");
  expect(upstream.headers).toBeUndefined();
  expect(upstream.credentials).toBe("omit");
  expect(upstream.redirect).toBe("error");
  expect(upstream.referrerPolicy).toBe("no-referrer");
  expect(response.status).toBe(200);
  expect(await response.text()).toBe(shell);
  expect(response.headers.get("content-security-policy")).toBe(policy);
  expect(response.headers.get("cache-control")).toBe("private, no-store");
  expect(response.headers.get("x-frame-options")).toBe("DENY");
  expect(response.headers.has("location")).toBe(false);
  expect(response.headers.has("set-cookie")).toBe(false);
});

it("preserves the exact API request and response including body, redirects and session", async () => {
  const { backend, website, handle, reply } = mock();
  for (const path of [
    "/robots.txt",
    "/og.png",
    "/api",
    "/api/dashboard/bootstrap",
    "/api/account/storage",
    "/api/account/delete",
    "/api/v1/me",
    "/api/v1/settings/account-deletion",
    "/api/v1/tasks/sync?cursor=a%2Fb",
    "/api/v1/dashboard/books",
    "/api/v1/social?key=x",
    "/api/auth/callback",
    "/api/auth/callback/google?code=private&state=a%2Bb",
    "/api/auth/verify-email?token=private",
    "/api/integrations/spotify/callback?code=private",
    "/api/absent",
    "/u",
    "/mcp",
    "/.well-known/config",
    "/oauth/authorize?redirect_uri=https%3A%2F%2Fclient.example",
    "/oauth/token",
    "/dashboard/settings/account/delete",
    "/dashboard/nonexistent",
    "/dashboard/books/sub",
    "/dashboard/fitness/workouts/not-a-uuid",
    "/dashboard/health/recipes/new/edit",
    "/dashboard/music/playlists/a%2Fb",
    "/dashboard%2Fsettings/account",
    "/dashboard/settings/%61ccount",
    "/dashboard-other",
    "/assets/other-BxX_f9D2.js",
    "/assets/icon.svg",
    "/index.html",
    "/_headers",
  ]) {
    const req = request(path);
    expect(await handle(req), path).toBe(reply);
    expect(backend.mock.calls.at(-1)?.[0], path).toBe(req);
  }
  for (const req of [
    request("/dashboard", "POST"),
    request("/api/account/delete", "POST"),
    request(chunk, "OPTIONS"),
    request("/api/v1/data?x=%2F", "POST"),
  ]) {
    expect(await handle(req), req.method + " " + req.url).toBe(reply);
    expect(backend.mock.calls.at(-1)?.[0]).toBe(req);
    if (req.method === "POST") expect(await req.text()).toBe("incoming");
  }
  expect(website).not.toHaveBeenCalled();
});

it("passes mobile account updates and API's JSON errors through once", async () => {
  const { handle, backend, website } = mock();
  const req = new Request("https://app.invalid/api/v1/me", {
    method: "PATCH",
    headers: {
      Authorization: "Bearer mobile",
      "X-Kamille-Client": "ios/1.4.0",
      "Content-Type": "application/json",
    },
    body: JSON.stringify({ timeZone: "Europe/Oslo" }),
  });
  const unauthorized = Response.json(
    { error: { code: "unauthorized", message: "Sign in again." } },
    { status: 401, headers: { "WWW-Authenticate": "Bearer" } }
  );
  backend.mockResolvedValueOnce(unauthorized);
  expect(await handle(req)).toBe(unauthorized);
  expect(backend).toHaveBeenCalledOnce();
  const [forwarded] = backend.mock.calls[0];
  expect(forwarded).toBe(req);
  expect(forwarded.headers.get("authorization")).toBe("Bearer mobile");
  expect(forwarded.headers.get("x-kamille-client")).toBe("ios/1.4.0");
  expect(await forwarded.json()).toEqual({ timeZone: "Europe/Oslo" });
  expect(website).not.toHaveBeenCalled();
});

it.each(["GET", "HEAD"])(
  "rejects the account %s when the Website shell is truncated",
  async (method) => {
    const { handle, website, backend } = mock();
    const req = request("/dashboard/settings/account?confirmDelete=1", method, {
      "Sec-Fetch-Mode": "navigate",
      "Sec-Fetch-Dest": "document",
    });
    website.mockResolvedValueOnce(
      new Response(shell.slice(0, -1), {
        headers: { "Content-Type": "text/html" },
      })
    );
    expect((await handle(req)).status).toBe(502);
    expect(website).toHaveBeenCalledOnce();
    expect(backend).not.toHaveBeenCalled();
    expect(req.headers.get("cookie")).toBe("session=private");
  }
);

it("retains exact lazy assets across builds", async () => {
  const { handle, website } = mock({
    retained: [
      {
        ...current,
        origin: "https://old.example",
        assets: { [old]: pin(script) },
      },
    ],
  });
  for (const [path, origin] of [
    [old, "https://old.example"],
    [chunk, current.origin],
  ]) {
    const res = await handle(request(path + "?token=private"));
    expect(await res.text()).toBe(script);
    expect(res.headers.get("cache-control")).toContain("immutable");
    const [url, upstream] = website.mock.calls.at(-1)!;
    expect(url).toBe(origin + path);
    expect(upstream.headers).toBeUndefined();
  }
});

it("serves HEAD without a body after checking the corresponding GET bytes", async () => {
  const { handle, website } = mock();
  for (const path of ["/dashboard", chunk]) {
    const res = await handle(request(path, "HEAD"));
    expect(res.status).toBe(200);
    expect(res.body).toBeNull();
    expect(website.mock.calls.at(-1)![1].method).toBe("GET");
  }
});

it("rejects mismatched API bytes, HTML, redirect and transport failure", async () => {
  for (const invalid of [
    () =>
      new Response(script.replace("1", "2"), {
        headers: { "Content-Type": "text/javascript" },
      }),
    () => new Response(script, { headers: { "Content-Type": "text/html" } }),
    () => Response.redirect("https://other.example", 307),
    () => {
      throw new Error("offline");
    },
  ]) {
    const { handle, website, backend } = mock();
    website.mockImplementation(async () => invalid());
    const response = await handle(request(chunk));
    expect(response.status).toBe(502);
    expect(response.headers.get("cache-control")).toBe("no-store");
    expect(response.body).toBeNull();
    expect(backend).not.toHaveBeenCalled();
  }
});

it("rejects document failures and never follows static redirects", async () => {
  for (const result of [
    () => Response.redirect("https://other.example", 302),
    () => new Response(null, { status: 404 }),
    () => new Response(shell, { headers: { "Content-Type": "text/plain" } }),
    () =>
      new Response(shell.replace("ready", "wrong"), {
        headers: { "Content-Type": "text/html" },
      }),
    () =>
      new Response(shell + "!", { headers: { "Content-Type": "text/html" } }),
    () => {
      throw new Error("timeout");
    },
  ]) {
    const { handle, backend, website } = mock();
    website.mockImplementation(async () => result());
    expect([404, 502]).toContain((await handle(request("/dashboard"))).status);
    const failure = await handle(request(chunk));
    expect([404, 502]).toContain(failure.status);
    expect(failure.headers.get("cache-control")).toBe("no-store");
    expect(failure.headers.has("location")).toBe(false);
    expect(failure.body).toBeNull();
    expect(backend).not.toHaveBeenCalled();
    expect(website).toHaveBeenCalledTimes(2);
  }
});

it("rejects invalid deployment inputs and conflicting retained files", () => {
  const overrides: Partial<WebsiteRelease>[] = [
    { origin: "https://app.invalid" },
    { origin: "http://site.example" },
    { origin: "https://user@site.example" },
    { origin: "https://site.example/?query=1" },
    { headers: current.headers + "\n  Set-Cookie: a=b" },
    {
      headers: current.headers.replace(
        policy,
        ENFORCED_CONTENT_SECURITY_POLICY
      ),
    },
    { assets: { "/api/v1": pin(script) } },
    { assets: { "/assets/file.js": pin(script) } },
    { shell: { ...pin(shell), bytes: 0 } },
  ];
  for (const override of overrides)
    expect(() => mock({ current: { ...current, ...override } })).toThrow();
  expect(() =>
    mock({
      retained: [
        {
          ...current,
          origin: "https://old.example",
          assets: { [chunk]: pin("other") },
        },
      ],
    })
  ).toThrow("Conflicting Website assets");
});

it("serves verified public files without immutable caching", async () => {
  const { handle, website, backend } = mock();
  website.mockResolvedValueOnce(
    new Response("{}", { headers: { "Content-Type": "application/json" } })
  );
  const res = await handle(request("/manifest.json?ignore=1"));
  expect(await res.text()).toBe("{}");
  expect(res.headers.get("cache-control")).toContain("must-revalidate");
  expect(website.mock.calls[0][0]).toBe(current.origin + "/manifest.json");
  expect(backend).not.toHaveBeenCalled();
});

it("never forwards foreign origins or Start calls", async () => {
  const { handle, website, backend } = mock();
  expect(
    (await handle(new Request("https://other.example/dashboard"))).status
  ).toBe(400);
  for (const method of ["GET", "POST"]) {
    expect((await handle(request("/_serverFn/obsolete", method))).status).toBe(
      404
    );
  }
  expect(backend).not.toHaveBeenCalled();
  expect(website).not.toHaveBeenCalled();
});

it("does not retry a failed API write", async () => {
  const { handle, website, backend } = mock();
  backend.mockRejectedValueOnce(new Error("disconnected"));
  const req = request("/api/tasks", "POST");
  await expect(handle(req)).rejects.toThrow("disconnected");
  expect(backend).toHaveBeenCalledExactlyOnceWith(req);
  expect(website).not.toHaveBeenCalled();
});
