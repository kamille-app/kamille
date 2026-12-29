import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { GithubSummary } from "@/integrations/github/summary";
import { emptyCounts } from "@/integrations/github/summary";
import { GithubPanel } from "./GithubPanel";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    hash,
  }: {
    children: ReactNode;
    to: string;
    hash?: string;
  }) => <a href={hash ? `${to}#${hash}` : to}>{children}</a>,
}));

// The chart draws to a canvas jsdom does not have.
vi.mock("@tanstack/charts/react", () => ({
  Chart: () => <div data-testid="chart" />,
}));

function renderPanel(summary: GithubSummary) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(JSON.stringify(summary), { status: 200 }))
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <GithubPanel />
    </QueryClientProvider>
  );
}

afterEach(() => {
  vi.unstubAllGlobals();
});

const counts = (
  commits: number,
  extra: Partial<ReturnType<typeof emptyCounts>> = {}
) => ({
  ...emptyCounts(),
  commits,
  ...extra,
});

const connected: GithubSummary = {
  configured: true,
  connected: true,
  status: "active",
  login: "octo",
  shareTotals: true,
  installUrl: "https://github.com/apps/kamille/installations/new",
  lastSyncedAt: "2026-12-17T12:00:00.000Z",
  sync: {
    phase: "current",
    running: false,
    message: null,
    reachedQuarter: null,
    accountCreatedAt: "2019-03-10T00:00:00.000Z",
  },
  today: "2026-12-17",
  weekStart: "2026-12-14",
  totals: {
    week: counts(4, { reviews: 1 }),
    month: counts(20, { prsMerged: 2 }),
    year: counts(312, { prsOpened: 40 }),
  },
  days: [{ day: "2026-12-15", ...counts(4, { reviews: 1 }) }],
  repos: [
    {
      name: "example/demo",
      isPrivate: true,
      total: 352,
      ...counts(312),
    },
  ],
  years: [{ year: 2026, ...counts(312) }],
  recentPullRequests: [
    {
      repo: "example/demo",
      number: 42,
      title: "Add GitHub activity",
      state: "merged",
      isDraft: false,
      openedAt: "2026-12-14T09:00:00.000Z",
      mergedAt: "2026-12-15T09:00:00.000Z",
      closedAt: "2026-12-15T09:00:00.000Z",
      url: "https://github.com/example/demo/pull/42",
    },
  ],
  restrictedCount: 0,
};

describe("GithubPanel", () => {
  it("points to Integrations when GitHub is not connected", async () => {
    renderPanel({ configured: true, connected: false, status: null });
    const link = await screen.findByRole("link", { name: /integrations/i });
    expect(link.getAttribute("href")).toBe("/dashboard/integrations#github");
    expect(screen.queryByTestId("chart")).toBeNull();
  });

  it("shows totals, the repository split and recent pull requests", async () => {
    renderPanel(connected);
    expect(await screen.findByText("Add GitHub activity")).toBeTruthy();
    expect(screen.getAllByText("example/demo").length).toBeGreaterThan(0);
    expect(screen.getByText(/octo/)).toBeTruthy();
    const pull = screen.getByRole("link", { name: /Add GitHub activity/ });
    expect(pull.getAttribute("href")).toBe(
      "https://github.com/example/demo/pull/42"
    );
    expect(screen.getByTestId("chart")).toBeTruthy();
    // The calendar reads as one summary, with a hover title per day.
    expect(
      screen.getByRole("img", { name: /5 contributions on 1 day/ })
    ).toBeTruthy();
    expect(screen.getByTitle("Dec 15, 2026: 5 contributions")).toBeTruthy();
    expect(
      screen.getByLabelText("Share my GitHub totals with friends")
    ).toBeTruthy();
    expect(screen.getByText(/Repository names are never shown/)).toBeTruthy();
    expect(
      (
        screen.getByLabelText(
          "Share my GitHub totals with friends"
        ) as HTMLButtonElement
      ).disabled
    ).toBe(false);
  });

  it("lets the owner turn sharing off while GitHub needs a reconnect", async () => {
    renderPanel({
      ...connected,
      status: "error",
      sync: { ...connected.sync, phase: "needs_reconnect" },
    });
    const toggle = (await screen.findByLabelText(
      "Share my GitHub totals with friends"
    )) as HTMLButtonElement;
    expect(toggle.disabled).toBe(false);
  });

  it("says how far the history has come while it backfills", async () => {
    renderPanel({
      ...connected,
      sync: {
        ...connected.sync,
        phase: "backfilling",
        running: true,
        reachedQuarter: "2022Q3",
      },
    } as GithubSummary);
    const status = await screen.findByText(/2022 Q3/);
    expect(
      within(status.closest("div") ?? document.body).getByText(/2022 Q3/)
    ).toBeTruthy();
  });
});
