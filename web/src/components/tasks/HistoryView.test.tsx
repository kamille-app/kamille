import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { HistoryView } from "./HistoryView";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

async function show(nextCursor: string | null) {
  vi.stubGlobal("fetch", async () =>
    Response.json({
      entries: [],
      nextCursor,
      source: "todoist",
      historyDays: null,
      notice: null,
      supports: "all",
    })
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <HistoryView projects={[]} today="2026-12-24" />
    </QueryClientProvider>
  );
}

it("does not say that there is nothing while there is more to load", async () => {
  await show("t:abc");
  expect(await screen.findByText("Still loading older history.")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Load more" })).toBeTruthy();
});

it("says that there is nothing at the end", async () => {
  await show(null);
  expect(await screen.findByText("Nothing here yet.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
});
