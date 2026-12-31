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
  within,
} from "@testing-library/react";
import type { ReactElement } from "react";
import { toast } from "sonner";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { AddFoodDialog } from "@/components/nutrition/AddFoodDialog";
import { FluidLine } from "@/components/nutrition/FluidLine";
import type { FluidDay } from "@/components/nutrition/types";
import { AddTaskDialog } from "@/components/tasks/AddTaskDialog";
import { QuickAdd } from "@/components/tasks/QuickAdd";
import { OUTBOX_PREFIX } from "@/lib/outbox/outbox";
import { OutboxSender } from "./OutboxSender";
import { projectFixtures } from "./outbox-fixture";
import { RefusedRows, WaitingRows } from "./WaitingRows";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { success: vi.fn(), error: vi.fn() }),
}));
const signedIn = vi.fn(async (): Promise<{ id: string } | null> => ({
  id: "sam",
}));
vi.mock("@/lib/auth/queries", () => ({
  authQueryOptions: () => ({ queryKey: ["user"], queryFn: () => signedIn() }),
}));

const DAY = "2026-12-24";
let online: boolean;
let refusal: string | null;
let posts: Array<{ url: string; body: Record<string, unknown> }>;

function setOnline(next: boolean) {
  online = next;
  onlineManager.setOnline(next);
  window.dispatchEvent(new Event(next ? "online" : "offline"));
}

beforeEach(() => {
  localStorage.clear();
  posts = [];
  refusal = null;
  vi.spyOn(navigator, "onLine", "get").mockImplementation(() => online);
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 24, 16, 40));
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (!online) {
        throw new TypeError("Failed to fetch");
      }
      if (init?.method === "POST") {
        const body = JSON.parse(String(init.body));
        posts.push({ url, body });
        if (refusal) {
          return Response.json({ error: refusal }, { status: 400 });
        }
        return Response.json({
          water: { id: "w1" },
          task: {},
          entries: [{ id: "e1", localDate: DAY }],
        });
      }
      return Response.json({ items: [], foods: [], tasks: [], labels: [] });
    })
  );
  setOnline(true);
});

afterEach(() => {
  cleanup();
  setOnline(true);
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

function show(page: ReactElement) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <OutboxSender userId="sam" />
      <RefusedRows />
      {page}
    </QueryClientProvider>
  );
}

const waiting = () => screen.findByRole("list", { name: "Waiting to be sent" });
const stored = () =>
  Object.keys(localStorage).filter((key) => key.startsWith(OUTBOX_PREFIX));

