import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { StreakAndGoals } from "@/components/dashboard/StreakAndGoals";
import { useWeeklyGoals } from "@/components/goals/api";
import { weeklyGoals } from "@/components/goals/goals-fixture";
import { streak } from "@/components/streak/streak-fixture";

const Bars = () => <StreakAndGoals goals={useWeeklyGoals()} />;

beforeEach(() => {
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
    }) as unknown as MediaQueryList;
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(down?: "streak" | "goals") {
  vi.stubGlobal("fetch", async (url: string) => {
    const asked = url === "/api/streak" ? "streak" : "goals";
    if (asked === down) {
      return new Response("no", { status: 500 });
    }
    return Response.json(asked === "streak" ? streak(17, 0) : weeklyGoals());
  });
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <Bars />
    </QueryClientProvider>
  );
}

it("puts the streak right above the goals, and each opens its own details", async () => {
  show();
  const top = await screen.findByTestId("streak-bar");
  const goals = await screen.findByTestId("weekly-goals");
  expect(
    [...screen.getByRole("region", { name: /Streak and/ }).children].filter(
      (child) => child.tagName === "BUTTON"
    )
  ).toEqual([top, goals]);

  fireEvent.click(top);
  expect(await screen.findByRole("dialog")).toHaveAccessibleName(
    "17 day streak"
  );
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  fireEvent.click(goals);
  expect(await screen.findByRole("dialog")).toHaveAccessibleName(
    "Weekly goals"
  );
});

it.each([
  ["streak", "weekly-goals", "Couldn't load your streak."],
  ["goals", "streak-bar", "Couldn't load this week's goals."],
] as const)("keeps the other bar without the %s", async (down, left, says) => {
  show(down);
  expect(await screen.findByRole("alert")).toHaveTextContent(says);
  expect(await screen.findByTestId(left)).toBeInTheDocument();
});
