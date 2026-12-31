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
import { AddFoodDialog } from "./AddFoodDialog";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

beforeEach(() => {
  vi.mocked(toast.error).mockClear();
  vi.mocked(toast.success).mockClear();
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

it("scans on after a barcode that nobody knows", async () => {
  let seen = "11111111";
  vi.stubGlobal("navigator", {
    ...navigator,
    mediaDevices: { getUserMedia: async () => ({ getTracks: () => [] }) },
  });
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue();
  vi.stubGlobal(
    "BarcodeDetector",
    class {
      detect = async () => [{ rawValue: seen }];
    }
  );
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) =>
      path.endsWith("/recents")
        ? Response.json({ items: [] })
        : path.endsWith("/barcode/22222222")
          ? Response.json({
              food: {
                id: "oats",
                name: "Rolled oats",
                brand: null,
                servings: [
                  { label: "100 g", gramWeight: 100, isDefault: true },
                ],
                servingLabel: "100 g",
                caloriesKcal: 370,
                proteinG: 13,
                carbsG: 60,
                fatG: 7,
                fiberG: 10,
              },
            })
          : Response.json(
              { error: "No food found for that barcode" },
              { status: 404 }
            )
    )
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AddFoodDialog date="2026-12-23" hour={8} onOpenChange={() => {}} open />
    </QueryClientProvider>
  );
  fireEvent.click(screen.getByRole("button", { name: "Scan a barcode" }));
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith("No food found for that barcode")
  );
  seen = "22222222";
  expect(await screen.findByText(/Rolled oats/)).toBeInTheDocument();
  expect(toast.error).toHaveBeenCalledTimes(1);
});

/** Opens Quick add; `sent` holds what the server gets. */
function openQuickAdd() {
  const sent: Record<string, unknown>[] = [];
  vi.stubGlobal("fetch", async (_url: string, init?: RequestInit) => {
    if (init?.method !== "POST") {
      return Response.json({ items: [] });
    }
    sent.push(JSON.parse(String(init.body)));
    return Response.json({ entries: [{ id: "e1" }] });
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AddFoodDialog date="2026-12-23" hour={8} onOpenChange={() => {}} open />
    </QueryClientProvider>
  );
  fireEvent.click(screen.getByRole("button", { name: "Quick add" }));
  return sent;
}
const type = (label: string | RegExp, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
const logQuickAdd = () =>
  fireEvent.click(screen.getByRole("button", { name: "Log quick add" }));

it.each([
  ["no calories", "", "", "Enter calories"],
  ["calories it cannot read", "1,500", "", "Enter calories as a plain number"],
  ["a volume it cannot read", "90", "a glass", "Enter the drink volume as a"],
])("logs nothing for %s, and says so", async (_what, kcal, volume, message) => {
  const sent = openQuickAdd();
  type("Calories", kcal);
  type(/^Drink volume/, volume);
  logQuickAdd();
  await waitFor(() =>
    expect(toast.error).toHaveBeenLastCalledWith(
      expect.stringContaining(message)
    )
  );
  expect(sent).toEqual([]);
  expect(toast.success).not.toHaveBeenCalled();
});

it("reads a decimal comma, and logs macros left empty as none", async () => {
  const sent = openQuickAdd();
  type("Calories", "90,5");
  type("Fat", "1,5");
  type(/^Drink volume/, "12,5");
  logQuickAdd();
  await waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]).toMatchObject({
    entries: [{ caloriesKcal: 90.5, fatG: 1.5, proteinG: 0, volumeMl: 12.5 }],
  });
});

const OATS = {
  id: "oats",
  source: "usda",
  externalId: "1",
  barcode: null,
  name: "Rolled oats",
  brand: null,
  caloriesKcal: 379,
  proteinG: 13.2,
  carbsG: 67.7,
  fatG: 6.5,
  fiberG: 10.1,
  servings: [
    { label: "1 cup", gramWeight: 80, isDefault: true },
    { label: "100 g", gramWeight: 100 },
  ],
  lastLogged: {
    servingLabel: "1 cup",
    servingQuantity: 0.75,
    gramWeight: 60,
    volumeMl: null,
  },
};
const LUNCH = {
  name: "Canteen lunch",
  caloriesKcal: 650,
  proteinG: 35,
  carbsG: 60,
  fatG: 28,
  fiberG: 0,
  volumeMl: 330,
};

