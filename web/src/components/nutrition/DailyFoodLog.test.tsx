import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type {
  DayResponse,
  LogEntry,
  NutritionProfile,
  ProfileResponse,
  WeekDay,
} from "./types";
import { DailyFoodLog } from "./DailyFoodLog";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock("@/components/nutrition/AddFoodDialog", () => ({
  AddFoodDialog: ({ open, hour }: { open: boolean; hour: number }) =>
    open ? <p>Add food at hour {hour}</p> : null,
}));

beforeAll(() => {
  Element.prototype.scrollIntoView = () => {};
  Element.prototype.hasPointerCapture = () => false;
  Element.prototype.releasePointerCapture = () => {};
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const profile: NutritionProfile = {
  sex: "male",
  birthYear: 1995,
  heightCm: 180,
  activityLevel: "moderate",
  initialExpenditureKcal: null,
  checkinDayOfWeek: 1,
  minValidDayKcal: 500,
  timelineStartHour: 6,
  timelineEndHour: 22,
};

function entry(id: string, foodName: string, loggedHour: number): LogEntry {
  return {
    id,
    localDate: "2026-12-10",
    loggedHour,
    loggedMinute: 0,
    entryKind: "quick_add",
    foodId: null,
    foodName,
    brand: null,
    servingLabel: null,
    servingQuantity: 1,
    gramWeight: null,
    caloriesKcal: 300,
    proteinG: 20,
    carbsG: 30,
    fatG: 10,
    fiberG: 2,
  };
}

const day: DayResponse = {
  date: "2026-12-10",
  profile,
  goal: null,
  program: null,
  status: "normal",
  notes: null,
  weightUnit: "kg",
  weighInKg: null,
  totals: {
    caloriesKcal: 600,
    proteinG: 40,
    carbsG: 60,
    fatG: 20,
    fiberG: 4,
  },
  entries: [
    entry("e1", "Oatmeal", 8),
    entry("e2", "Burrito bowl", 10),
    {
      ...entry("e3", "Rolled oats", 10),
      entryKind: "food",
      servingQuantity: 2,
    },
  ],
};

function renderLog({
  day: shown = day,
  week = [],
}: { day?: DayResponse; week?: WeekDay[] } = {}) {
  const calls: { url: string; method: string; body?: string }[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      calls.push({
        url,
        method: init?.method ?? "GET",
        body: init?.body as string | undefined,
      });
      if (url.startsWith("/api/nutrition/week")) {
        return new Response(
          JSON.stringify({ start: "2026-12-07", days: week })
        );
      }
      if (url.startsWith("/api/nutrition/day")) {
        return new Response(JSON.stringify(shown));
      }
      return new Response(JSON.stringify({ entry: day.entries[0] }));
    })
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const profileResponse: ProfileResponse = {
    profile,
    goal: null,
    program: null,
    prefill: { weightKg: null, heightCm: null, weightUnit: "kg" },
  };
  render(
    <QueryClientProvider client={client}>
      <DailyFoodLog
        date="2026-12-10"
        onDateChange={() => {}}
        profile={profileResponse}
      />
    </QueryClientProvider>
  );
  return calls;
}

describe("DailyFoodLog", () => {
  it("shows carbs and fat, and opens a food to change it", async () => {
    renderLog();
    const row = await screen.findByRole("button", { name: /^Edit\s*Oatmeal/ });
    expect(row).toHaveTextContent("300 kcalP 20C 30F 10");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.click(row);
    const sheet = await screen.findByRole("dialog", { name: "Oatmeal" });
    expect(sheet).toHaveFocus();
  });

  it("opens a food from its amount, ready to type a new one", async () => {
    renderLog();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "Change the amount of Rolled oats, 2",
      })
    );
    await screen.findByRole("dialog", { name: "Rolled oats" });
    expect(screen.getByLabelText("Amount")).toHaveFocus();
  });

  it("starts with the first food, and folds the empty hours", async () => {
    renderLog();
    await screen.findByText("Oatmeal");
    expect(
      screen.getAllByRole("heading").map((hour) => hour.textContent)
    ).toEqual(["8 AM", "10 AM"]);
    expect(screen.getByText("600 kcal · P 40")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add food at 9 AM" }));
    expect(screen.getByText("Add food at hour 9")).toBeInTheDocument();
  });

  it("opens the hours before the first food to choose from", async () => {
    renderLog();
    await screen.findByText("Oatmeal");
    fireEvent.click(
      screen.getByRole("button", { name: "Add food at 6 to 7 AM" })
    );
    fireEvent.click(screen.getByRole("button", { name: "Add food at 7 AM" }));
    expect(screen.getByText("Add food at hour 7")).toBeInTheDocument();
  });

  it("adds food to an hour from its menu", async () => {
    renderLog();
    await screen.findByText("Oatmeal");
    fireEvent.keyDown(screen.getByRole("button", { name: "More for 10 AM" }), {
      key: "Enter",
    });
    fireEvent.click(
      await screen.findByRole("menuitem", { name: "Add food at 10 AM" })
    );
    expect(screen.getByText("Add food at hour 10")).toBeInTheDocument();
  });

  it("copies an hour from the same menu", async () => {
    const calls = renderLog();
    await screen.findByText("Oatmeal");
    fireEvent.keyDown(screen.getByRole("button", { name: "More for 8 AM" }), {
      key: "Enter",
    });
    fireEvent.click(
      await screen.findByRole("menuitem", { name: "Copy to today" })
    );
    await waitFor(() =>
      expect(calls).toContainEqual(
        expect.objectContaining({
          url: "/api/nutrition/entries/copy",
          body: expect.stringContaining('"entryId":"e1"'),
        })
      )
    );
  });

  it("measures a past day against the targets it had", async () => {
    const targets = (caloriesKcal: number) => ({
      caloriesKcal,
      proteinG: 150,
      carbsG: 250,
      fatG: 80,
      fiberG: 30,
    });
    renderLog({
      day: {
        ...day,
        program: {
          id: "now",
          targets: targets(2000),
        } as DayResponse["program"],
      },
      week: [{ date: day.date, caloriesKcal: 600, targets: targets(2500) }],
    });
    expect(
      await screen.findByRole("group", {
        name: "Calories 600 of 2,500 kcal, 1,900 left",
      })
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "Thursday, December 10, 600 of 2,500 kcal",
      })
    ).toHaveAttribute("aria-current", "date");
  });
});
