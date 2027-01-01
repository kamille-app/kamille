import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

import { BODY_WEIGHT_QUERY_KEYS } from "./refresh-body-weight";
import { WhoopPanel } from "./WhoopPanel";

const SUMMARY = {
  connected: true,
  status: "connected",
  lastSyncedAt: null,
  lastError: null,
  cycles: [],
};

const fetchMock = vi.fn<typeof fetch>();

beforeEach(() => {
  fetchMock.mockImplementation(async (input) => {
    const url = String(input);
    if (url === "/api/health/whoop") {
      return Response.json(SUMMARY);
    }
    if (url === "/api/integrations/whoop/sync") {
      return Response.json({ inserted: 1, updated: 0, skipped: 0 });
    }
    if (url === "/api/integrations/whoop/disconnect") {
      return Response.json({ ok: true });
    }
    throw new Error(`Unexpected fetch ${url}`);
  });
  vi.stubGlobal("fetch", fetchMock);
  vi.spyOn(window, "confirm").mockReturnValue(true);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  fetchMock.mockReset();
});

function renderPanel() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const invalidate = vi.spyOn(client, "invalidateQueries");
  render(
    <QueryClientProvider client={client}>
      <WhoopPanel />
    </QueryClientProvider>
  );
  return () =>
    invalidate.mock.calls.map(
      (call) => (call[0] as { queryKey: unknown[] }).queryKey
    );
}

// Sync can add Whoop's weight and disconnect deletes it, so both refresh
// everything that reads the logged weight, not only the Whoop panel.
describe("WhoopPanel", () => {
  it.each([
    ["Sync", "/api/integrations/whoop/sync"],
    ["Disconnect", "/api/integrations/whoop/disconnect"],
  ])(
    "%s refreshes Whoop, integrations and the weight readers",
    async (button, url) => {
      const invalidated = renderPanel();
      fireEvent.click(await screen.findByRole("button", { name: button }));
      await waitFor(() =>
        expect(invalidated()).toEqual(
          expect.arrayContaining([
            ["health", "whoop"],
            ["integrations", "accounts"],
            ...BODY_WEIGHT_QUERY_KEYS.map((key) => [...key]),
          ])
        )
      );
      expect(fetchMock).toHaveBeenCalledWith(url, { method: "POST" });
    }
  );

  it("shows the stored days after a failed sync, and why it failed", async () => {
    fetchMock.mockImplementation(async () =>
      Response.json({
        ...SUMMARY,
        lastError: "The sync failed. Kamille tries again on the next sync.",
        cycles: [
          {
            id: "one",
            localDate: "2025-02-17",
            startTime: "2025-02-17T05:00:00.000Z",
            endTime: "2025-02-18T05:00:00.000Z",
            recoveryScore: 46,
            napCount: 0,
            workouts: [
              { id: "a", sportName: null, strain: null, start: "", end: null },
              { id: "b", sportName: "rowing", strain: 4, start: "", end: null },
            ],
          },
        ],
      })
    );
    renderPanel();
    expect(await screen.findByText("46")).toBeDefined();
    expect(screen.getByText("workout, rowing")).toBeDefined();
    expect(screen.getByText(/^The sync failed\./)).toBeDefined();
    expect(screen.queryByText(/Failed to load/)).toBeNull();
  });
});
