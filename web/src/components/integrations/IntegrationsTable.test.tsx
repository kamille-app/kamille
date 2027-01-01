import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { IntegrationsTable } from "./IntegrationsTable";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}));

const linkClicks = vi.hoisted(() => ({ hrefs: [] as string[] }));

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    search,
    onClick,
    ...props
  }: {
    children: ReactNode;
    to: string;
    search?: Record<string, string | undefined>;
    onClick?: () => void;
    className?: string;
  }) => {
    const params = new URLSearchParams();
    for (const [key, value] of Object.entries(search ?? {})) {
      if (value) {
        params.set(key, value);
      }
    }
    const query = params.toString();
    const href = query ? `${to}?${query}` : to;
    return (
      <a
        href={href}
        onClick={(event) => {
          event.preventDefault();
          linkClicks.hrefs.push(href);
          onClick?.();
        }}
        {...props}
      >
        {children}
      </a>
    );
  },
}));

type Account = {
  id: string;
  syncContinuesAt?: string;
  syncIsCatchingUp?: boolean;
  providerSlug: string;
  status: string;
  lastSyncedAt: string | null;
  lastError: string | null;
  sync: {
    lastStatus: string | null;
    lastError: string | null;
    waiting?: { what: string; at: string };
  };
};

const SYNCED_AT = "2026-12-11T14:00:00.000Z";

const providers = {
  fitness: [
    provider("hevy", "Hevy", "fitness", "api_key", true),
    provider("strava", "Strava", "fitness", "oauth", true),
  ],
  health: [provider("whoop", "Whoop", "health", "oauth", true)],
  tasks: [provider("todoist", "Todoist", "tasks", "oauth", true)],
  media: [provider("spotify", "Spotify", "media", "oauth", true)],
  reading: [provider("hardcover", "Hardcover", "reading", "oauth", true)],
};

function provider(
  slug: string,
  displayName: string,
  category: string,
  authType: string,
  sync: boolean
) {
  return {
    id: `provider-${slug}`,
    slug,
    displayName,
    category,
    authType,
    capabilities: {
      read: true,
      write: false,
      webhooks: false,
      polling: true,
      ...(sync ? { sync: true } : {}),
      resources: ["items"],
    },
    websiteUrl: `https://${slug}.example`,
    docsUrl: null,
  };
}

function account(
  slug: string,
  status: string,
  sync: Account["sync"],
  lastError: string | null = null
): Account {
  return {
    id: `account-${slug}`,
    providerSlug: slug,
    status,
    lastSyncedAt: SYNCED_AT,
    lastError,
    sync,
  };
}

const connectedAccounts: Account[] = [
  account("hevy", "connected", { lastStatus: "ok", lastError: null }),
  account("strava", "connected", {
    lastStatus: "error",
    lastError: "HTTP 429: Too Many Requests",
  }),
  account("whoop", "connected", {
    lastStatus: "error",
    lastError: "HTTP 500: upstream",
  }),
];

const grants = [
  {
    id: "grant-claude",
    clientName: "Claude",
    clientUri: null,
    scopes: ["read"],
    createdAt: "2026-12-01T16:00:00.000Z",
    lastUsedAt: "2026-12-10T16:00:00.000Z",
  },
  {
    id: "grant-chatgpt",
    clientName: "ChatGPT",
    clientUri: "https://chatgpt.com",
    scopes: ["read", "write"],
    createdAt: "2026-12-02T16:00:00.000Z",
    lastUsedAt: null,
  },
];

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function renderTable() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <IntegrationsTable />
    </QueryClientProvider>
  );
}

function row(name: string) {
  return screen.getByRole("row", { name: new RegExp(name) });
}

async function openMenu(name: string) {
  const trigger = screen.getByRole("button", { name: `Actions for ${name}` });
  fireEvent.pointerDown(trigger, {
    button: 0,
    ctrlKey: false,
    pointerType: "mouse",
  });
  fireEvent.click(trigger);
  return screen.findByRole("menu");
}

