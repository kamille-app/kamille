/**
 * Every Settings search result opens a page and scrolls to an element by its
 * id. This opens each page as a signed-in account with a password sees it,
 * and fails for a result whose element is not there.
 */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, waitFor } from "@testing-library/react";
import type { ComponentType } from "react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { SETTINGS_PAGES } from "./settings-index";

const PAGES: Record<string, () => Promise<{ Route: unknown }>> = {
  "/dashboard/settings/account": () =>
    import("@/routes/dashboard/settings/account"),
  "/dashboard/settings/notifications": () =>
    import("@/routes/dashboard/settings/notifications"),
  "/dashboard/settings/weather": () =>
    import("@/routes/dashboard/settings/weather"),
  "/dashboard/settings/fitness": () =>
    import("@/routes/dashboard/settings/fitness"),
  "/dashboard/settings/social": () =>
    import("@/routes/dashboard/settings/social"),
  "/dashboard/settings/connectors": () =>
    import("@/routes/dashboard/settings/connectors"),
};

const ANSWERS: Record<string, unknown> = {
  "/api/profile/get-accounts": { accounts: [{ providerId: "credential" }] },
  "/api/profile/get-picture": { picture: null },
  "/api/settings/notifications": {
    likes: true,
    comments: true,
    follows: true,
    syncFailures: true,
    checkIns: true,
    summary: "off",
    inApp: {},
  },
  "/api/settings/social": { settings: { profile_visibility: "private" } },
  "/api/oauth/grants": { grants: [] },
  "/api/muse/token": { tokens: [] },
};

vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({
    user: {
      id: "me",
      name: "Sam Reyes",
      username: "sam",
      email: "sam@example.com",
    },
  }),
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: () => null,
  useNavigate: () => () => {},
}));

type PageRoute = {
  options: {
    component: ComponentType & { preload?: () => Promise<unknown> };
  };
  useSearch: () => unknown;
};

const pages = SETTINGS_PAGES.filter((page) => !page.external);
const routes = new Map<string, PageRoute>();

beforeAll(async () => {
  // jsdom has none, and the switches measure themselves.
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const { pathname } = new URL(String(input), "http://localhost");
      return pathname in ANSWERS
        ? Response.json(ANSWERS[pathname])
        : Response.json({ error: "Not in this test" }, { status: 404 });
    })
  );
  // A page is a chunk of its own; load them before the clock of a test runs.
  for (const page of pages) {
    const route = (await PAGES[page.to]!()).Route as PageRoute;
    await route.options.component.preload?.();
    route.useSearch = () => ({});
    routes.set(page.to, route);
  }
}, 60_000);

afterEach(cleanup);

describe("Settings search results", () => {
  it.each(pages.map((page) => [page.label, page] as const))(
    "on %s point at something on the page",
    async (_label, page) => {
      const Page = routes.get(page.to)!.options.component;
      render(
        <QueryClientProvider
          client={
            new QueryClient({ defaultOptions: { queries: { retry: false } } })
          }
        >
          <Page />
        </QueryClientProvider>
      );
      await waitFor(() => {
        const missing = page.entries
          .map((entry) => entry.anchor)
          .filter((anchor) => !document.getElementById(anchor));
        expect(missing).toEqual([]);
      });
    }
  );
});
