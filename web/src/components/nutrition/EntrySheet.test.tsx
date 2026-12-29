import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { EntrySheet } from "./EntrySheet";
import type { FoodResult, LogEntry } from "./types";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

beforeEach(() => vi.clearAllMocks());
afterEach(() => vi.unstubAllGlobals());

const oats: LogEntry = {
  id: "e1",
  localDate: "2026-12-10",
  loggedHour: 8,
  loggedMinute: 0,
  entryKind: "food",
  foodId: "f1",
  foodName: "Rolled oats",
  brand: null,
  servingLabel: "100 g",
  servingQuantity: 1,
  gramWeight: 100,
  caloriesKcal: 380,
  proteinG: 13,
  carbsG: 67,
  fatG: 7,
  fiberG: 10,
};
const quick: LogEntry = {
  ...oats,
  id: "q1",
  entryKind: "quick_add",
  foodId: null,
  foodName: "Lunch out",
  servingLabel: null,
  gramWeight: null,
};
const food: FoodResult = {
  id: "f1",
  source: "custom",
  externalId: null,
  barcode: null,
  name: "Rolled oats",
  brand: null,
  caloriesKcal: 380,
  proteinG: 13,
  carbsG: 67,
  fatG: 7,
  fiberG: 10,
  servings: [
    { label: "100 g", gramWeight: 100 },
    { label: "cup", gramWeight: 80 },
  ],
};

function open(
  entry: LogEntry,
  {
    found = food,
    photoCount = 0,
  }: { found?: FoodResult | null; photoCount?: number } = {}
) {
  const changes: { url: string; method: string; body: unknown }[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      if (!init?.method) {
        return new Response(JSON.stringify({ food: found }));
      }
      changes.push({
        url,
        method: init.method,
        body: init.body ? JSON.parse(init.body as string) : undefined,
      });
      return new Response(JSON.stringify({}));
    })
  );
  const onClose = vi.fn();
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <EntrySheet
        entry={entry}
        fluidUnit="ml"
        focusAmount={false}
        onAddPhoto={() => {}}
        onClose={onClose}
        photoCount={photoCount}
      />
    </QueryClientProvider>
  );
  return { changes, onClose };
}

const type = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
const save = () =>
  fireEvent.click(screen.getByRole("button", { name: "Save" }));

describe("EntrySheet", () => {
  it("changes the amount, serving and time in one save", async () => {
    const { changes, onClose } = open(oats);
    await screen.findByRole("option", { name: "cup (80 g)" });
    type("Amount", "1,5");
    type("Serving", "cup");
    type("Time", "13");
    // 1.5 cups of 80 g.
    expect(screen.getByText("456 kcal")).toBeInTheDocument();
    save();
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(changes).toEqual([
      {
        url: "/api/nutrition/entries/e1",
        method: "PATCH",
        body: { loggedHour: 13, servingQuantity: 1.5, servingLabel: "cup" },
      },
    ]);
  });

  it("saves nothing when nothing changed", async () => {
    const { changes, onClose } = open(oats);
    save();
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(changes).toEqual([]);
  });

  it("moves a food whose amount is over what can be typed", async () => {
    const { changes } = open({ ...oats, servingQuantity: 168 });
    type("Time", "9");
    save();
    await waitFor(() => expect(changes[0]?.body).toEqual({ loggedHour: 9 }));
  });

  it("scales the entry's own numbers when its serving was renamed", async () => {
    // 3 × "1 cup" of 240 g, 100 kcal for 100 g; the cup is now a tub of 500 g.
    const { changes } = open(
      {
        ...oats,
        servingLabel: "1 cup",
        servingQuantity: 3,
        gramWeight: 720,
        caloriesKcal: 720,
      },
      {
        found: {
          ...food,
          caloriesKcal: 100,
          servings: [
            { label: "1 tub", gramWeight: 500, isDefault: true },
            { label: "100 g", gramWeight: 100 },
          ],
        },
      }
    );
    await screen.findByRole("option", { name: /1 tub/ });
    type("Amount", "1");
    // What the server stores: `stored-numbers.db.test.ts`.
    expect(screen.getByText("240 kcal")).toBeInTheDocument();
    type("Serving", "1 tub");
    expect(screen.getByText("500 kcal")).toBeInTheDocument();
    save();
    await waitFor(() =>
      expect(changes[0]?.body).toEqual({
        servingQuantity: 1,
        servingLabel: "1 tub",
      })
    );
  });

  it("still changes the amount of a food that is gone", async () => {
    const { changes } = open(oats, { found: null });
    type("Amount", "2");
    expect(screen.getByText("760 kcal")).toBeInTheDocument();
    expect(screen.getAllByRole("option", { name: "100 g" })).toHaveLength(1);
    save();
    await waitFor(() =>
      expect(changes[0]?.body).toEqual({ servingQuantity: 2 })
    );
  });

  it.each(["", "a lot", "0", "101"])(
    "says that %j is not an amount, and stays open",
    async (typed) => {
      const { changes, onClose } = open(oats);
      type("Amount", typed);
      save();
      expect(await screen.findByRole("alert")).toBeInTheDocument();
      expect(onClose).not.toHaveBeenCalled();
      expect(changes).toEqual([]);
    }
  );

  it("changes a quick add's name and numbers", async () => {
    const { changes } = open(quick);
    type("Name", "Lunch with Sam");
    type("Calories", "650");
    type("Fat, g", "");
    save();
    await waitFor(() =>
      expect(changes[0]?.body).toEqual({
        name: "Lunch with Sam",
        caloriesKcal: 650,
        fatG: 0,
      })
    );
  });

  it("moves a drink's volume with its amount, until it is typed", async () => {
    const { changes } = open({ ...oats, volumeMl: 200 });
    type("Amount", "2");
    expect(screen.getByLabelText("Drink, ml")).toHaveValue("400");
    type("Drink, ml", "350");
    type("Amount", "3");
    expect(screen.getByLabelText("Drink, ml")).toHaveValue("350");
    save();
    await waitFor(() =>
      expect(changes[0]?.body).toEqual({ servingQuantity: 3, volumeMl: 350 })
    );
  });

  it("says that an empty volume is not a drink", async () => {
    const { changes } = open({ ...oats, volumeMl: 200 });
    type("Drink, ml", "");
    save();
    await waitFor(() => expect(changes[0]?.body).toEqual({ volumeMl: null }));
  });

  it.each(["1,500", "1.500"])(
    "says how to write a drink volume of %s",
    async (typed) => {
      const { changes } = open(quick);
      type("Drink, ml", typed);
      save();
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "Enter the volume as a plain number, like 355"
      );
      expect(changes).toEqual([]);
    }
  );

  it("deletes with Undo, which brings the food back", async () => {
    const { changes, onClose } = open(oats);
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(toast.success).toHaveBeenCalled());
    expect(onClose).toHaveBeenCalled();
    const [message, options] = vi.mocked(toast.success).mock.calls[0]!;
    expect(message).toBe("Rolled oats deleted");
    const undo = options?.action as unknown as { onClick: () => void };
    await act(async () => undo.onClick());
    expect(changes.map(({ method, url }) => `${method} ${url}`)).toEqual([
      "DELETE /api/nutrition/entries/e1",
      "POST /api/nutrition/entries/e1/restore",
    ]);
  });

  it("stops offering photos at four", () => {
    open(oats, { photoCount: 4 });
    expect(
      screen.getByRole("button", { name: "4 photos added" })
    ).toBeDisabled();
  });
});
