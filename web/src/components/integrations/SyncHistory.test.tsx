import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { emptyText, SyncHistory } from "./SyncHistory";
import {
  refreshSyncHistory,
  type SyncHistoryPage,
  type SyncHistoryRun,
} from "./sync-history-api";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: React.ReactNode }) => (
    <a href="/">{children}</a>
  ),
}));

const minutesAgo = (minutes: number) =>
  new Date(Date.now() - minutes * 60_000).toISOString();

function historyRun(
  id: string,
  overrides: Partial<SyncHistoryRun> = {}
): SyncHistoryRun {
  return {
    id,
    provider: "hevy",
    providerName: "Hevy",
    startedAt: minutesAgo(5),
    finishedAt: minutesAgo(4),
    status: "done",
    changes: "2 workouts added",
    problems: null,
    error: null,
    ...overrides,
  };
}

const services = [
  { slug: "hevy", name: "Hevy" },
  { slug: "whoop", name: "Whoop" },
];

type Reply = (url: URL) => SyncHistoryPage;
let reply: Reply;
let requests: URL[];

function renderHistory() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const view = render(
    <QueryClientProvider client={client}>
      <SyncHistory />
    </QueryClientProvider>
  );
  return { client, ...view };
}

function rows() {
  return within(screen.getByRole("table"))
    .getAllByRole("row")
    .filter((row) => row.hasAttribute("data-status"));
}

beforeAll(() => {
  Element.prototype.scrollIntoView = () => {};
  Element.prototype.hasPointerCapture = () => false;
  Element.prototype.releasePointerCapture = () => {};
});

