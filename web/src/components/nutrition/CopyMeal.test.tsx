import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { CopyDialog, type CopySource } from "./CopyMeal";
import type { LogEntry } from "./types";
import { YesterdayCard } from "./YesterdayCard";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/hooks/use-local-today", () => ({
  useLocalToday: () => "2026-12-24",
}));

const entry = (id: string, foodName: string, loggedHour = 8) =>
  ({
    id,
    foodName,
    loggedHour,
    entryKind: "food",
    caloriesKcal: 100.4,
  }) as LogEntry;

type Sent = {
  url: string;
  body: { copies: { id: string; entryId: string }[] };
};
let sent: Sent[];
let days: Record<string, LogEntry[]>;
let lost: boolean;
beforeEach(() => {
  vi.mocked(toast.error).mockClear();
  vi.mocked(toast.success).mockClear();
  sent = [];
  lost = false;
  days = {
    "2026-12-23": [
      entry("a", "Greek yogurt, plain"),
      entry("b", "Rolled oats"),
      entry("c", "Rice", 13),
    ],
    "2026-12-24": [],
  };
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (init?.method === "POST") {
      const body = JSON.parse(String(init.body));
      sent.push({ url, body });
      if (lost) {
        throw new TypeError("Failed to fetch");
      }
      return Response.json({ entries: body.copies ?? [] });
    }
    return Response.json({ entries: days[url.split("date=")[1]!] ?? [] });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(page: React.ReactNode) {
  render(
    <QueryClientProvider client={new QueryClient()}>{page}</QueryClientProvider>
  );
}
const card = (onLogged = () => {}, date = "2026-12-24") => (
  <YesterdayCard date={date} hour={8} onLogged={onLogged} today="2026-12-24" />
);

it("adds yesterday's meal at this hour in one tap, with one Undo", async () => {
  const onLogged = vi.fn();
  show(card(onLogged));
  expect(await screen.findByText("Yesterday at 8 AM")).toBeInTheDocument();
  expect(screen.getByText(/Greek yogurt, Rolled oats · 201/)).toBeVisible();
  const button = screen.getByRole("button", { name: "Add all 2" });
  fireEvent.click(button);
  fireEvent.click(button);
  await waitFor(() => expect(onLogged).toHaveBeenCalled());
  expect(sent).toHaveLength(1);
  expect(sent[0]).toMatchObject({
    url: "/api/nutrition/entries/copy",
    body: {
      localDate: "2026-12-24",
      loggedHour: 8,
      copies: [{ entryId: "a" }, { entryId: "b" }],
    },
  });
  const [message, options] = vi.mocked(toast.success).mock.calls[0]!;
  expect(message).toBe("Added 2 foods to 8 AM");
  (options!.action as unknown as { onClick: () => void }).onClick();
  await waitFor(() => expect(sent).toHaveLength(2));
  const { copies } = sent[0]!.body;
  expect(sent[1]).toEqual({
    url: "/api/nutrition/entries/remove",
    body: { ids: copies.map(({ id }) => id) },
  });
});

it("tries again with the same ids after the connection dropped", async () => {
  lost = true;
  show(card());
  const button = await screen.findByRole("button", { name: "Add all 2" });
  fireEvent.click(button);
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith(
      expect.stringContaining("Couldn't tell whether the food was logged")
    )
  );
  await waitFor(() => expect(button).toBeEnabled());
  fireEvent.click(button);
  await waitFor(() => expect(sent).toHaveLength(2));
  expect(sent[1]).toEqual(sent[0]);
});

it("is not offered without a meal, or once it is in the log", async () => {
  days["2026-12-24"] = [
    entry("x", "Rolled oats"),
    entry("y", "Greek yogurt, plain"),
  ];
  show(
    <>
      {card()}
      {card(() => {}, "2026-12-25")}
      {card(() => {}, "2026-12-23")}
    </>
  );
  // The 25th follows a day with that meal, so only that card shows.
  expect(await screen.findByText("Today at 8 AM")).toBeInTheDocument();
  expect(screen.getAllByRole("region")).toHaveLength(1);
});

it.each<[string, Partial<CopySource>, string, object]>([
  [
    "a meal",
    { hour: 8 },
    "Copy 8 AM from yesterday",
    { localDate: "2026-12-24", loggedHour: 8 },
  ],
  [
    "a whole day",
    { hour: null },
    "Copy all of yesterday",
    { localDate: "2026-12-24" },
  ],
])("copies %s to the day that is chosen", async (_what, source, title, to) => {
  const onClose = vi.fn();
  const entries = days["2026-12-23"]!;
  show(
    <CopyDialog
      onClose={onClose}
      source={{ date: "2026-12-23", hour: null, entries, ...source }}
    />
  );
  expect(screen.getByRole("dialog", { name: title })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Copy 3 foods" }));
  await waitFor(() => expect(onClose).toHaveBeenCalled());
  const { copies, ...rest } = sent[0]!.body;
  expect(rest).toEqual(to);
  expect(copies).toHaveLength(3);
});