describe("IntegrationsTable", () => {
  let appleHealth: object | null;
  let accounts: Account[];
  let signedIn: typeof grants;
  let syncStatus: number;
  let syncBody: unknown;
  let accountReads: number;
  let accountsAfterFailedSync: Account[] | null;

  beforeEach(() => {
    accounts = connectedAccounts.map((entry) => ({
      ...entry,
      sync: { ...entry.sync },
    }));
    signedIn = grants.map((grant) => ({ ...grant }));
    syncStatus = 200;
    syncBody = { inserted: 1, updated: 0, skipped: 2 };
    accountReads = 0;
    accountsAfterFailedSync = null;
    appleHealth = { isConnected: false, lastBatchAt: null, sampleCount: 0 };
    vi.mocked(toast.success).mockClear();
    vi.mocked(toast.error).mockClear();
    linkClicks.hrefs = [];

    if (!Element.prototype.hasPointerCapture) {
      Element.prototype.hasPointerCapture = () => false;
    }
    Element.prototype.setPointerCapture = () => undefined;
    Element.prototype.releasePointerCapture = () => undefined;
    Element.prototype.scrollIntoView = () => undefined;

    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        const method = init?.method ?? "GET";
        if (url === "/api/integrations/providers") {
          return json(providers);
        }
        if (url === "/api/integrations/accounts") {
          accountReads += 1;
          return json({ accounts });
        }
        if (url.startsWith("/api/oauth/grants")) {
          if (method === "DELETE") {
            return json({ id: "revoked" });
          }
          return json({ grants: signedIn });
        }
        if (url.endsWith("/sync") && method === "POST") {
          if (syncStatus >= 400 && accountsAfterFailedSync) {
            accounts = accountsAfterFailedSync;
          }
          return json(syncBody, syncStatus);
        }
        if (url.includes("/disconnect/") && method === "POST") {
          return json({ disconnected: true });
        }
        if (url === "/api/integrations/apple-health") {
          return json(appleHealth ?? {}, appleHealth ? 200 : 500);
        }
        return json({ error: "not found" }, 404);
      })
    );
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("shows Apple Health once the app connected it, and finds it", async () => {
    appleHealth = {
      isConnected: true,
      lastBatchAt: SYNCED_AT,
      sampleCount: 1234,
    };
    renderTable();
    await screen.findByText("Connected from the iPhone app");
    const search = screen.getByRole("searchbox");
    fireEvent.change(search, { target: { value: "apple" } });
    expect(screen.getByText(/1,234 samples/)).toBeTruthy();
    expect(screen.queryByText("No matches")).toBeNull();
    fireEvent.change(search, { target: { value: "strava" } });
    expect(screen.queryByText("Apple Health")).toBeNull();
  });

  it("says so when Apple Health could not be loaded", async () => {
    appleHealth = null;
    renderTable();
    await screen.findByText("Couldn't load Apple Health.");
    expect(screen.queryByText("Connected from the iPhone app")).toBeNull();
  });

  it("lists services and signed-in apps with kind badges", async () => {
    renderTable();

    expect(await screen.findByText("Hevy")).toBeTruthy();
    for (const name of [
      "Strava",
      "Whoop",
      "Todoist",
      "Spotify",
      "Claude",
      "ChatGPT",
    ]) {
      expect(screen.getByText(name)).toBeTruthy();
    }

    expect(within(row("Hevy")).getAllByText("API key").length).toBeGreaterThan(
      0
    );
    expect(within(row("Strava")).getAllByText("Sync").length).toBeGreaterThan(
      0
    );
    expect(within(row("Whoop")).getAllByText("Sync").length).toBeGreaterThan(0);
    expect(within(row("Todoist")).getAllByText("Sync").length).toBeGreaterThan(
      0
    );
    expect(within(row("Spotify")).getAllByText("Sync").length).toBeGreaterThan(
      0
    );
    expect(within(row("Claude")).getAllByText("AI app").length).toBeGreaterThan(
      0
    );
    expect(
      within(row("ChatGPT")).getAllByText("AI app").length
    ).toBeGreaterThan(0);

    const order = [
      "Hevy",
      "Strava",
      "Whoop",
      "Spotify",
      "Todoist",
      "ChatGPT",
      "Claude",
    ];
    const indexes = order.map((name) =>
      screen
        .getAllByRole("row")
        .findIndex((entry) => entry.textContent?.includes(name))
    );
    expect(indexes.every((index) => index >= 0)).toBe(true);
    expect([...indexes].sort((a, b) => a - b)).toEqual(indexes);
  });

  it("says when a sync goes on that waits for Strava's limit", async () => {
    const soon = new Date(Date.now() + 60_000).toISOString();
    const limited = {
      lastStatus: "error",
      lastError:
        "Strava asked Kamille to slow down. Kamille tries again later.",
    };
    const ok = { lastStatus: "ok", lastError: null };
    accounts = [
      { ...account("strava", "connected", limited), syncContinuesAt: soon },
    ];
    const { unmount } = renderTable();
    const sentence =
      /^Your sync goes on .*\d:\d\d [AP]M\. Strava limits how much Kamille can read at once\.$/;
    expect(await screen.findByText(sentence)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Manage Strava" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(sentence)).toBeTruthy();
    expect(within(dialog).queryByText(/slow down/)).toBeNull();
    // Nothing about what all accounts together have used.
    expect(dialog.textContent).not.toMatch(/\d+\s*(\/|of)\s*\d+/);
    unmount();

    // The older activities follow later, and the time has come.
    accounts = [
      { ...account("strava", "connected", ok), syncContinuesAt: soon },
    ];
    const next = renderTable();
    expect(await screen.findByText(sentence)).toBeTruthy();
    next.unmount();
    accounts = [
      { ...account("strava", "connected", ok), syncContinuesAt: SYNCED_AT },
    ];
    vi.setSystemTime(new Date("2027-01-01T00:00:00Z"));
    renderTable();
    expect(await screen.findByText("Strava")).toBeTruthy();
    expect(screen.queryByText(/Your sync goes on/)).toBeNull();
  });

  it.each([
    ["strava", "Strava", "Older activities are still arriving."],
    ["whoop", "Whoop", "Older days are still arriving."],
  ])("says while older data of %s still arrives", async (slug, name, line) => {
    accounts = [
      {
        ...account(slug, "connected", { lastStatus: "ok", lastError: null }),
        syncIsCatchingUp: true,
      },
    ];
    renderTable();
    expect(await screen.findByText(line)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: `Manage ${name}` }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(line)).toBeTruthy();
  });

  it("does not show a View music link", async () => {
    accounts = [
      account("spotify", "connected", { lastStatus: "ok", lastError: null }),
    ];
    renderTable();
    expect(await screen.findByRole("link", { name: "Spotify" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: "View music" })).toBeNull();
    expect(screen.queryByText("View music")).toBeNull();
  });

  it("says when a part that failed is tried again", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2027, 0, 1, 22, 50));
    const waiting = (minutes: number) => ({
      lastStatus: "ok",
      lastError: null,
      waiting: {
        what: "Liked songs",
        at: new Date(Date.now() + minutes * 60_000).toISOString(),
      },
    });
    accounts = [account("spotify", "connected", waiting(40))];
    const first = renderTable();
    expect(
      await screen.findByText(
        "Liked songs couldn't be read. Kamille tries again after 11:30 PM."
      )
    ).toBeTruthy();
    expect(within(row("Spotify")).queryByText("Sync failed")).toBeNull();
    first.unmount();
    // On another day.
    accounts = [account("spotify", "connected", waiting(80))];
    const second = renderTable();
    expect(
      await screen.findByText(
        "Liked songs couldn't be read. Kamille tries again after Jan 2 at 12:10 AM."
      )
    ).toBeTruthy();
    second.unmount();
    accounts = [account("spotify", "connected", waiting(-1))];
    renderTable();
    await screen.findByRole("link", { name: "Spotify" });
    expect(screen.queryByText(/tries again/)).toBeNull();
  });

  it("links each connected provider to its data page", async () => {
    const ok = { lastStatus: "ok", lastError: null };
    accounts = [
      account("hardcover", "connected", ok),
      account("hevy", "connected", ok),
      account("strava", "connected", ok),
      account("spotify", "connected", ok),
      account("todoist", "connected", ok),
      account("whoop", "connected", ok),
    ];
    signedIn = [];
    renderTable();
    expect(await screen.findByText("Hardcover")).toBeTruthy();

    const targets: Record<string, string> = {
      Hardcover: "/dashboard/books",
      Hevy: "/dashboard/fitness",
      Strava: "/dashboard/fitness",
      Spotify: "/dashboard/music",
      Todoist: "/dashboard/productivity",
      Whoop: "/dashboard/health?tab=whoop",
    };
    for (const [name, href] of Object.entries(targets)) {
      expect(
        within(row(name)).getByRole("link", { name }).getAttribute("href")
      ).toBe(href);
    }
  });

  it("links an AI app row to connector settings", async () => {
    renderTable();
    expect(await screen.findByText("Claude")).toBeTruthy();
    expect(
      within(row("Claude"))
        .getByRole("link", { name: "Claude" })
        .getAttribute("href")
    ).toBe("/dashboard/settings/connectors");
    expect(
      within(row("ChatGPT"))
        .getByRole("link", { name: "ChatGPT" })
        .getAttribute("href")
    ).toBe("/dashboard/settings/connectors");
  });

  it("does not link a service that is not connected", async () => {
    renderTable();
    expect(await screen.findByText("Spotify")).toBeTruthy();
    expect(within(row("Spotify")).queryByRole("link")).toBeNull();
    expect(within(row("Todoist")).queryByRole("link")).toBeNull();
    expect(within(row("Hardcover")).queryByRole("link")).toBeNull();
    expect(
      within(row("Hevy")).getByRole("link", { name: "Hevy" })
    ).toBeTruthy();
    expect(
      within(row("Strava"))
        .getByRole("link", { name: "Strava" })
        .getAttribute("href")
    ).toBe("/dashboard/fitness");
    expect(
      within(row("Whoop"))
        .getByRole("link", { name: "Whoop" })
        .getAttribute("href")
    ).toBe("/dashboard/health?tab=whoop");
  });

  it("does not navigate from Manage or the actions menu", async () => {
    accounts = [
      account("hevy", "connected", { lastStatus: "ok", lastError: null }),
    ];
    signedIn = [];
    renderTable();
    const nameLink = await screen.findByRole("link", { name: "Hevy" });
    fireEvent.click(nameLink);
    expect(linkClicks.hrefs).toEqual(["/dashboard/fitness"]);
    linkClicks.hrefs = [];

    const manage = screen.getByRole("button", { name: "Manage Hevy" });
    manage.focus();
    fireEvent.keyDown(manage, { key: "Enter" });
    fireEvent.click(manage);
    expect(await screen.findByRole("dialog")).toBeTruthy();
    expect(linkClicks.hrefs).toEqual([]);

    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });

    const menuButton = screen.getByRole("button", { name: "Actions for Hevy" });
    menuButton.focus();
    fireEvent.keyDown(menuButton, { key: "Enter" });
    fireEvent.keyDown(menuButton, { key: " " });
    const menu = await openMenu("Hevy");
    expect(linkClicks.hrefs).toEqual([]);
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Sync now" }));
    await waitFor(() => {
      expect(fetch).toHaveBeenCalledWith("/api/integrations/hevy/sync", {
        method: "POST",
      });
    });
    expect(linkClicks.hrefs).toEqual([]);
  });

  it("shows each connection status", async () => {
    renderTable();
    expect(await screen.findByText("Hevy")).toBeTruthy();

    expect(
      within(row("Hevy")).getAllByText("Connected").length
    ).toBeGreaterThan(0);
    expect(
      within(row("Strava")).getAllByText("Rate limited").length
    ).toBeGreaterThan(0);
    expect(
      within(row("Whoop")).getAllByText("Sync failed").length
    ).toBeGreaterThan(0);
    expect(
      within(row("Todoist")).getAllByText("Not connected").length
    ).toBeGreaterThan(0);
    expect(
      within(row("Spotify")).getAllByText("Not connected").length
    ).toBeGreaterThan(0);
    expect(
      screen.getByRole("button", { name: "Connect Spotify" })
    ).toBeTruthy();
    expect(
      within(row("Claude")).getAllByText("Connected").length
    ).toBeGreaterThan(0);
  });

  it("shows not connected, a Whoop account error, and a Whoop sync error on the account", async () => {
    accounts = [
      account(
        "whoop",
        "error",
        { lastStatus: null, lastError: null },
        "Session expired"
      ),
    ];
    signedIn = [];
    renderTable();

    expect(await screen.findByText("Hevy")).toBeTruthy();
    expect(
      within(row("Hevy")).getAllByText("Not connected").length
    ).toBeGreaterThan(0);
    expect(
      within(row("Whoop")).getAllByText("Needs reconnecting").length
    ).toBeGreaterThan(0);
    expect(
      screen.getByRole("button", { name: "Reconnect Whoop" })
    ).toBeTruthy();
  });

  it("shows a failed Whoop sync recorded on the account", async () => {
    accounts = [
      account(
        "whoop",
        "connected",
        { lastStatus: "ok", lastError: null },
        "Whoop sync failed"
      ),
    ];
    signedIn = [];
    renderTable();

    expect(await screen.findByText("Whoop")).toBeTruthy();
    expect(
      within(row("Whoop")).getAllByText("Sync failed").length
    ).toBeGreaterThan(0);
    expect(within(row("Whoop")).getByText("Whoop sync failed")).toBeTruthy();
  });

  it("filters by name and by kind", async () => {
    renderTable();
    const search = await screen.findByLabelText("Search integrations");

    fireEvent.change(search, { target: { value: "spotify" } });
    expect(screen.getByText("Spotify")).toBeTruthy();
    expect(screen.queryByText("Hevy")).toBeNull();

    fireEvent.change(search, { target: { value: "API KEY" } });
    expect(screen.getByText("Hevy")).toBeTruthy();
    expect(screen.queryByText("Strava")).toBeNull();
    expect(screen.queryByText("Claude")).toBeNull();

    fireEvent.change(search, { target: { value: "ai app" } });
    expect(screen.getByText("Claude")).toBeTruthy();
    expect(screen.getByText("ChatGPT")).toBeTruthy();
    expect(screen.queryByText("Hevy")).toBeNull();

    fireEvent.change(search, { target: { value: "sync" } });
    expect(screen.getByText("Strava")).toBeTruthy();
    expect(screen.queryByText("Hevy")).toBeNull();

    fireEvent.change(search, { target: { value: "nothing" } });
    expect(screen.getByText("No matches")).toBeTruthy();
  });

  it("posts Sync now for Strava and shows the cooldown message", async () => {
    renderTable();
    expect(await screen.findByText("Strava")).toBeTruthy();

    let menu = await openMenu("Strava");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Sync now" }));

    await waitFor(() => {
      expect(fetch).toHaveBeenCalledWith("/api/integrations/strava/sync", {
        method: "POST",
      });
    });

    syncStatus = 429;
    syncBody = { error: "Synced moments ago. Try again in 42 seconds." };
    menu = await openMenu("Strava");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Sync now" }));

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith("Sync failed", {
        description: "Synced moments ago. Try again in 42 seconds.",
      });
    });
  });

  it("shows the recorded failure after Sync now fails", async () => {
    accounts = [
      account("hevy", "connected", { lastStatus: "ok", lastError: null }),
    ];
    signedIn = [];
    syncStatus = 500;
    syncBody = { error: "HTTP 500: upstream" };
    accountsAfterFailedSync = [
      account("hevy", "connected", {
        lastStatus: "error",
        lastError: "HTTP 500: upstream",
      }),
    ];
    renderTable();
    expect(await screen.findByText("Hevy")).toBeTruthy();
    expect(
      within(row("Hevy")).getAllByText("Connected").length
    ).toBeGreaterThan(0);
    const readsBeforeSync = accountReads;

    const menu = await openMenu("Hevy");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Sync now" }));

    await waitFor(() => {
      expect(
        within(row("Hevy")).getAllByText("Sync failed").length
      ).toBeGreaterThan(0);
    });
    expect(accountReads).toBeGreaterThan(readsBeforeSync);
  });

  it("asks to connect a service that was disconnected elsewhere", async () => {
    accounts = [
      account("hevy", "connected", { lastStatus: "ok", lastError: null }),
    ];
    signedIn = [];
    syncStatus = 400;
    syncBody = { error: "Connect Hevy before syncing" };
    accountsAfterFailedSync = [
      account("hevy", "revoked", { lastStatus: "ok", lastError: null }),
    ];
    renderTable();
    expect(await screen.findByText("Hevy")).toBeTruthy();

    const menu = await openMenu("Hevy");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Sync now" }));

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith("Sync failed", {
        description: "Connect Hevy before syncing",
      });
    });
    await waitFor(() => {
      expect(within(row("Hevy")).queryByText("Connected")).toBeNull();
    });
  });

  it("opens details when a row needs reconnecting", async () => {
    accounts = [
      account("hevy", "connected", { lastStatus: "ok", lastError: null }),
      account(
        "whoop",
        "error",
        { lastStatus: null, lastError: null },
        "Session expired"
      ),
    ];
    signedIn = [];
    renderTable();
    expect(await screen.findByText("Whoop")).toBeTruthy();

    const hevyMenu = await openMenu("Hevy");
    expect(
      within(hevyMenu).queryByRole("menuitem", { name: "Details" })
    ).toBeNull();
    fireEvent.keyDown(hevyMenu, { key: "Escape" });

    const menu = await openMenu("Whoop");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Details" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Session expired")).toBeTruthy();
    expect(within(dialog).getByText("Needs reconnecting")).toBeTruthy();
  });

  it("asks before disconnecting a service and does nothing on cancel", async () => {
    renderTable();
    expect(await screen.findByText("Hevy")).toBeTruthy();

    const menu = await openMenu("Hevy");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Disconnect" }));

    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText(
        "Kamille will delete the stored API key and stop syncing. Workouts already synced stay on Kamille."
      )
    ).toBeTruthy();

    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(disconnectPosts()).toEqual([]);

    const again = await openMenu("Hevy");
    fireEvent.click(
      within(again).getByRole("menuitem", { name: "Disconnect" })
    );
    const confirm = await screen.findByRole("dialog");
    fireEvent.click(
      within(confirm).getByRole("button", { name: "Disconnect" })
    );

    await waitFor(() => {
      expect(disconnectPosts()).toEqual(["/api/integrations/disconnect/hevy"]);
    });
  });

  it("disconnects a signed-in app with its grant id", async () => {
    renderTable();
    expect(await screen.findByText("Claude")).toBeTruthy();

    const menu = await openMenu("Claude");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Disconnect" }));
    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText(
        "Kamille will revoke this app's access. It loses access at once."
      )
    ).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Disconnect" }));

    await waitFor(() => {
      const deleted = vi.mocked(fetch).mock.calls.find((call) => {
        const [url, init] = call;
        return String(url) === "/api/oauth/grants" && init?.method === "DELETE";
      });
      expect(deleted?.[1]?.body).toBe(JSON.stringify({ id: "grant-claude" }));
    });
  });

  it("lets Todoist connect", async () => {
    renderTable();
    const button = await screen.findByRole("button", {
      name: "Connect Todoist",
    });
    expect(button).not.toBeDisabled();
  });
});

function disconnectPosts(): string[] {
  return vi
    .mocked(fetch)
    .mock.calls.filter((call) => {
      const [url, init] = call;
      return init?.method === "POST" && String(url).includes("/disconnect/");
    })
    .map((call) => String(call[0]));
}
