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
import { toast } from "sonner";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { ProgressLog } from "@/components/fitness/ProgressLog";
import { AddFoodDialog } from "@/components/nutrition/AddFoodDialog";
import { FluidLine } from "@/components/nutrition/FluidLine";
import { WeightForm } from "@/components/nutrition/FoodDayActions";
import type { FluidDay } from "@/components/nutrition/types";
import { OutboxSender } from "@/components/outbox/OutboxSender";
import {
  taskApi,
  useTaskMutation,
  useToggleTask,
} from "@/components/tasks/api";
import { AddTaskDialog } from "@/components/tasks/AddTaskDialog";
import { QuickAdd } from "@/components/tasks/QuickAdd";
import { ReschedulePicker } from "@/components/tasks/ReschedulePicker";
import { RecipeLogBox } from "@/components/recipes/RecipeLogBox";
import type { RecipeView } from "@/lib/recipes/types";
import type { TaskItem } from "@/lib/tasks/types";

vi.mock("@/lib/fitness/use-fitness-preferences", () => ({
  useFreshFitnessPreferences: () => ({ data: { fitnessWeightUnit: "kg" } }),
}));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<object>()),
  useMatch: () => undefined,
  useNavigate: () => () => {},
  Link: () => null,
}));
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
        tasks: [],
        completion: null,
        entry: { id: "e1" },
        items: [],
        pagination: { page: 1, totalPages: 1, totalCount: 0, hasMore: false },
        foods: [],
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
  vi.clearAllMocks();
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

it.each([
  ["changed", "95"],
  ["cleared", ""],
])(
  "logs the weight of the tap when the field is %s after it",
  async (_, next) => {
    const sent = await tapThenReturn(
      // The unit was changed on another device meanwhile.
      (day) => (
        <WeightForm
          date={day}
          unit={day === DAY ? "kg" : "lbs"}
          weighInKg={null}
        />
      ),
      () => {
        const field = screen.getByLabelText("Weight in kg");
        fireEvent.change(field, { target: { value: "80" } });
        fireEvent.click(screen.getByRole("button", { name: "Log weight" }));
        fireEvent.change(field, { target: { value: next } });
      }
    );
    expect(sent.body).toMatchObject({
      recordedAt: DAY,
      measurements: [{ value: 80, unit: "kg" }],
    });
    await waitFor(() => expect(toast.success).toHaveBeenCalled());
    expect(screen.getByLabelText("Weight in lbs")).toHaveValue(next);
  }
);

it("moves only the tasks that were overdue at the tap", async () => {
  const overdue = (id: string) => ({ id, due: null }) as TaskItem;
  const sent = await tapThenReturn(
    (day) => (
      <ReschedulePicker
        // After midnight yesterday's unfinished task is overdue as well.
        tasks={
          day === DAY ? [overdue("old")] : [overdue("old"), overdue("new")]
        }
        today={day}
      />
    ),
    () => {
      fireEvent.click(screen.getByRole("button", { name: "Reschedule" }));
      const field = screen.getByRole("textbox", { name: "Type a date" });
      fireEvent.change(field, { target: { value: "tomorrow" } });
      fireEvent.submit(field.closest("form")!);
    }
  );
  expect(sent).toEqual({
    url: "/api/tasks/reschedule",
    body: { taskIds: ["old"], date: NEXT_DAY, today: DAY },
  });
});

it("sends any task save as it was at the tap", async () => {
  function Archive({ isArchived }: { isArchived: boolean }) {
    const archive = useTaskMutation(() =>
      taskApi.duplicateTask(isArchived ? "restored" : "archived")
    );
    return (
      <button onClick={() => archive.mutate()} type="button">
        Archive
      </button>
    );
  }
  const sent = await tapThenReturn(
    // Another window archived it meanwhile.
    (day) => <Archive isArchived={day !== DAY} />,
    () => fireEvent.click(screen.getByRole("button", { name: "Archive" }))
  );
  expect(sent.url).toBe("/api/tasks/archived/duplicate");
});

it("logs food to the hour of the tap", async () => {
  const sent = await tapThenReturn(
    () => <AddFoodDialog date={DAY} hour={8} onOpenChange={() => {}} open />,
    () => {
      fireEvent.click(screen.getByRole("button", { name: "Quick add" }));
      fireEvent.change(screen.getByLabelText("Calories"), {
        target: { value: "200" },
      });
      fireEvent.click(screen.getByRole("button", { name: "Log quick add" }));
      fireEvent.click(
        screen.getByRole("button", { name: /Change the day or hour/ })
      );
      fireEvent.change(screen.getByLabelText("Hour"), {
        target: { value: "13" },
      });
    }
  );
  expect(sent.body).toMatchObject({ localDate: DAY, loggedHour: 8 });
});

it("logs the servings of a recipe at the tap", async () => {
  const recipe = {
    id: "dal",
    name: "Dal",
    servings: 4,
    cookedWeightG: null,
    totals: {
      caloriesKcal: 800,
      proteinG: 40,
      carbsG: 100,
      fatG: 20,
      fiberG: 9,
    },
  } as unknown as RecipeView;
  const sent = await tapThenReturn(
    () => <RecipeLogBox recipe={recipe} />,
    () => {
      fireEvent.click(screen.getByRole("button", { name: "Log meal" }));
      fireEvent.change(screen.getByLabelText("Amount"), {
        target: { value: "3" },
      });
    }
  );
  expect(sent.body).toMatchObject({ localDate: DAY, amount: 1 });
});

it("saves the measurement of the tap, and keeps a later one", async () => {
  const sent = await tapThenReturn(
    () => <ProgressLog />,
    () => {
      fireEvent.click(screen.getByRole("button", { name: "Weight" }));
      const field = screen.getByLabelText("Weight value");
      fireEvent.change(field, { target: { value: "80" } });
      fireEvent.click(screen.getByRole("button", { name: "Save progress" }));
      fireEvent.change(field, { target: { value: "95" } });
    }
  );
  expect(sent.body).toMatchObject({
    recordedAt: DAY,
    measurements: [{ value: 80 }],
  });
  await waitFor(() => expect(toast.success).toHaveBeenCalled());
  expect(screen.getByLabelText("Weight value")).toHaveValue("95");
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

it("closes Add task for the text that was saved, also when it changed since", async () => {
  onlineManager.setOnline(true);
  let answer = () => {};
  vi.mocked(fetch).mockImplementation(async (input, init) => {
    if (init?.method !== "POST") {
      return Response.json({ labels: [] });
    }
    posts.push({ url: String(input), body: JSON.parse(String(init.body)) });
    await new Promise<void>((resolve) => {
      answer = resolve;
    });
    return Response.json({ task: {} });
  });
  const onOpenChange = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AddTaskDialog
        onOpenChange={onOpenChange}
        open
        projects={[]}
        today={DAY}
      />
    </QueryClientProvider>
  );
  const add = screen.getByRole("button", { name: "Add task" });
  typeTask("Buy milk");
  fireEvent.click(add);
  await waitFor(() => expect(posts).toHaveLength(1));
  typeTask("Buy milk and eggs");
  // A second press while it saves adds nothing.
  fireEvent.click(add);
  expect(onOpenChange).not.toHaveBeenCalled();
  answer();
  await waitFor(() => expect(onOpenChange).toHaveBeenCalledWith(false));
  expect(toast.success).toHaveBeenCalledWith("Task added to Inbox");
  expect(posts.map(({ body }) => body.content)).toEqual(["Buy milk"]);
});
