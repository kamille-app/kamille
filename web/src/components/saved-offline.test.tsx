import {
  onlineManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import type { ReactElement } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { FluidLine } from "@/components/nutrition/FluidLine";
import { WeightForm } from "@/components/nutrition/FoodDayActions";
import type { FluidDay } from "@/components/nutrition/types";
import { OutboxSender } from "@/components/outbox/OutboxSender";
import { useToggleTask } from "@/components/tasks/api";
import { QuickAdd } from "@/components/tasks/QuickAdd";
import type { TaskItem } from "@/lib/tasks/types";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { success: vi.fn(), error: vi.fn() }),
}));

vi.mock("@/lib/auth/queries", () => ({
  authQueryOptions: () => ({
    queryKey: ["user"],
    queryFn: async () => ({ id: "sam" }),
  }),
}));

/**
 * Without a connection a save waits, in the page or in the outbox, and goes
 * when the connection is back. It must still say when the person tapped, also
 * when the day is over by then.
 */
const DAY = "2026-12-24";
const NEXT_DAY = "2026-12-25";
let posts: Array<{ url: string; body: Record<string, unknown> }>;

beforeEach(() => {
  posts = [];
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 24, 23, 50));
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      if (init?.method === "POST") {
        posts.push({ url: String(input), body: JSON.parse(String(init.body)) });
      }
      return Response.json({
        water: { id: "w1" },
        task: {},
        completion: null,
        labels: [],
      });
    })
  );
  localStorage.clear();
  vi.spyOn(navigator, "onLine", "get").mockImplementation(() =>
    onlineManager.isOnline()
  );
  onlineManager.setOnline(false);
});

afterEach(() => {
  cleanup();
  onlineManager.setOnline(true);
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** Taps offline, then comes back after midnight with the page on the new day. */
async function tapThenReturn(
  page: (day: string) => ReactElement,
  tap: () => void
) {
  const client = new QueryClient();
  const at = (day: string) => (
    <QueryClientProvider client={client}>
      <OutboxSender userId="sam" />
      {page(day)}
    </QueryClientProvider>
  );
  const { rerender } = render(at(DAY));
  tap();
  await act(async () => {});
  expect(posts).toEqual([]);
  vi.setSystemTime(new Date(2026, 11, 25, 8, 15));
  rerender(at(NEXT_DAY));
  act(() => {
    onlineManager.setOnline(true);
    window.dispatchEvent(new Event("online"));
  });
  await waitFor(() => expect(posts).toHaveLength(1));
  return posts[0]!;
}

const fluid: FluidDay = {
  unit: "ml",
  goalMl: 2500,
  waterMl: 0,
  drinksMl: 0,
  totalMl: 0,
  water: [],
};

it("logs water at the time of the tap", async () => {
  const sent = await tapThenReturn(
    (day) => <FluidLine date={day} fluid={fluid} />,
    () =>
      fireEvent.click(
        screen.getByRole("button", { name: "Log 250 ml of water" })
      )
  );
  expect(sent.body).toMatchObject({
    localDate: DAY,
    loggedHour: 23,
    loggedMinute: 50,
    volumeMl: 250,
  });
});

it("logs a weight on the day that was shown", async () => {
  const sent = await tapThenReturn(
    (day) => <WeightForm date={day} unit="kg" weighInKg={null} />,
    () => {
      fireEvent.change(screen.getByLabelText("Weight in kg"), {
        target: { value: "80" },
      });
      fireEvent.click(screen.getByRole("button", { name: "Log weight" }));
    }
  );
  expect(sent.body).toMatchObject({ recordedAt: DAY });
});

it("completes the task as it was at the tap", async () => {
  const task = { id: "plumber", version: 3, checked: false } as TaskItem;
  function Circle({ today }: { today: string }) {
    // A newer version, as when another device completed it meanwhile.
    const version = today === DAY ? 3 : 4;
    const toggle = useToggleTask({ ...task, version }, today);
    return (
      <button onClick={() => toggle.mutate()} type="button">
        Complete
      </button>
    );
  }
  const sent = await tapThenReturn(
    (day) => <Circle today={day} />,
    () => fireEvent.click(screen.getByRole("button", { name: "Complete" }))
  );
  expect(sent).toEqual({
    url: "/api/tasks/plumber/close",
    body: { today: DAY, now: "23:50", expectedVersion: 3 },
  });
});

function typeTask(value: string) {
  fireEvent.change(screen.getByRole("combobox", { name: "Task name" }), {
    target: { value, selectionStart: value.length },
  });
}

it("counts a new task's tomorrow from the day it was typed", async () => {
  const sent = await tapThenReturn(
    (day) => <QuickAdd defaultOpen projects={[]} today={day} />,
    () => {
      typeTask("Buy milk tomorrow");
      fireEvent.click(screen.getByRole("button", { name: "Add task" }));
    }
  );
  expect(sent.body).toMatchObject({
    content: "Buy milk",
    due: { date: NEXT_DAY },
  });
});

it("sends the task that was added, and keeps what was typed after it", async () => {
  const sent = await tapThenReturn(
    (day) => <QuickAdd defaultOpen projects={[]} today={day} />,
    () => {
      typeTask("Buy milk");
      fireEvent.click(screen.getByRole("button", { name: "Add task" }));
      typeTask("Call the bank");
    }
  );
  expect(sent.body).toMatchObject({ content: "Buy milk" });
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Add task" })).toBeEnabled()
  );
  expect(screen.getByRole("combobox", { name: "Task name" })).toHaveValue(
    "Call the bank"
  );
});