/** Opens Add food with these two as the recent foods. */
function openRecents(answer: () => Promise<Response> | Response) {
  const sent: Record<string, unknown>[] = [];
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    if (init?.method === "POST") {
      sent.push(JSON.parse(String(init.body)));
      return answer();
    }
    return Response.json(
      url.includes("/search")
        ? {
            foods: [
              OATS,
              { ...OATS, id: "milk", name: "Oat milk", lastLogged: null },
            ],
            sources: [],
          }
        : url.includes("/usual") || url.includes("/entries")
          ? { items: [], entries: [] }
          : {
              items: [
                { kind: "food", food: OATS },
                { kind: "quick_add", quickAdd: LUNCH },
              ],
            }
    );
  });
  const onOpenChange = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AddFoodDialog
        date="2026-12-23"
        hour={8}
        onOpenChange={onOpenChange}
        open
      />
    </QueryClientProvider>
  );
  return { sent, onOpenChange };
}
const logged = () => Response.json({ entries: [{ id: "e1" }] });

it("opens on recent foods, ready to type", async () => {
  openRecents(logged);
  expect(await screen.findByText("¾ cup · 227 kcal · P 8")).toBeVisible();
  expect(screen.getByText("Quick add · 650 kcal · P 35")).toBeVisible();
  expect(screen.getByLabelText("Search foods")).toHaveFocus();
  expect(screen.getByRole("dialog", { name: "Add to 8 AM" })).toBeVisible();
});

it("logs a food in its last serving and amount, once for two taps", async () => {
  let release = () => {};
  const { sent, onOpenChange } = openRecents(async () => {
    await new Promise<void>((resolve) => {
      release = resolve;
    });
    return logged();
  });
  fireEvent.click(await screen.findByText("Rolled oats"));
  const button = screen.getByRole("button", { name: "Log food" });
  fireEvent.click(button);
  fireEvent.submit(button.closest("form")!);
  await waitFor(() => expect(sent).toHaveLength(1));
  release();
  await waitFor(() => expect(onOpenChange).toHaveBeenCalledWith(false));
  expect(sent).toEqual([
    {
      localDate: "2026-12-23",
      loggedHour: 8,
      entries: [
        {
          // Its own id, so that sending it again logs it once.
          id: expect.stringMatching(/^[0-9a-f-]{36}$/),
          kind: "food",
          foodId: "oats",
          servingLabel: "1 cup",
          servingQuantity: 0.75,
        },
      ],
    },
  ]);
});

it("logs a quick add again with its numbers and volume", async () => {
  const { sent } = openRecents(logged);
  fireEvent.click(await screen.findByText("Canteen lunch"));
  logQuickAdd();
  await waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]).toMatchObject({
    entries: [{ kind: "quick_add", ...LUNCH }],
  });
});

