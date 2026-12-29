import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { WorkoutsTable } from "./WorkoutsTable";
import { pickDate, shownDay } from "@/components/date-time/pick-date.testing";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    params,
    ...props
  }: {
    children: ReactNode;
    to: string;
    params?: Record<string, string>;
  }) => (
    <a href={to.replace("$id", params?.id ?? "")} {...props}>
      {children}
    </a>
  ),
}));

const summaryResponse = {
  items: [
    {
      id: "run-1",
      title: "Morning Run",
      notes: "Easy pace",
      startTime: "2026-12-12T12:10:00.000Z",
      durationSec: 2710,
      volume: null,
      setCount: 0,
      providerSlug: "strava",
      sport: "run",
      distanceM: 8040,
      elevationGainM: 42,
      createdAt: "2026-12-12T12:10:00.000Z",
      whoop: null,
    },
    {
      id: "lift-1",
      title: "Upper Body Push",
      notes: null,
      startTime: "2026-12-11T22:30:00.000Z",
      durationSec: 4020,
      volume: "5200",
      setCount: 18,
      providerSlug: null,
      sport: "strength",
      distanceM: null,
      elevationGainM: null,
      createdAt: "2026-12-11T22:30:00.000Z",
      whoop: null,
    },
  ],
  pagination: {
    page: 1,
    limit: 20,
    totalCount: 2,
    totalPages: 1,
    hasMore: false,
  },
  lastSyncedAt: {},
};

function jsonResponse(body: unknown) {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });
}

function renderTable(response: unknown = summaryResponse) {
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL) => {
      const url = String(input);
      if (url.includes("/api/fitness/preferences")) {
        return jsonResponse({
          fitnessDistanceUnit: "km",
          fitnessElevationUnit: "m",
        });
      }
      return jsonResponse(response);
    })
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <WorkoutsTable />
    </QueryClientProvider>
  );
}

describe("WorkoutsTable", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("shows every column's value in the phone list", async () => {
    renderTable();

    const list = await screen.findByTestId("activities-list");
    const rows = within(list).getAllByTestId("activity-list-item");
    expect(rows).toHaveLength(2);

    const run = within(rows[0]);
    expect(run.getByText("Morning Run")).toBeTruthy();
    expect(run.getByText("Easy pace")).toBeTruthy();
    expect(run.getByText("45m 10s · 8.04 km · 42 m")).toBeTruthy();
    expect(run.getByText("run")).toBeTruthy();
    expect(run.getByText("strava")).toBeTruthy();
    expect(
      run.getByRole("link", { name: /Morning Run/ }).getAttribute("href")
    ).toBe("/dashboard/fitness/workouts/run-1");

    const lift = within(rows[1]);
    expect(lift.getByText("1h 7m")).toBeTruthy();
    expect(lift.getByText("strength")).toBeTruthy();
    expect(lift.getByText("Manual")).toBeTruthy();
  });

  it("keeps the table for wider screens and hides it on phones", async () => {
    renderTable();

    const table = await screen.findByTestId("activities-table");
    expect(table.className).toContain("hidden");
    expect(table.className).toContain("md:block");
    expect(screen.getByTestId("activities-list").className).toContain(
      "md:hidden"
    );
    expect(within(table).getByText("Source")).toBeTruthy();
    expect(within(table).getByText("Distance")).toBeTruthy();
  });

  it("keeps the filters on one row on wide screens", async () => {
    renderTable();

    const filters = await screen.findByTestId("activities-filters");
    expect(filters.className).toContain("xl:flex-nowrap");
    expect(within(filters).getByLabelText("From date")).toBeTruthy();
    expect(within(filters).getByLabelText("To date")).toBeTruthy();
  });

  it("filters by days picked in the app's picker, as UTC midnight", async () => {
    renderTable();
    const summaryUrls = () =>
      vi
        .mocked(fetch)
        .mock.calls.map(([input]) => String(input))
        .filter((url) => url.includes("/api/fitness/summary"));
    // The table shows a skeleton while a new filter loads, so each step
    // finds the filters again.
    const field = async (name: RegExp) =>
      within(await screen.findByTestId("activities-filters")).getByLabelText(
        name
      );

    pickDate(await field(/^From date/), "12/3/2025");
    await waitFor(() => {
      expect(summaryUrls().at(-1)).toContain(
        `from=${encodeURIComponent("2025-12-03T00:00:00.000Z")}`
      );
    });
    expect(shownDay(await field(/^From date/))).toBe("2025-12-03");

    // The filter may be empty, so the picker offers "No date".
    pickDate(await field(/^From date/), null);
    await waitFor(() => {
      expect(summaryUrls().at(-1)).not.toContain("from=");
    });
    expect(shownDay(await field(/^From date/))).toBe("");

    pickDate(await field(/^To date/), "2026-01-31");
    await waitFor(() => {
      expect(summaryUrls().at(-1)).toContain(
        `to=${encodeURIComponent("2026-01-31T00:00:00.000Z")}`
      );
    });
    fireEvent.click(
      await screen.findByRole("button", { name: "Clear To date" })
    );
    await waitFor(() => {
      expect(summaryUrls().at(-1)).not.toContain("to=");
    });
  });

  it("shows an empty state in the phone list", async () => {
    renderTable({ ...summaryResponse, items: [] });

    const list = await screen.findByTestId("activities-list");
    expect(within(list).getByText("No activities found")).toBeTruthy();
  });
});