/** Comes back online and expects one request, and nothing left behind. */
async function comeBack() {
  act(() => setOnline(true));
  await waitFor(() => expect(posts).toHaveLength(1));
  await waitFor(() =>
    expect(
      screen.queryByRole("list", { name: "Waiting to be sent" })
    ).toBeNull()
  );
  expect(stored()).toEqual([]);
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

it("shows water that waits, and sends it with the time of the tap", async () => {
  show(<FluidLine date={DAY} fluid={fluid} />);
  act(() => setOnline(false));
  fireEvent.click(screen.getByRole("button", { name: "Log 250 ml of water" }));
  expect(await waiting()).toHaveTextContent("250 ml of waterWaiting · 4:40 PM");
  expect(toast.success).not.toHaveBeenCalled();
  vi.setSystemTime(new Date(2026, 11, 24, 18, 5));
  const { url, body } = await comeBack();
  expect(url).toBe("/api/nutrition/water");
  expect(body).toMatchObject({
    localDate: DAY,
    loggedHour: 16,
    loggedMinute: 40,
    volumeMl: 250,
    clientRequestId: expect.any(String),
  });
});

it("removes water that waits", async () => {
  show(<FluidLine date={DAY} fluid={fluid} />);
  act(() => setOnline(false));
  fireEvent.click(screen.getByRole("button", { name: "Log 250 ml of water" }));
  fireEvent.click(
    within(await waiting()).getByRole("button", {
      name: "Remove 250 ml of water",
    })
  );
  expect(stored()).toEqual([]);
  act(() => setOnline(true));
  await act(async () => {});
  expect(posts).toEqual([]);
});

it("keeps food with an id of its own, and closes the dialog", async () => {
  const onOpenChange = vi.fn();
  show(
    <>
      <AddFoodDialog date={DAY} hour={16} onOpenChange={onOpenChange} open />
      <div data-testid="day">
        <WaitingRows day={DAY} kind="food" />
        <WaitingRows day="2026-12-23" kind="food" />
      </div>
    </>
  );
  fireEvent.click(screen.getByRole("button", { name: "Quick add" }));
  fireEvent.change(screen.getByLabelText("Label, optional"), {
    target: { value: "Banana" },
  });
  fireEvent.change(screen.getByLabelText("Calories"), {
    target: { value: "105" },
  });
  act(() => setOnline(false));
  fireEvent.click(screen.getByRole("button", { name: "Log quick add" }));
  await waitFor(() => expect(onOpenChange).toHaveBeenCalledWith(false));
  // Only on the day it was logged on.
  await waitFor(() =>
    expect(screen.getByTestId("day")).toHaveTextContent(
      /^BananaWaiting · 4 PM$/
    )
  );
  act(() => setOnline(true));
  await waitFor(() => expect(posts).toHaveLength(1));
  expect(posts[0]).toMatchObject({
    url: "/api/nutrition/entries/batch",
    body: {
      localDate: DAY,
      loggedHour: 16,
      entries: [
        {
          id: expect.stringMatching(/^[0-9a-f-]{36}$/),
          kind: "quick_add",
          name: "Banana",
          caloriesKcal: 105,
        },
      ],
    },
  });
});

function typeTask(value: string) {
  fireEvent.change(screen.getByRole("combobox", { name: "Task name" }), {
    target: { value, selectionStart: value.length },
  });
  fireEvent.click(screen.getByRole("button", { name: "Add task" }));
}

it("shows a task that waits, with the box ready for the next one", async () => {
  show(
    <>
      <QuickAdd defaultOpen projects={projectFixtures} today={DAY} />
      <WaitingRows kind="task" />
    </>
  );
  act(() => setOnline(false));
  typeTask("Buy paper tomorrow");
  expect(await waiting()).toHaveTextContent("Buy paperWaiting · Inbox");
  expect(screen.getByRole("combobox", { name: "Task name" })).toHaveValue("");
  const { url, body } = await comeBack();
  expect(url).toBe("/api/tasks");
  expect(body).toMatchObject({
    content: "Buy paper",
    due: { date: "2026-12-25" },
    clientRequestId: expect.any(String),
  });
});

it("does not say that a task was added while it waits", async () => {
  const onOpenChange = vi.fn();
  show(
    <AddTaskDialog
      onOpenChange={onOpenChange}
      open
      projects={projectFixtures}
      today={DAY}
    />
  );
  act(() => setOnline(false));
  typeTask("Buy paper");
  await waitFor(() => expect(onOpenChange).toHaveBeenCalledWith(false));
  expect(toast.success).not.toHaveBeenCalled();
  expect(toast).toHaveBeenCalledWith(
    expect.stringMatching(/^Kept on this device/)
  );
});

it("tells why a task was turned down later, and lets go of it", async () => {
  show(
    <>
      <QuickAdd defaultOpen projects={projectFixtures} today={DAY} />
      <WaitingRows kind="task" />
    </>
  );
  act(() => setOnline(false));
  typeTask("Buy paper");
  await waiting();
  refusal = "That project doesn't exist anymore.";
  act(() => setOnline(true));
  const refused = await screen.findByRole("list", { name: "Not saved" });
  expect(refused).toHaveTextContent(
    "Buy paperNot saved: That project doesn't exist anymore."
  );
  expect(toast.error).toHaveBeenCalledWith(
    "“Buy paper” was not saved: That project doesn't exist anymore."
  );
  fireEvent.click(
    within(refused).getByRole("button", { name: "Remove Buy paper" })
  );
  expect(stored()).toEqual([]);
});

it("shows what another window added", async () => {
  show(<WaitingRows kind="task" />);
  act(() => setOnline(false));
  const key = `${OUTBOX_PREFIX}sam.x`;
  localStorage.setItem(
    key,
    JSON.stringify({
      id: "x",
      userId: "sam",
      order: 1,
      addedAt: Date.now(),
      kind: "task",
      url: "/api/tasks",
      body: {},
      title: "From the other window",
      waiting: true,
      maybeSent: false,
      serverErrors: 0,
    })
  );
  act(() => {
    window.dispatchEvent(new StorageEvent("storage", { key }));
  });
  expect(await waiting()).toHaveTextContent("From the other window");
});
