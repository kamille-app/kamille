import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { useCallback, useState, type ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { HealthSearch } from "@/lib/health/page-search";
import { msUntilNextLocalMidnight } from "@/hooks/use-local-today";
import type {
  DayResponse,
  NutritionProfile,
  ProfileResponse,
} from "@/components/nutrition/types";
import { HealthScreen } from "@/components/health/HealthScreen";

vi.mock("@tanstack/react-router", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("@tanstack/react-router")>();
  return {
    ...actual,
    Link: ({ children, to }: { children: ReactNode; to: string }) => (
      <a href={to}>{children}</a>
    ),
  };
});

vi.mock("@/components/nutrition/AddFoodDialog", () => ({
  AddFoodDialog: ({ open }: { open: boolean }) =>
    open ? <p>Add food dialog</p> : null,
}));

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

const profileResponse: ProfileResponse = {
  profile,
  goal: null,
  program: null,
  prefill: { weightKg: null, heightCm: null, weightUnit: "kg" },
};

function dayResponse(date: string): DayResponse {
  return {
    date,
    profile,
    goal: null,
    program: null,
    status: "normal",
    notes: null,
    weightUnit: "kg",
    weighInKg: null,
    totals: {
      caloriesKcal: 0,
      proteinG: 0,
      carbsG: 0,
      fatG: 0,
      fiberG: 0,
    },
    entries: [],
  };
}

function HealthHarness({
  initial,
  navigations,
  searchRef,
}: {
  initial: HealthSearch;
  navigations: HealthSearch[];
  searchRef: { current: HealthSearch };
}) {
  const [search, setSearch] = useState(initial);
  searchRef.current = search;
  const navigate = useCallback(
    ({ search: next }: { search: HealthSearch }) => {
      navigations.push(next);
      setSearch(next);
    },
    [navigations]
  );
  return <HealthScreen navigate={navigate} search={search} />;
}

function renderHealth(initial: HealthSearch = { tab: "food" }) {
  const dayCalls: string[] = [];
  const navigations: HealthSearch[] = [];
  const searchRef = { current: initial };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/nutrition/profile") {
        return Response.json(profileResponse);
      }
      if (url.startsWith("/api/nutrition/week")) {
        return Response.json({ start: "2026-12-07", days: [] });
      }
      if (url.startsWith("/api/nutrition/day")) {
        const date = new URL(url, "http://kamille.test").searchParams.get(
          "date"
        );
        if (!date) {
          throw new Error(`Day request missing date: ${url}`);
        }
        dayCalls.push(date);
        return Response.json(dayResponse(date));
      }
      throw new Error(`Unexpected fetch ${url}`);
    })
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <HealthHarness
        initial={initial}
        navigations={navigations}
        searchRef={searchRef}
      />
    </QueryClientProvider>
  );
  return { dayCalls, navigations, searchRef };
}

function shownDay(): string | null {
  return document.querySelector("[data-day]")?.getAttribute("data-day") ?? null;
}

