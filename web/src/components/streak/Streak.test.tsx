import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { toast, Toaster } from "sonner";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Streak } from "@/lib/streak/days";
import { StreakButton } from "./StreakButton";
import { StreakBar } from "./StreakBar";
import { streak } from "./streak-fixture";
import { watchWrites } from "./watch-writes";

let answer: Streak | null;
let asked = 0;
let refused = false;

beforeEach(() => {
  asked = 0;
  refused = false;
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
    }) as unknown as MediaQueryList;
  vi.stubGlobal("fetch", async (input: string) => {
    if (input !== "/api/streak") {
      return Response.json({}, { status: refused ? 400 : 200 });
    }
    asked += 1;
    return answer
      ? Response.json(answer)
      : Response.json({ error: "down" }, { status: 503 });
  });
});
afterEach(() => {
  toast.dismiss();
  cleanup();
  vi.unstubAllGlobals();
});

const settle = () =>
  act(() => new Promise<void>((resolve) => setTimeout(resolve, 20)));

async function show(first: Streak | null) {
  answer = first;
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <StreakButton />
      <StreakBar />
      <Toaster />
    </QueryClientProvider>
  );
  await settle();
}
const send = async (path: string, method = "POST") => {
  await act(async () => {
    await window.fetch(path, { method });
  });
  await settle();
};
const button = () => screen.getByRole("button", { name: /^Daily streak/ });
const bar = () => screen.getByTestId("streak-bar");
const states = (inside: HTMLElement) =>
  [...inside.querySelectorAll("[data-state]")].map(
    (day) => (day as HTMLElement).dataset.state
  );

it("goes up with the first thing done today, and says so once", async () => {
  await show(streak(12, 1));
  expect(button()).toHaveAccessibleName(
    "Daily streak: 12 days. Nothing done today yet."
  );
  expect(bar()).toHaveTextContent(
    "12 day streakDo any one thing before midnight to make it 13."
  );
  expect(states(bar())).toEqual([...Array(6).fill("done"), "open"]);
  expect(asked).toBe(1);

  answer = streak(13, 0);
  await send("/api/tasks/abc/close");
  expect(asked).toBe(2);
  expect(button()).toHaveAccessibleName(
    "Daily streak: 13 days. Today is done."
  );
  expect(bar()).toHaveTextContent("Come back tomorrow for day 14.");
  expect(states(bar())).toEqual(Array(7).fill("done"));
  expect(await screen.findAllByText("13 days in a row")).toHaveLength(1);

  // Today is done, so there is nothing more to ask about.
  await send("/api/nutrition/water");
  expect(asked).toBe(2);
});

it("does not ask again for what is no action, or did not work", async () => {
  await show(streak(12, 1));
  await send("/api/notifications/read");
  await send("/api/tasks", "GET");
  refused = true;
  await send("/api/tasks");
  expect(asked).toBe(1);
});

it("says nothing when the page opens on a day that is done", async () => {
  await show(streak(13, 0));
  expect(screen.queryByText("13 days in a row")).toBeNull();
});

it("tells someone new, and someone whose streak ended, how to start", async () => {
  await show(streak(0, 0));
  expect(bar()).toHaveTextContent(
    "0 day streakDo any one thing in Kamille today to start one."
  );
  cleanup();
  await show(streak(23, 3));
  expect(bar()).toHaveTextContent(
    "Your 23-day streak ended on Dec 22. Do any one thing today to start a new one."
  );
  answer = streak(1, 0);
  await send("/api/tasks");
  expect(await screen.findByText("Day 1 of a new streak")).toBeInTheDocument();
});

it("shows the days on a calendar, back to the first one", async () => {
  await show(streak(30, 0));
  fireEvent.click(bar());
  const sheet = within(await screen.findByRole("dialog"));
  expect(sheet.getByText("Longest streak").nextSibling).toHaveTextContent(
    "30 days"
  );
  const month = sheet.getByRole("region", { name: "Calendar" });
  expect(month).toHaveTextContent("December 2026");
  expect(states(month)).toEqual([
    ...Array(25).fill("done"),
    ...Array(6).fill("ahead"),
  ]);
  // December 2026 starts on a Tuesday.
  expect(month.querySelector("li")).toHaveStyle({ gridColumnStart: 2 });
  expect(sheet.getByRole("button", { name: "Month after" })).toBeDisabled();
  fireEvent.click(sheet.getByRole("button", { name: "Month before" }));
  expect(month).toHaveTextContent("November 2026");
  expect(states(month)).toEqual([
    ...Array(25).fill("missed"),
    ...Array(5).fill("done"),
  ]);
  expect(sheet.getByRole("button", { name: "Month before" })).toBeDisabled();
});

it("says when it did not load, and tries again", async () => {
  await show(null);
  expect(button()).toBeDisabled();
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Couldn't load your streak."
  );
  answer = streak(4, 0);
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await settle();
  expect(bar()).toHaveTextContent("4 day streak");
});

it("leaves another site's requests, and whoever wraps fetch later, alone", async () => {
  const seen: string[] = [];
  const plain = window.fetch;
  const stop = watchWrites((method, path) => seen.push(`${method} ${path}`));
  await window.fetch("https://storage.example/photo", { method: "PUT" });
  await window.fetch(new Request("http://localhost:3000/api/tasks?x=1"));
  await window.fetch("/api/tasks?x=1", { method: "POST" });
  expect(seen).toEqual(["POST /api/tasks"]);
  const watched = window.fetch;
  const later = ((...args: Parameters<typeof fetch>) =>
    watched(...args)) as typeof fetch;
  window.fetch = later;
  stop();
  expect(window.fetch).toBe(later);
  await window.fetch("/api/tasks", { method: "POST" });
  expect(seen).toHaveLength(1);
  window.fetch = watched;
  watchWrites(() => {})();
  expect(window.fetch).toBe(watched);
  window.fetch = plain;
});
