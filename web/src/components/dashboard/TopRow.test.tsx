import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { weeklyGoals } from "@/components/goals/goals-fixture";
import { streak } from "@/components/streak/streak-fixture";
import type { TrainingWeek } from "@/lib/training-week/assemble";
import { mixedTrainingWeek } from "./week-fixture";
import { WeekHome } from "./WeekHome";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: React.ReactNode }) => <a>{children}</a>,
  useNavigate: () => () => {},
}));

let current: (() => Promise<Response>) | TrainingWeek;

beforeEach(() => {
  current = mixedTrainingWeek();
  vi.stubGlobal("fetch", async (url: string) => {
    if (url.startsWith("/api/training-week")) {
      if (url.includes("week=")) {
        return Response.json({
          ...mixedTrainingWeek(),
          weekStart: "2026-11-30",
          isCurrentWeek: false,
        });
      }
      return typeof current === "function" ? current() : Response.json(current);
    }
    if (url === "/api/streak") {
      return Response.json(streak(17, 0));
    }
    if (url === "/api/weekly-goals") {
      return Response.json(weeklyGoals());
    }
    return Response.json({}, { status: 404 });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(week?: string) {
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <WeekHome week={week} />
    </QueryClientProvider>
  );
}
/** What shares the row with the streak and goals. */
const besideStreak = () =>
  screen.getByTestId("streak-and-goals").parentElement?.previousElementSibling;

it("puts Today first, with the streak and goals beside it", async () => {
  show();
  const today = await screen.findByTestId("today-row");
  expect(besideStreak()).toBe(today);
  expect(today).not.toHaveTextContent("Nothing here yet today");
});

it("fills Today when the day has nothing", async () => {
  const week = mixedTrainingWeek();
  current = {
    ...week,
    days: week.days.map((day) => ({
      ...day,
      tasks: { completed: 0, open: 0 },
      nutrition: null,
      whoop: { connection: "disconnected", signal: null },
      cardio: { connection: "disconnected", activities: [] },
      lifting: { connection: "disconnected", workouts: [] },
    })),
  };
  show();
  expect(await screen.findByTestId("today-row")).toHaveTextContent(
    "Nothing here yet today"
  );
});

it("keeps Today's place while it loads, and says when it failed", async () => {
  let fail = () => {};
  current = () =>
    new Promise((resolve) => {
      fail = () => resolve(new Response("no", { status: 500 }));
    });
  show("2026-11-30");
  await screen.findByTestId("streak-and-goals");
  expect(besideStreak()).toHaveAttribute("data-slot", "skeleton");

  fail();
  await screen.findByText("Couldn't load today.");
  const alert = besideStreak() as HTMLElement;
  expect(alert).toHaveTextContent("Couldn't load today.");

  current = mixedTrainingWeek();
  fireEvent.click(within(alert).getByRole("button", { name: "Try again" }));
  const today = await screen.findByTestId("today-row");
  expect(besideStreak()).toBe(today);
});