beforeEach(() => {
  requests = [];
  reply = () => ({ runs: [], nextCursor: null, services: [] });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: string) => {
      const url = new URL(input, "http://localhost");
      requests.push(url);
      return new Response(JSON.stringify(reply(url)), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    })
  );
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("SyncHistory", () => {
  it("lists runs with their service, what changed and a status", async () => {
    reply = () => ({
      runs: [
        historyRun("r1", { problems: "1 workout couldn't be imported" }),
        historyRun("r2", {
          provider: "whoop",
          providerName: "Whoop",
          status: "failed",
          changes: null,
          error: "Whoop needs to be reconnected.",
        }),
      ],
      nextCursor: null,
      services,
    });
    renderHistory();

    expect(
      screen.getByRole("heading", { level: 2, name: "Sync history" })
    ).toBeInTheDocument();
    await waitFor(() => expect(rows()).toHaveLength(2));
    const [done, failed] = rows();
    expect(within(done).getAllByText("2 workouts added")[0]).toBeVisible();
    expect(
      within(done).getAllByText("1 workout couldn't be imported")[0]
    ).toBeInTheDocument();
    expect(within(done).getByText("Done")).toBeInTheDocument();
    expect(within(done).getAllByText("5 minutes ago")[0]).toHaveAttribute(
      "title"
    );
    expect(within(failed).getByText("Failed")).toBeInTheDocument();
    expect(
      within(failed).getAllByText("Whoop needs to be reconnected.")[0]
    ).toBeInTheDocument();
    expect(requests[0].pathname).toBe("/api/integrations/sync-history");
    expect(requests[0].search).toBe("");
  });

  it("says when there are no syncs at all", async () => {
    renderHistory();
    expect(
      await screen.findByText(
        "No syncs yet. Connect a service and its syncs show up here."
      )
    ).toBeInTheDocument();
  });

  it("says when syncs ran but nothing changed, and shows them all on request", async () => {
    reply = (url) =>
      url.searchParams.get("all") === "1"
        ? {
            runs: [historyRun("quiet", { changes: null })],
            nextCursor: null,
            services,
          }
        : { runs: [], nextCursor: null, services };
    renderHistory();

    expect(
      await screen.findByText(
        "Your services synced, but nothing changed. Turn on Show all to see every sync."
      )
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("switch", { name: "Show all" }));
    await waitFor(() => expect(rows()).toHaveLength(1));
    expect(within(rows()[0]).getAllByText("No changes")[0]).toBeInTheDocument();
    expect(requests.at(-1)?.searchParams.get("all")).toBe("1");
  });

  it("filters by a service the person has runs for", async () => {
    reply = (url) => ({
      runs:
        url.searchParams.get("provider") === "whoop"
          ? [historyRun("w1", { provider: "whoop", providerName: "Whoop" })]
          : [historyRun("h1")],
      nextCursor: null,
      services,
    });
    renderHistory();
    await waitFor(() => expect(rows()).toHaveLength(1));

    const filter = screen.getByRole("combobox", { name: "Filter by service" });
    fireEvent.pointerDown(filter, {
      button: 0,
      ctrlKey: false,
      pointerType: "mouse",
    });
    const listbox = await screen.findByRole("listbox");
    expect(
      within(listbox)
        .getAllByRole("option")
        .map((option) => option.textContent)
    ).toEqual(["All services", "Hevy", "Whoop"]);
    fireEvent.click(within(listbox).getByRole("option", { name: "Whoop" }));

    await waitFor(() =>
      expect(within(rows()[0]).getByText("Whoop")).toBeInTheDocument()
    );
    expect(requests.at(-1)?.searchParams.get("provider")).toBe("whoop");
  });

  it("loads more from the cursor without repeating a run", async () => {
    reply = (url) =>
      url.searchParams.get("cursor") === "page-2"
        ? {
            // The first run of this page also ended the last one: shown once.
            runs: [historyRun("r2"), historyRun("r3")],
            nextCursor: null,
          }
        : {
            runs: [historyRun("r1"), historyRun("r2")],
            nextCursor: "page-2",
            services,
          };
    renderHistory();
    await waitFor(() => expect(rows()).toHaveLength(2));

    fireEvent.click(screen.getByRole("button", { name: "Show more" }));
    await waitFor(() => expect(rows()).toHaveLength(3));
    expect(requests.at(-1)?.searchParams.get("cursor")).toBe("page-2");
    expect(screen.queryByRole("button", { name: "Show more" })).toBeNull();
  });

  it("polls while a run is running, then stops", async () => {
    let finished = false;
    reply = () => ({
      runs: [
        finished
          ? historyRun("live", { changes: "1 activity added" })
          : historyRun("live", {
              provider: "strava",
              providerName: "Strava",
              status: "running",
              startedAt: minutesAgo(0),
              changes: null,
              finishedAt: null,
            }),
      ],
      nextCursor: null,
      services,
    });
    renderHistory();
    await waitFor(() => expect(rows()).toHaveLength(1));
    expect(within(rows()[0]).getByText("Running")).toBeInTheDocument();
    expect(within(rows()[0]).getAllByText("Syncing…")[0]).toBeInTheDocument();

    finished = true;
    await waitFor(
      () => expect(within(rows()[0]).getByText("Done")).toBeInTheDocument(),
      { timeout: 4_000 }
    );
    const reads = requests.length;
    await act(() => new Promise((resolve) => setTimeout(resolve, 2_500)));
    expect(requests).toHaveLength(reads);
  }, 10_000);

  it("refreshes when a manual sync finishes", async () => {
    let count = 1;
    reply = () => ({
      runs: Array.from({ length: count }, (_, index) =>
        historyRun(`r${index}`)
      ),
      nextCursor: null,
      services,
    });
    const { client } = renderHistory();
    await waitFor(() => expect(rows()).toHaveLength(1));
    count = 2;
    await act(() => refreshSyncHistory(client));
    await waitFor(() => expect(rows()).toHaveLength(2));
  });
});

describe("emptyText", () => {
  it("covers every case", () => {
    expect(
      emptyText({ hasAnyRuns: false, showAll: false, serviceName: null })
    ).toBe("No syncs yet. Connect a service and its syncs show up here.");
    expect(
      emptyText({ hasAnyRuns: true, showAll: false, serviceName: "Hevy" })
    ).toBe(
      "Hevy synced, but nothing changed. Turn on Show all to see every sync."
    );
    expect(
      emptyText({ hasAnyRuns: true, showAll: true, serviceName: "Hevy" })
    ).toBe("No syncs from Hevy yet.");
    expect(
      emptyText({ hasAnyRuns: true, showAll: true, serviceName: null })
    ).toBe("No syncs yet.");
  });
});