it("logs to another hour when it was changed", async () => {
  const { sent } = openRecents(logged);
  fireEvent.click(
    screen.getByRole("button", { name: /Change the day or hour/ })
  );
  fireEvent.change(await screen.findByLabelText("Hour"), {
    target: { value: "13" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(await screen.findByText("Add to 1 PM")).toBeInTheDocument();
  fireEvent.click(await screen.findByText("Rolled oats"));
  fireEvent.click(screen.getByRole("button", { name: "Log food" }));
  await waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]).toMatchObject({ loggedHour: 13 });
});

it("shows what matches in recents at once, and other foods below", async () => {
  openRecents(logged);
  await screen.findByText("Rolled oats");
  fireEvent.change(screen.getByLabelText("Search foods"), {
    target: { value: "oat" },
  });
  expect(screen.queryByText("Canteen lunch")).toBeNull();
  expect(await screen.findByText("Oat milk")).toBeInTheDocument();
  // Found by both, listed once.
  expect(screen.getAllByText("Rolled oats")).toHaveLength(1);
});

const press = (name: string | RegExp) =>
  fireEvent.click(screen.getByRole("button", { name }));

it("logs several foods together, with amounts changed on the way", async () => {
  const { sent, onOpenChange } = openRecents(() =>
    Response.json({ entries: [{ id: "e1" }, { id: "e2" }] }, { status: 201 })
  );
  await screen.findByText("Rolled oats");
  press("Pick Rolled oats");
  press("Pick Canteen lunch");
  expect(
    screen.getByRole("button", { name: "Take out Rolled oats" })
  ).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByText("2 foods · 877 kcal")).toBeInTheDocument();
  // A tap outside would lose them.
  fireEvent.pointerDown(document.body);
  expect(onOpenChange).not.toHaveBeenCalled();

  press(/Change amounts/);
  fireEvent.change(screen.getByLabelText("Quantity of Rolled oats"), {
    target: { value: "nope" },
  });
  press("Log 2");
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith(
      expect.stringContaining("Enter a quantity for Rolled oats")
    )
  );
  expect(sent).toEqual([]);
  fireEvent.change(screen.getByLabelText("Quantity of Rolled oats"), {
    target: { value: "1,5" },
  });
  press("Log 2");
  press("Log 2");
  await waitFor(() => expect(onOpenChange).toHaveBeenCalledWith(false));
  expect(sent).toHaveLength(1);
  expect(sent[0]).toEqual({
    localDate: "2026-12-23",
    loggedHour: 8,
    entries: [
      {
        id: expect.any(String),
        kind: "food",
        foodId: "oats",
        servingLabel: "1 cup",
        servingQuantity: 1.5,
      },
      { id: expect.any(String), kind: "quick_add", ...LUNCH },
    ],
  });
  expect(toast.success).toHaveBeenCalledWith(
    "Logged 2 foods to 8 AM",
    expect.objectContaining({
      action: expect.objectContaining({ label: "Undo" }),
    })
  );
});

it("adds an opened food to those that wait, in place of logging it alone", async () => {
  const { sent } = openRecents(logged);
  await screen.findByText("Rolled oats");
  press("Pick Canteen lunch");
  fireEvent.click(screen.getByText("Rolled oats"));
  expect(screen.queryByRole("button", { name: "Log food" })).toBeNull();
  fireEvent.change(screen.getByLabelText("Quantity"), {
    target: { value: "2" },
  });
  press("Add to the others");
  expect(await screen.findByText("2 foods · 1256 kcal")).toBeInTheDocument();
  // Opened again it has that amount, and can be taken out.
  fireEvent.click(screen.getByText("Rolled oats"));
  expect(screen.getByLabelText("Quantity")).toHaveValue("2");
  press("Back to the list");
  press("Take out Rolled oats");
  expect(screen.getByText("1 food · 650 kcal")).toBeInTheDocument();
  press("Take out Canteen lunch");
  expect(screen.queryByRole("region", { name: "Foods to log" })).toBeNull();
  expect(sent).toEqual([]);
});

it("lists what is usual for the hour first, and once", async () => {
  vi.stubGlobal("fetch", async (url: string) => {
    const oats = { kind: "food", food: OATS };
    const lunch = { kind: "quick_add", quickAdd: LUNCH };
    return Response.json(
      url === "/api/nutrition/foods/usual?date=2026-12-23&hour=8"
        ? { items: [oats] }
        : url.includes("/recents")
          ? { items: [lunch, oats] }
          : { entries: [] }
    );
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AddFoodDialog date="2026-12-23" hour={8} onOpenChange={() => {}} open />
    </QueryClientProvider>
  );
  const usual = await screen.findByRole("region", {
    name: "Usually around 8 AM",
  });
  expect(usual).toHaveTextContent("Rolled oats");
  const recent = screen.getByRole("region", { name: "Recent" });
  expect(recent).toHaveTextContent("Canteen lunch");
  expect(recent).not.toHaveTextContent("Rolled oats");
});
