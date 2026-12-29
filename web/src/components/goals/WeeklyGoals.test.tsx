import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { useWeeklyGoals } from "@/components/goals/api";
import { weeklyGoals } from "@/components/goals/goals-fixture";
import { WeeklyGoalsBar } from "@/components/goals/WeeklyGoalsBar";
import type { WeeklyGoals } from "@/lib/weekly-goals/weeks";

const Bar = () => <WeeklyGoalsBar goals={useWeeklyGoals()} />;

let sent: unknown[] = [];

function show(first: WeeklyGoals, answer: WeeklyGoals | null = first) {
  sent = [];
  vi.stubGlobal("fetch", async (_url: string, init?: RequestInit) => {
    if (init?.method === "PATCH") {
      sent.push(JSON.parse(String(init.body)));
      return answer
        ? Response.json(answer)
        : Response.json({ error: "Reconnect Todoist" }, { status: 409 });
    }
    return Response.json(first);
  });
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <Bar />
    </QueryClientProvider>
  );
}

async function openSheet() {
  fireEvent.click(await screen.findByTestId("weekly-goals"));
  return within(await screen.findByRole("dialog"));
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("shows this week against each number, and a streak only when there is one", async () => {
  show(weeklyGoals());
  const card = await screen.findByTestId("weekly-goals");
  expect(within(card).getByTestId("goal-food").textContent).toBe(
    "Food 4 of 5 days2 weeks in a row"
  );
  expect(within(card).getByTestId("goal-workouts").textContent).toBe(
    "Workouts 3 of 3 days3 weeks in a row"
  );
  cleanup();
  show(weeklyGoals({ counts: { food: [2] } }));
  expect((await screen.findByTestId("goal-food")).textContent).toBe(
    "Food 2 of 5 days"
  );
});

it("tells someone new what to do, and leaves tasks out without a number", async () => {
  show(weeklyGoals({ counts: {}, targets: { tasks: null } }));
  const card = await screen.findByTestId("weekly-goals");
  expect(card.textContent).toContain("Food 0 of 5 days");
  expect(card.textContent).toContain("Log food or a workout");
  expect(screen.queryByTestId("goal-tasks")).toBeNull();
});

it("stays there with every goal off, to turn one on again", async () => {
  const off = weeklyGoals({ off: ["food", "workouts", "tasks"] });
  show(off, weeklyGoals());
  expect((await screen.findByTestId("weekly-goals")).textContent).toContain(
    "No goals are on"
  );
  const sheet = await openSheet();
  fireEvent.click(sheet.getByRole("switch", { name: "Food" }));
  await waitFor(() => expect(sent).toEqual([{ goal: "food", on: true }]));
  await sheet.findByRole("list", { name: "Food, last 12 weeks" });
});

it("lists the last 12 weeks in words", async () => {
  show(weeklyGoals({ paused: [3] }));
  const sheet = await openSheet();
  const weeks = within(
    sheet.getByRole("list", { name: "Workouts, last 12 weeks" })
  ).getAllByRole("listitem");
  expect(weeks).toHaveLength(12);
  expect(weeks.slice(-5).map((week) => week.textContent)).toEqual([
    "Nov 23–29, 3 of 3 days, reached",
    "Nov 30–Dec 6, 1 of 3 days, paused",
    "Dec 7–13, 3 of 3 days, reached",
    "Dec 14–20, 4 of 3 days, reached",
    "Dec 21–27, 3 of 3 days, reached",
  ]);
});

it("changes the days with one press", async () => {
  show(weeklyGoals(), weeklyGoals({ targets: { food: 4 } }));
  const sheet = await openSheet();
  fireEvent.click(
    sheet.getByRole("button", { name: "Change the number for food" })
  );
  sheet.getByText(/Earlier weeks keep their number/);
  fireEvent.click(sheet.getByRole("radio", { name: "4 days a week" }));
  await sheet.findByText("4 days a week");
  expect(sent).toEqual([{ goal: "food", target: 4 }]);
});

it("says that the tasks are Todoist's, and brings the number back if it refuses", async () => {
  show(weeklyGoals(), null);
  const sheet = await openSheet();
  sheet.getByText(/your Todoist weekly goal/);
  fireEvent.click(
    sheet.getByRole("button", { name: "Change the number for tasks" })
  );
  fireEvent.change(sheet.getByLabelText("Tasks a week"), {
    target: { value: "30" },
  });
  fireEvent.click(sheet.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(sent).toEqual([{ goal: "tasks", target: 30 }]));
  await sheet.findByText("25 tasks a week");
});

it("pauses this week or last week", async () => {
  show(weeklyGoals(), weeklyGoals({ paused: [0] }));
  const sheet = await openSheet();
  fireEvent.click(sheet.getByRole("switch", { name: /This week/ }));
  await waitFor(() =>
    expect(sent).toEqual([{ week: "2026-12-21", paused: true }])
  );
  sheet.getByRole("switch", { name: /Last week.*Dec 14–20/ });
  expect(screen.getByTestId("weekly-goals").textContent).toContain("Paused");
});

it("offers to try again when the goals did not load", async () => {
  vi.stubGlobal("fetch", async () => new Response("no", { status: 500 }));
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <Bar />
    </QueryClientProvider>
  );
  await screen.findByText("Couldn't load this week's goals.");
  screen.getByRole("button", { name: "Try again" });
});