describe("Health page across midnight", () => {
  let visibility: DocumentVisibilityState = "visible";

  beforeEach(() => {
    visibility = "visible";
    vi.useFakeTimers({ shouldAdvanceTime: true });
    vi.setSystemTime(new Date(2026, 11, 13, 23, 30, 0));
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      get: () => visibility,
    });
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  it("shows and requests the new day when the tab becomes visible after midnight", async () => {
    const { dayCalls } = renderHealth();
    expect(
      await screen.findByRole("button", { name: /Today, Dec 13/ })
    ).toBeTruthy();
    expect(dayCalls).toContain("2026-12-13");

    visibility = "hidden";
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    await act(async () => {
      document.dispatchEvent(new Event("visibilitychange"));
    });

    vi.setSystemTime(new Date(2026, 11, 14, 8, 0, 0));
    visibility = "visible";
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    await act(async () => {
      document.dispatchEvent(new Event("visibilitychange"));
      window.dispatchEvent(new Event("focus"));
    });

    expect(
      await screen.findByRole("button", { name: /Today, Dec 14/ })
    ).toBeTruthy();
    expect(shownDay()).toBe("2026-12-14");
    await waitFor(() => expect(dayCalls).toContain("2026-12-14"));
  });

  it("keeps the open day across midnight and labels it yesterday", async () => {
    const { dayCalls } = renderHealth();
    expect(
      await screen.findByRole("button", { name: /Today, Dec 13/ })
    ).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Add food" }));
    expect(screen.getByText("Add food dialog")).toBeTruthy();

    await act(async () => {
      await vi.advanceTimersByTimeAsync(
        msUntilNextLocalMidnight(new Date(2026, 11, 13, 23, 30, 0))
      );
    });

    expect(
      await screen.findByRole("button", { name: /Yesterday, Dec 13/ })
    ).toBeTruthy();
    expect(shownDay()).toBe("2026-12-13");
    expect(screen.getByText("Add food dialog")).toBeTruthy();
    expect(dayCalls.includes("2026-12-14")).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "Next day" }));
    expect(
      await screen.findByRole("button", { name: /Today, Dec 14/ })
    ).toBeTruthy();
    expect(shownDay()).toBe("2026-12-14");
    await waitFor(() => expect(dayCalls).toContain("2026-12-14"));
  });

  it("leaves an explicit date alone when the day changes", async () => {
    const { dayCalls } = renderHealth({ tab: "food", date: "2026-12-10" });
    expect(
      await screen.findByRole("button", { name: /Thu, Dec 10/ })
    ).toBeTruthy();
    expect(shownDay()).toBe("2026-12-10");
    expect(dayCalls).toContain("2026-12-10");

    await act(async () => {
      await vi.advanceTimersByTimeAsync(
        msUntilNextLocalMidnight(new Date(2026, 11, 13, 23, 30, 0))
      );
    });

    expect(shownDay()).toBe("2026-12-10");
    expect(
      screen.getByRole("button", { name: /Thu, Dec 10. Pick a date/ })
    ).toBeTruthy();
    expect(dayCalls.every((date) => date === "2026-12-10")).toBe(true);
  });

  it("follows the new day when a visible focused page wakes long after midnight", async () => {
    const { dayCalls, navigations, searchRef } = renderHealth();
    expect(
      await screen.findByRole("button", { name: /Today, Dec 13/ })
    ).toBeTruthy();

    vi.setSystemTime(new Date(2026, 11, 14, 8, 0, 0));
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
      await vi.runOnlyPendingTimersAsync();
    });

    expect(
      await screen.findByRole("button", { name: /Today, Dec 14/ })
    ).toBeTruthy();
    expect(shownDay()).toBe("2026-12-14");
    await waitFor(() => expect(dayCalls).toContain("2026-12-14"));
    expect(searchRef.current.date).toBeUndefined();
    expect(navigations.every((search) => search.date == null)).toBe(true);
  });

  it("drops date from the address when stepping back to today", async () => {
    const { dayCalls, searchRef } = renderHealth();
    expect(
      await screen.findByRole("button", { name: /Today, Dec 13/ })
    ).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Previous day" }));
    expect(
      await screen.findByRole("button", { name: /Yesterday, Dec 12/ })
    ).toBeTruthy();
    expect(searchRef.current.date).toBe("2026-12-12");

    fireEvent.click(screen.getByRole("button", { name: "Next day" }));
    expect(
      await screen.findByRole("button", { name: /Today, Dec 13/ })
    ).toBeTruthy();
    expect(searchRef.current.date).toBeUndefined();

    visibility = "hidden";
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    await act(async () => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    vi.setSystemTime(new Date(2026, 11, 14, 8, 0, 0));
    visibility = "visible";
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    await act(async () => {
      document.dispatchEvent(new Event("visibilitychange"));
      window.dispatchEvent(new Event("focus"));
    });

    expect(
      await screen.findByRole("button", { name: /Today, Dec 14/ })
    ).toBeTruthy();
    expect(shownDay()).toBe("2026-12-14");
    expect(searchRef.current.date).toBeUndefined();
    await waitFor(() => expect(dayCalls).toContain("2026-12-14"));
  });

  it("navigates once when holding the open day across midnight", async () => {
    const { navigations } = renderHealth();
    expect(
      await screen.findByRole("button", { name: /Today, Dec 13/ })
    ).toBeTruthy();

    await act(async () => {
      await vi.advanceTimersByTimeAsync(
        msUntilNextLocalMidnight(new Date(2026, 11, 13, 23, 30, 0))
      );
    });

    expect(
      await screen.findByRole("button", { name: /Yesterday, Dec 13/ })
    ).toBeTruthy();
    expect(navigations).toEqual([
      expect.objectContaining({ tab: "food", date: "2026-12-13" }),
    ]);
  });
});

describe("Health on a phone", () => {
  beforeEach(() => {
    // The title names the year of a day only when it is not this year.
    vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 13, 12) });
    Element.prototype.scrollIntoView = () => {};
    Element.prototype.hasPointerCapture = () => false;
  });
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("opens every tab from the title, with the current one marked", async () => {
    const { searchRef } = renderHealth({ tab: "food", date: "2026-12-10" });
    fireEvent.keyDown(
      screen.getByRole("button", { name: "Dec 10, Health pages" }),
      { key: "Enter" }
    );
    const items = await screen.findAllByRole("menuitemradio");
    expect(items.map((item) => item.textContent)).toEqual([
      "Food",
      "Recipes",
      "Strategy",
      "Measurements",
      "Whoop",
    ]);
    expect(items[0]).toBeChecked();
    fireEvent.click(items[4]!);
    expect(searchRef.current).toEqual({ tab: "whoop", date: "2026-12-10" });
    expect(
      await screen.findByRole("button", { name: "Whoop, Health pages" })
    ).toBeTruthy();
  });

  it("goes back to today from another week", async () => {
    const { searchRef } = renderHealth({ tab: "food", date: "2020-02-03" });
    const [today] = await screen.findAllByRole("button", { name: "Today" });
    fireEvent.click(today!);
    expect(searchRef.current.date).toBeUndefined();
  });
});
