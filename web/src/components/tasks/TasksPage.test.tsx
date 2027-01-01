import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TaskView } from "@/components/tasks/api";
import { useLocalToday } from "@/hooks/use-local-today";
import type {
  TaskFilter,
  TaskItem,
  TaskLabel,
  TaskProject,
  TaskSection,
} from "@/lib/tasks/types";
import {
  calendarAccounts,
  calendarAnswer,
  calendarEvent,
} from "@/test/calendar-fixture";
import { TasksPage } from "./TasksPage";

vi.mock("@/lib/auth/use-auth", () => ({ useAuth: () => ({ user: null }) }));

const TODAY = "2026-12-13";
const INBOX = "00000000-0000-4000-8000-000000000001";
const LAUNCH = "00000000-0000-4000-8000-000000000002";
const BACKEND = "00000000-0000-4000-8000-000000000003";
const IMPORTANT = "00000000-0000-4000-8000-000000000010";
const WORK = "00000000-0000-4000-8000-000000000011";
const DEEP = "00000000-0000-4000-8000-000000000012";
const ERRANDS = "00000000-0000-4000-8000-000000000013";
const P1_FILTER = "00000000-0000-4000-8000-000000000020";

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function project(overrides: Partial<TaskProject>): TaskProject {
  return {
    id: INBOX,
    parentProjectId: null,
    name: "Inbox",
    description: "",
    color: "charcoal",
    viewStyle: "list",
    childOrder: 0,
    defaultOrder: 0,
    isInbox: true,
    isFavorite: false,
    isCollapsed: false,
    isArchived: false,
    openTaskCount: 0,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-01T00:00:00.000Z",
    version: 1,
    ...overrides,
  };
}

function task(overrides: Partial<TaskItem>): TaskItem {
  return {
    id: "t",
    projectId: INBOX,
    sectionId: null,
    parentTaskId: null,
    content: "Task",
    description: "",
    priority: 1,
    labels: [],
    due: null,
    deadline: null,
    duration: null,
    childOrder: 1,
    dayOrder: -1,
    isCollapsed: false,
    isUncompletable: false,
    checked: false,
    completedAt: null,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-01T00:00:00.000Z",
    version: 3,
    subtasks: { total: 0, done: 0 },
    commentCount: 0,
    ...overrides,
  };
}

function due(date: string, time: string | null = null): TaskItem["due"] {
  return {
    date,
    time,
    timezone: null,
    string: date,
    isRecurring: false,
    lang: "en",
  };
}

const projects = [
  project({ openTaskCount: 2 }),
  project({
    id: LAUNCH,
    name: "Kamille launch",
    color: "blue",
    isInbox: false,
    childOrder: 1,
    openTaskCount: 3,
  }),
];

const sections: TaskSection[] = [
  {
    id: BACKEND,
    projectId: LAUNCH,
    name: "Backend",
    description: "",
    sectionOrder: 1,
    isCollapsed: false,
    isArchived: false,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-01T00:00:00.000Z",
    version: 1,
  },
];

const todayTasks = [
  task({
    id: "overdue",
    content: "Renew car registration",
    due: due("2026-12-10"),
    priority: 3,
  }),
  task({
    id: "plumber",
    content: "Call the plumber",
    due: due(TODAY, "09:30"),
    priority: 4,
    projectId: LAUNCH,
  }),
];

const launchTasks = [
  task({
    id: "design",
    content: "Write task sync design",
    projectId: LAUNCH,
    sectionId: BACKEND,
    subtasks: { total: 1, done: 0 },
  }),
  task({
    id: "fields",
    content: "List Todoist fields",
    projectId: LAUNCH,
    sectionId: BACKEND,
    parentTaskId: "design",
  }),
  task({
    id: "date",
    content: "Pick a launch date",
    projectId: LAUNCH,
  }),
  task({
    id: "venue",
    content: "Book the venue",
    projectId: LAUNCH,
    childOrder: 2,
  }),
];

const upcomingTasks = [
  ...todayTasks,
  task({
    id: "dentist",
    content: "Dentist checkup",
    due: due("2026-12-15"),
  }),
  task({
    id: "rent",
    content: "Pay January rent",
    due: due("2027-01-01"),
  }),
];

const p1Filter: TaskFilter = {
  id: P1_FILTER,
  name: "Urgent",
  query: "p1, #Inbox",
  color: "red" as const,
  itemOrder: 1,
  isFavorite: false,
  version: 1,
};

let calls: { url: string; method: string; body: unknown }[] = [];
let nextProjectPatch: Promise<Response> | null = null;
let labelRows: TaskLabel[] = [];
let filterRows: TaskFilter[] = [p1Filter];
let viewOptionRows: Record<string, unknown>[] = [];
/** The saved Display choices answer 503. */
let viewOptionsDown = false;
/** Why the filter view is empty. */
let filterRefusal: { error: string; accountLimit?: boolean } | null = null;
let calendarStatus: string | null = null;
let calendarResponse: () => Response = () => json(calendarAnswer([]));

beforeEach(() => {
  viewOptionsDown = false;
  filterRefusal = null;
  calendarStatus = null;
  calendarResponse = () => json(calendarAnswer([]));
  calls = [];
  nextProjectPatch = null;
  labelRows = [];
  filterRows = [p1Filter];
  viewOptionRows = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      calls.push({
        url,
        method,
        body: init?.body ? JSON.parse(String(init.body)) : undefined,
      });
      if (url === "/api/tasks/changes") {
        return json({ revision: 0 });
      }
      if (url === "/api/integrations/accounts") {
        return json(calendarAccounts(calendarStatus));
      }
      if (url.startsWith("/api/calendar/events?")) {
        return calendarResponse();
      }
      if (url === "/api/tasks/projects") {
        return json({ projects });
      }
      if (url === "/api/tasks/sections") {
        return json({ sections });
      }
      if (url === "/api/tasks/view-options") {
        if (method === "PUT") {
          const body = JSON.parse(String(init?.body));
          return json({ viewOptions: { ...body, version: 2 } });
        }
        return viewOptionsDown
          ? json({ error: "Kamille is down" }, 503)
          : json({ viewOptions: viewOptionRows });
      }
      if (url === "/api/tasks/labels") {
        return json({ labels: labelRows });
      }
      if (url === "/api/tasks/filters") {
        if (method === "POST") {
          const body = JSON.parse(String(init?.body));
          return json({ filter: { ...p1Filter, ...body, id: P1_FILTER } }, 201);
        }
        return json({ filters: filterRows });
      }
      if (url.startsWith(`/api/tasks/filters/${P1_FILTER}/tasks?`)) {
        if (filterRefusal) {
          return json({ filter: p1Filter, groups: [], ...filterRefusal });
        }
        return json({
          filter: p1Filter,
          error: null,
          groups: [
            { title: "p1", tasks: [todayTasks[1]] },
            { title: "#Inbox", tasks: [] },
          ],
        });
      }
      if (url.startsWith("/api/tasks?")) {
        const params = new URL(url, "http://test").searchParams;
        if (params.get("completed") === "true") {
          return json({ tasks: [] });
        }
        if (params.get("view") === "today") {
          return json({ tasks: todayTasks });
        }
        if (params.get("view") === "project") {
          return json({ tasks: launchTasks });
        }
        if (params.get("view") === "upcoming") {
          return json({ tasks: upcomingTasks });
        }
        return json({ tasks: [] });
      }
      if (method === "POST" && url === "/api/tasks/bulk") {
        const body = JSON.parse(String(init?.body));
        return json({
          done: body.taskIds.length,
          skipped: 0,
          subtasksKept: 0,
          failed: 0,
          completionIds: [],
        });
      }
      if (method === "POST" && url === "/api/tasks/reorder") {
        return json({ tasks: [] });
      }
      if (method === "POST" && url === "/api/tasks/reschedule") {
        return json({ tasks: [task({ id: "overdue" })], skipped: 0 });
      }
      if (method === "POST" && url.endsWith("/duplicate")) {
        return json({ task: task({ id: "copy" }) }, 201);
      }
      if (method === "POST" && url.endsWith("/close")) {
        return json({ task: task({ checked: true }), completion: null });
      }
      if (url.startsWith("/api/tasks/completions?")) {
        return json({ completions: [] });
      }
      if (method === "PATCH" && url.startsWith("/api/tasks/projects/")) {
        if (nextProjectPatch) {
          const pending = nextProjectPatch;
          nextProjectPatch = null;
          return pending;
        }
        const body = init?.body ? JSON.parse(String(init.body)) : {};
        const id = url.slice("/api/tasks/projects/".length);
        const current = projects.find((item) => item.id === id);
        const version =
          (typeof body.expectedVersion === "number"
            ? body.expectedVersion
            : 1) + 1;
        return json({
          project: {
            ...(current ?? project({})),
            id,
            isCollapsed: body.isCollapsed,
            ...(body.viewStyle ? { viewStyle: body.viewStyle } : {}),
            version,
          },
        });
      }
      if (method === "PATCH" && url.startsWith("/api/tasks/")) {
        return json({ task: task({}) });
      }
      if (method === "POST" && url === "/api/tasks") {
        return json({ task: task({}) }, 201);
      }
      return json({ error: "unexpected" }, 500);
    })
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function renderPage(
  view: TaskView,
  onNavigate: (next: TaskView) => void = () => undefined
) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <TasksPage onNavigate={onNavigate} today={TODAY} view={view} />
    </QueryClientProvider>
  );
}

const nested = [
  project({
    id: IMPORTANT,
    name: "Important",
    color: "red",
    isInbox: false,
    childOrder: 2,
    openTaskCount: 4,
  }),
  project({
    id: WORK,
    name: "Work",
    color: "blue",
    isInbox: false,
    parentProjectId: IMPORTANT,
    childOrder: 1,
    openTaskCount: 2,
  }),
  project({
    id: DEEP,
    name: "Deep",
    color: "grape",
    isInbox: false,
    parentProjectId: WORK,
    childOrder: 1,
    openTaskCount: 1,
  }),
  project({
    id: ERRANDS,
    name: "Errands",
    color: "olive_green",
    isInbox: false,
    childOrder: 3,
    openTaskCount: 3,
  }),
];

function withNested(run: () => Promise<void>) {
  projects.push(...nested);
  return run().finally(() => {
    projects.splice(projects.length - nested.length, nested.length);
  });
}

describe("TasksPage", () => {
  it("shows overdue and today's tasks with their project", async () => {
    renderPage({ kind: "today" });
    expect(await screen.findByText("Renew car registration")).toBeTruthy();
    expect(screen.getByText("Overdue")).toBeTruthy();
    expect(screen.getByText("Today 9:30 AM")).toBeTruthy();
    const nav = screen.getByRole("navigation", { name: "Task views" });
    expect(within(nav).getByText("Kamille launch")).toBeTruthy();
    // The plumber task is in the launch project, so its row names it.
    expect(screen.getAllByText("Kamille launch").length).toBeGreaterThan(1);
  });

  it("colors due dates the way Todoist does", async () => {
    renderPage({ kind: "today" });
    const overdue = await screen.findByText("Dec 10");
    expect(overdue.closest("[data-tone]")?.getAttribute("data-tone")).toBe(
      "overdue"
    );
    expect(overdue.closest("[data-tone]")?.className).toContain(
      "text-destructive"
    );
  });

  it("lists starred projects, labels and filters under Favorites", async () => {
    labelRows = [
      {
        id: "l1",
        name: "errands",
        color: "green",
        itemOrder: 1,
        isFavorite: true,
        version: 1,
      },
      {
        id: "l2",
        name: "someday",
        color: "charcoal",
        itemOrder: 2,
        isFavorite: false,
        version: 1,
      },
    ];
    filterRows = [{ ...p1Filter, isFavorite: true }];
    const errands = nested[3] as TaskProject;
    const starred = { ...errands, isFavorite: true };
    projects.push(starred);
    try {
      const onNavigate = vi.fn();
      renderPage({ kind: "today" }, onNavigate);
      const favorites = await screen.findByRole("group", { name: "Favorites" });
      await within(favorites).findByText("Errands");
      await within(favorites).findByText("errands");
      await within(favorites).findByText("Urgent");
      expect(within(favorites).queryByText("Kamille launch")).toBeNull();
      expect(within(favorites).queryByText("someday")).toBeNull();
      // Its open task count shows beside it, as in Projects.
      expect(within(favorites).getByText("3")).toBeTruthy();

      fireEvent.click(within(favorites).getByText("Errands"));
      expect(onNavigate).toHaveBeenLastCalledWith({
        kind: "project",
        projectId: ERRANDS,
      });
      fireEvent.click(within(favorites).getByText("errands"));
      expect(onNavigate).toHaveBeenLastCalledWith({
        kind: "label",
        label: "errands",
      });

      // Below md the chip row shows a favorite once, up front.
      const nav = screen.getByRole("navigation", { name: "Task views" });
      const rows = within(nav).getAllByText("Urgent");
      expect(rows).toHaveLength(2);
      expect(rows[1]?.closest("button")?.className).toContain("max-md:hidden");
      expect(rows[0]?.closest("button")?.className).not.toContain(
        "max-md:hidden"
      );
    } finally {
      projects.splice(projects.indexOf(starred), 1);
    }
  });

  it("leaves Favorites out when nothing is starred", async () => {
    renderPage({ kind: "today" });
    const nav = await screen.findByRole("navigation", { name: "Task views" });
    await within(nav).findByText("Urgent");
    expect(screen.queryByRole("group", { name: "Favorites" })).toBeNull();
  });

  it("offers views, projects and a new-project chip in one nav row", async () => {
    renderPage({ kind: "today" });
    const nav = await screen.findByRole("navigation", { name: "Task views" });
    await within(nav).findByText("Kamille launch");
    // Two "New project" buttons: the sidebar's + (md and up) and the chip
    // at the end of the phone row. Both open the same dialog.
    const buttons = within(nav).getAllByRole("button", { name: "New project" });
    expect(buttons).toHaveLength(2);
    expect(buttons[1]?.className).toContain("md:hidden");
    fireEvent.click(buttons[1] as HTMLElement);
    expect(await screen.findByRole("dialog")).toBeTruthy();
  });

  it("reschedules every overdue task from the Overdue header", async () => {
    renderPage({ kind: "today" });
    await screen.findByText("Renew car registration");
    // Only the Overdue group has the button.
    const buttons = screen.getAllByRole("button", { name: "Reschedule" });
    expect(buttons).toHaveLength(1);
    fireEvent.click(buttons[0] as HTMLElement);
    const picker = await screen.findByRole("dialog", {
      name: "Reschedule 1 task",
    });
    expect(within(picker).getByText("Next weekend")).toBeTruthy();
    expect(within(picker).getByText("No date")).toBeTruthy();
    fireEvent.click(within(picker).getByText("Tomorrow"));
    await waitFor(() =>
      expect(calls.some((call) => call.url === "/api/tasks/reschedule")).toBe(
        true
      )
    );
    const move = calls.find((call) => call.url === "/api/tasks/reschedule");
    expect(move?.method).toBe("POST");
    expect(move?.body).toEqual({
      taskIds: ["overdue"],
      date: "2026-12-14",
      today: TODAY,
    });
  });

  it("reschedules overdue tasks to a typed date", async () => {
    renderPage({ kind: "today" });
    await screen.findByText("Renew car registration");
    fireEvent.click(screen.getByRole("button", { name: "Reschedule" }));
    const input = await screen.findByRole("textbox", { name: "Type a date" });
    fireEvent.change(input, { target: { value: "dec 20" } });
    expect(await screen.findByText("Sun, Dec 20")).toBeTruthy();
    fireEvent.submit(input.closest("form") as HTMLFormElement);
    await waitFor(() =>
      expect(
        calls.find((call) => call.url === "/api/tasks/reschedule")?.body
      ).toEqual({ taskIds: ["overdue"], date: "2026-12-20", today: TODAY })
    );
  });

  it("completes a task with the version it was loaded at", async () => {
    renderPage({ kind: "today" });
    await screen.findByText("Call the plumber");
    fireEvent.click(
      screen.getAllByRole("button", { name: "Complete task" })[1]
    );
    await waitFor(() =>
      expect(calls.some((call) => call.url.endsWith("/close"))).toBe(true)
    );
    const close = calls.find((call) => call.url.endsWith("/close"));
    expect(close?.method).toBe("POST");
    expect(close?.url).toBe("/api/tasks/plumber/close");
    expect(close?.body).toEqual({
      today: TODAY,
      now: expect.stringMatching(/^\d{2}:\d{2}$/),
      expectedVersion: 3,
    });
  });

  it("previews the tick and fills the circle the moment it's clicked", async () => {
    renderPage({ kind: "today" });
    await screen.findByText("Call the plumber");
    const tick = screen.getAllByRole("button", { name: "Complete task" })[1];
    // The hover preview: a tick that's there but hidden until hover or focus.
    expect(tick.querySelector("svg")?.getAttribute("class")).toContain(
      "group-hover/tick:opacity-100"
    );
    expect(tick.hasAttribute("data-completing")).toBe(false);
    fireEvent.click(tick);
    expect(tick.hasAttribute("data-completing")).toBe(true);
    // The list here still shows the task after the save (as a repeating
    // task would), so the circle empties again once the save settles.
    await waitFor(() =>
      expect(
        screen
          .getAllByRole("button", { name: "Complete task" })[1]
          .hasAttribute("data-completing")
      ).toBe(false)
    );
  });

  it("marks repeating tasks", async () => {
    const original = todayTasks[0];
    todayTasks[0] = {
      ...original,
      due: {
        date: TODAY,
        time: null,
        timezone: null,
        string: "every day",
        isRecurring: true,
        lang: "en",
      },
    };
    try {
      renderPage({ kind: "today" });
      expect(await screen.findAllByLabelText("Repeats")).toHaveLength(1);
    } finally {
      todayTasks[0] = original;
    }
  });

  it("groups a project's tasks by section and nests subtasks", async () => {
    renderPage({ kind: "project", projectId: LAUNCH });
    expect(await screen.findByText("Write task sync design")).toBeTruthy();
    expect(screen.getByText("Backend")).toBeTruthy();
    expect(screen.getByText("List Todoist fields")).toBeTruthy();
    expect(screen.getByText("0/1")).toBeTruthy();
    expect(
      screen.getByRole("heading", { level: 1, name: "Kamille launch" })
    ).toBeTruthy();
  });

  it("shows the server's subtask count when the subtasks aren't in Today", async () => {
    const original = todayTasks[1];
    todayTasks[1] = {
      ...original,
      content: "Books",
      due: {
        ...(due(TODAY) as NonNullable<TaskItem["due"]>),
        string: "every day",
        isRecurring: true,
      },
      subtasks: { total: 5, done: 0 },
    };
    try {
      renderPage({ kind: "today" });
      const row = await screen.findByRole("button", { name: /^Books/ });
      const count = within(row).getByTestId("subtask-count");
      expect(count.textContent).toContain("0/5");
      expect(within(count).getByText("0 of 5 subtasks done")).toBeTruthy();
      // The count leads the details line, before the date.
      const details = count.parentElement as HTMLElement;
      expect(details.firstElementChild).toBe(count);
      expect(details.textContent).toMatch(/^0\/5.*Today/);
      // Its subtasks aren't in the list, so there's nothing to expand.
      expect(
        screen.queryByRole("button", { name: "Hide subtasks" })
      ).toBeNull();
      // A task without subtasks shows no count.
      expect(screen.getAllByTestId("subtask-count")).toHaveLength(1);
    } finally {
      todayTasks[1] = original;
    }
  });

  it("counts done subtasks the list leaves out, once per row", async () => {
    const original = launchTasks[0];
    launchTasks[0] = { ...original, subtasks: { total: 4, done: 2 } };
    try {
      renderPage({ kind: "project", projectId: LAUNCH });
      const row = await screen.findByRole("button", {
        name: /^Write task sync design/,
      });
      expect(within(row).getByTestId("subtask-count").textContent).toContain(
        "2/4"
      );
      expect(within(row).getByText("2 of 4 subtasks done")).toBeTruthy();
      expect(screen.getAllByTestId("subtask-count")).toHaveLength(1);
      // Its open subtask is in the list, so the arrow stays.
      expect(
        screen.getByRole("button", { name: "Hide subtasks" })
      ).toBeTruthy();
    } finally {
      launchTasks[0] = original;
    }
  });

  it("says subtask for one", async () => {
    const original = todayTasks[0];
    todayTasks[0] = { ...original, subtasks: { total: 1, done: 1 } };
    try {
      renderPage({ kind: "today" });
      expect(await screen.findByText("1 of 1 subtask done")).toBeTruthy();
    } finally {
      todayTasks[0] = original;
    }
  });

  it("refetches lists cached for other views after a write", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const page = (view: TaskView) => (
      <QueryClientProvider client={client}>
        <TasksPage onNavigate={() => undefined} today={TODAY} view={view} />
      </QueryClientProvider>
    );
    const { rerender } = render(page({ kind: "today" }));
    await screen.findByText("Call the plumber");
    rerender(page({ kind: "project", projectId: LAUNCH }));
    await screen.findByText("Pick a launch date");
    const todayFetches = () =>
      calls.filter(
        (call) =>
          call.method === "GET" && call.url.startsWith("/api/tasks?view=today")
      ).length;
    const before = todayFetches();
    // Ticking a subtask changes its parent's count, and the parent may be
    // in Today's cached list.
    const row = screen.getByRole("button", { name: /^List Todoist fields/ });
    const complete = within(row.parentElement as HTMLElement).getByRole(
      "button",
      { name: "Complete task" }
    );
    fireEvent.click(complete);
    await waitFor(() => expect(todayFetches()).toBeGreaterThan(before));
  });

  it("adds a task to the project being viewed", async () => {
    renderPage({ kind: "project", projectId: LAUNCH });
    await screen.findByText("Pick a launch date");
    // Add task sits at the top of the sidebar, as in Todoist, and opens the
    // box in a modal rather than above the list.
    expect(screen.getAllByRole("button", { name: "Add task" })).toHaveLength(1);
    expect(screen.queryByRole("form", { name: "Add task" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Add task" }));
    const dialog = await screen.findByRole("dialog", { name: "Add task" });
    const form = within(dialog).getByRole("form", { name: "Add task" });
    fireEvent.change(within(form).getByLabelText("Task name"), {
      target: { value: "Draft the changelog" },
    });
    fireEvent.click(within(form).getByRole("button", { name: "Add task" }));
    await waitFor(() =>
      expect(
        calls.some(
          (call) => call.method === "POST" && call.url === "/api/tasks"
        )
      ).toBe(true)
    );
    const post = calls.find(
      (call) => call.method === "POST" && call.url === "/api/tasks"
    );
    expect(post?.body).toMatchObject({
      content: "Draft the changelog",
      projectId: LAUNCH,
      priority: 1,
    });
    // Saved: the modal closes, as Todoist's quick add does.
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Add task" })).toBeNull()
    );
  });

  it("starts a task added from Today due today", async () => {
    renderPage({ kind: "today" });
    await screen.findByRole("button", { name: "Add task" });
    fireEvent.keyDown(document.body, { key: "q" });
    const dialog = await screen.findByRole("dialog", { name: "Add task" });
    expect(
      within(dialog).getByRole("button", { name: "Due date: Today" })
    ).toBeTruthy();
    fireEvent.change(within(dialog).getByLabelText("Task name"), {
      target: { value: "Water the plants" },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "Add task" }));
    await waitFor(() =>
      expect(
        calls.some(
          (call) => call.method === "POST" && call.url === "/api/tasks"
        )
      ).toBe(true)
    );
    const post = calls.find(
      (call) => call.method === "POST" && call.url === "/api/tasks"
    );
    expect(post?.body).toMatchObject({
      content: "Water the plants",
      due: { date: TODAY },
    });
  });

  describe("inline Add task", () => {
    const posted = async () => {
      await waitFor(() =>
        expect(
          calls.some(
            (call) => call.method === "POST" && call.url === "/api/tasks"
          )
        ).toBe(true)
      );
      return calls.find(
        (call) => call.method === "POST" && call.url === "/api/tasks"
      )?.body;
    };
    const addFrom = async (row: HTMLElement, name: string) => {
      fireEvent.click(row);
      const form = await screen.findByRole("form", { name: "Add task" });
      // In place, not in the modal.
      expect(screen.queryByRole("dialog", { name: "Add task" })).toBeNull();
      const input = within(form).getByLabelText("Task name");
      expect(document.activeElement).toBe(input);
      fireEvent.change(input, { target: { value: name } });
      fireEvent.click(within(form).getByRole("button", { name: "Add task" }));
      return form;
    };

    it("adds a task due on the Upcoming day it's under", async () => {
      renderPage({ kind: "upcoming" });
      await screen.findByText("Call the plumber");
      const tomorrow = document.querySelector<HTMLElement>(
        '[data-day="2026-12-14"]'
      );
      expect(tomorrow).not.toBeNull();
      const form = await addFrom(
        within(tomorrow as HTMLElement).getByRole("button", {
          name: /^Add task to Dec 14/,
        }),
        "Book a haircut"
      );
      expect(
        within(form).getByRole("button", { name: "Due date: Tomorrow" })
      ).toBeTruthy();
      expect(await posted()).toMatchObject({
        content: "Book a haircut",
        due: { date: "2026-12-14" },
      });
      // It stays open for the next task, like Todoist's.
      expect(screen.getByRole("form", { name: "Add task" })).toBeTruthy();
    });

    it("adds to a Today group's project, due today", async () => {
      viewOptionRows = [
        {
          viewKey: "today",
          groupedBy: "project",
          sortedBy: null,
          sortOrder: null,
          showCompleted: false,
          priority: null,
          label: null,
          version: 1,
        },
      ];
      renderPage({ kind: "today" });
      const launchRow = await screen.findByRole("button", {
        name: "Add task to Kamille launch",
      });
      // Overdue keeps its reschedule button and gets no add row.
      expect(
        screen.queryByRole("button", { name: "Add task to Overdue" })
      ).toBeNull();
      await addFrom(launchRow, "Ship the beta");
      expect(await posted()).toMatchObject({
        content: "Ship the beta",
        projectId: LAUNCH,
        due: { date: TODAY },
      });
    });

    it("adds at a Today group's priority", async () => {
      viewOptionRows = [
        {
          viewKey: "today",
          groupedBy: "priority",
          sortedBy: null,
          sortOrder: null,
          showCompleted: false,
          priority: null,
          label: null,
          version: 1,
        },
      ];
      renderPage({ kind: "today" });
      await addFrom(
        await screen.findByRole("button", { name: "Add task to Priority 1" }),
        "Fix the leak"
      );
      expect(await posted()).toMatchObject({
        content: "Fix the leak",
        priority: 4,
        due: { date: TODAY },
      });
    });

    it("adds to a project's section, one box at a time, and closes with Escape", async () => {
      renderPage({ kind: "project", projectId: LAUNCH });
      await screen.findByText("Pick a launch date");
      fireEvent.click(
        screen.getByRole("button", { name: "Add task to Kamille launch" })
      );
      await screen.findByRole("form", { name: "Add task" });
      const form = await addFrom(
        screen.getByRole("button", { name: "Add task to Backend" }),
        "Add the sync worker"
      );
      expect(await posted()).toMatchObject({
        content: "Add the sync worker",
        projectId: LAUNCH,
        sectionId: BACKEND,
      });
      // Opening the section's box closed the one under the loose tasks.
      expect(screen.getAllByRole("form", { name: "Add task" })).toHaveLength(1);
      expect(
        screen.getByRole("button", { name: "Add task to Kamille launch" })
      ).toBeTruthy();
      fireEvent.keyDown(within(form).getByLabelText("Task name"), {
        key: "Escape",
      });
      await waitFor(() =>
        expect(screen.queryByRole("form", { name: "Add task" })).toBeNull()
      );
      expect(
        screen.getByRole("button", { name: "Add task to Backend" })
      ).toBeTruthy();
    });
  });

  it("titles the page with the view's name", async () => {
    renderPage({ kind: "upcoming" });
    expect(
      await screen.findByRole("heading", { level: 1, name: "Upcoming" })
    ).toBeTruthy();
    const nav = screen.getByRole("navigation", { name: "Task views" });
    // Add task comes first in the sidebar.
    expect(within(nav).getAllByRole("button")[0]).toHaveTextContent("Add task");
  });

  it("puts a project's menu beside its name and Display at the row's end", async () => {
    renderPage({ kind: "project", projectId: LAUNCH });
    const menu = await screen.findByRole("button", { name: "Project actions" });
    const heading = screen.getByRole("heading", { level: 1 });
    // The menu follows the name but isn't part of the heading.
    expect(heading).not.toContainElement(menu);
    expect(menu.closest("[data-slot=page-header-title-aside]")).toBeTruthy();
    const display = screen.getByRole("button", { name: /^Display/ });
    expect(display.closest("[data-slot=page-header-actions]")).toBeTruthy();
    expect(display.closest("[data-slot=page-header-row]")).toBe(
      heading.closest("[data-slot=page-header-row]")
    );
  });

  it("heads Today with its date and a task count, as in Todoist", async () => {
    renderPage({ kind: "today" });
    const heading = await screen.findByRole("heading", {
      level: 1,
      name: "Today",
    });
    // The calendar icon shows the day of the month, hidden from readers.
    const icon = heading.querySelector("svg");
    expect(icon?.getAttribute("aria-hidden")).toBe("true");
    expect(icon?.textContent).toBe("13");
    expect(await screen.findByText(/^\d+ tasks?$/)).toBeTruthy();
    expect(screen.queryByText(/open tasks?$/)).toBeNull();
  });

  it("counts tasks under the title in Today only", async () => {
    renderPage({ kind: "upcoming" });
    expect(await screen.findByText("Renew car registration")).toBeTruthy();
    expect(screen.queryByText(/^\d+ (open )?tasks?$/)).toBeNull();
  });

  it("keeps Display on the title row, with a menu to select tasks in Today", async () => {
    renderPage({ kind: "today" });
    await screen.findByRole("heading", { level: 1, name: "Today" });
    const aside = document.querySelector(
      "[data-slot=page-header-title-aside]"
    ) as HTMLElement;
    expect(
      within(aside).getByRole("button", { name: "View actions" })
    ).toBeTruthy();
    const display = await screen.findByRole("button", { name: /^Display/ });
    expect(display.closest("[data-slot=page-header-row]")).toBeTruthy();
  });

  it("shows GitHub as a place in the sidebar", async () => {
    const onSelect = vi.fn();
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const { rerender } = render(
      <QueryClientProvider client={client}>
        <TasksPage
          github={{ selected: false, onSelect, panel: <p>GitHub panel</p> }}
          onNavigate={() => undefined}
          today={TODAY}
          view={{ kind: "today" }}
        />
      </QueryClientProvider>
    );
    fireEvent.click(await screen.findByRole("button", { name: "GitHub" }));
    expect(onSelect).toHaveBeenCalledTimes(1);
    rerender(
      <QueryClientProvider client={client}>
        <TasksPage
          github={{ selected: true, onSelect, panel: <p>GitHub panel</p> }}
          onNavigate={() => undefined}
          today={TODAY}
          view={{ kind: "today" }}
        />
      </QueryClientProvider>
    );
    expect(
      screen.getByRole("heading", { level: 1, name: "GitHub" })
    ).toBeTruthy();
    expect(screen.getByText("GitHub panel")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Display" })).toBeNull();
    // With no list on the page, Add task opens a box in a dialog.
    fireEvent.click(screen.getByRole("button", { name: "Add task" }));
    const dialog = await screen.findByRole("dialog", { name: "Add task" });
    expect(within(dialog).getByLabelText("Task name")).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Add task" })).toBeNull()
    );
  });

  it("shows a chevron only on a project that has sub-projects", async () => {
    await withNested(async () => {
      renderPage({ kind: "today" });
      expect(
        await screen.findByRole("button", { name: "Collapse Important" })
      ).toBeTruthy();
      expect(
        screen.getByRole("button", { name: "Collapse Work" })
      ).toBeTruthy();
      expect(
        screen.queryByRole("button", { name: "Collapse Errands" })
      ).toBeNull();
      expect(
        screen.queryByRole("button", { name: "Expand Errands" })
      ).toBeNull();
      const errands = screen.getByRole("button", { name: /Errands/ });
      expect(
        errands.parentElement?.querySelector("[aria-hidden='true']")
      ).toBeTruthy();
    });
  });

  it("hides and shows descendants at two levels without opening the project", async () => {
    await withNested(async () => {
      const onNavigate = vi.fn();
      renderPage({ kind: "today" }, onNavigate);
      await screen.findByRole("button", { name: "Collapse Important" });
      const nav = screen.getByRole("navigation", { name: "Task views" });
      expect(within(nav).getByText("Deep")).toBeTruthy();
      expect(within(nav).getByText("Work")).toBeTruthy();

      fireEvent.click(
        within(nav).getByRole("button", { name: "Collapse Important" })
      );
      await waitFor(() => expect(within(nav).queryByText("Work")).toBeNull());
      expect(within(nav).queryByText("Deep")).toBeNull();
      expect(within(nav).getByText("Errands")).toBeTruthy();
      expect(onNavigate).not.toHaveBeenCalled();

      const collapse = calls.find(
        (call) =>
          call.method === "PATCH" &&
          call.url === `/api/tasks/projects/${IMPORTANT}`
      );
      expect(collapse?.body).toEqual({
        isCollapsed: true,
        expectedVersion: 1,
      });

      fireEvent.click(
        within(nav).getByRole("button", { name: "Expand Important" })
      );
      await waitFor(() => expect(within(nav).getByText("Work")).toBeTruthy());
      expect(within(nav).getByText("Deep")).toBeTruthy();

      fireEvent.click(
        within(nav).getByRole("button", { name: "Collapse Work" })
      );
      await waitFor(() => expect(within(nav).queryByText("Deep")).toBeNull());
      expect(within(nav).getByText("Work")).toBeTruthy();

      fireEvent.click(
        within(nav).getByRole("button", { name: "Collapse Important" })
      );
      await waitFor(() => expect(within(nav).queryByText("Work")).toBeNull());
      fireEvent.click(
        within(nav).getByRole("button", { name: "Expand Important" })
      );
      await waitFor(() => expect(within(nav).getByText("Work")).toBeTruthy());
      expect(within(nav).queryByText("Deep")).toBeNull();
      expect(
        within(nav)
          .getByRole("button", { name: "Expand Work" })
          .getAttribute("aria-expanded")
      ).toBe("false");
      expect(onNavigate).not.toHaveBeenCalled();
    });
  });

  it("puts the row back when the collapse request fails", async () => {
    await withNested(async () => {
      let release: (response: Response) => void = () => undefined;
      nextProjectPatch = new Promise((resolve) => {
        release = resolve;
      });
      renderPage({ kind: "today" });
      await screen.findByRole("button", { name: "Collapse Important" });
      const nav = screen.getByRole("navigation", { name: "Task views" });
      expect(within(nav).getByText("Work")).toBeTruthy();
      fireEvent.click(
        within(nav).getByRole("button", { name: "Collapse Important" })
      );
      await waitFor(() => expect(within(nav).queryByText("Work")).toBeNull());
      release(json({ error: "Could not save" }, 500));
      await waitFor(() => expect(within(nav).getByText("Work")).toBeTruthy());
      expect(within(nav).getByText("Deep")).toBeTruthy();
      expect(
        within(nav).getByRole("button", { name: "Collapse Important" })
      ).toBeTruthy();
    });
  });

  it("drags a task into a new place with the keyboard", async () => {
    // jsdom lays nothing out: give each row a 40px slot by its place.
    const rect = vi
      .spyOn(Element.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: Element) {
        const index =
          this.tagName === "LI" && this.parentElement
            ? [...this.parentElement.children].indexOf(this)
            : 0;
        const top = index * 40;
        return {
          x: 0,
          y: top,
          top,
          left: 0,
          right: 600,
          bottom: top + 40,
          width: 600,
          height: 40,
          toJSON: () => ({}),
        } as DOMRect;
      });
    const original = launchTasks[2];
    launchTasks[2] = { ...original, subtasks: { total: 3, done: 1 } };
    try {
      renderPage({ kind: "project", projectId: LAUNCH });
      const handle = await screen.findByRole("button", {
        name: "Move Pick a launch date",
      });
      // Each list of siblings gets its own grips; a lone task has none.
      expect(
        screen.queryByRole("button", { name: "Move Write task sync design" })
      ).toBeNull();
      handle.focus();
      fireEvent.keyDown(handle, { code: "Space", key: " " });
      // What a screen reader hears tells that the next key can be pressed.
      await screen.findByText("Pick a launch date moved to position 1 of 2.");
      // The floating card carries the same count as the row.
      const floating = (await screen.findAllByTestId("subtask-count")).filter(
        (count) => count.closest("li") === null
      );
      expect(floating).toHaveLength(1);
      expect(floating[0].textContent).toContain("1/3");
      expect(
        within(floating[0]).getByText("1 of 3 subtasks done")
      ).toBeTruthy();
      fireEvent.keyDown(handle, { code: "ArrowDown", key: "ArrowDown" });
      await screen.findByText("Pick a launch date moved to position 2 of 2.");
      fireEvent.keyDown(handle, { code: "Space", key: " " });
      await waitFor(() =>
        expect(
          calls.find(
            (call) =>
              call.method === "POST" && call.url === "/api/tasks/reorder"
          )?.body
        ).toEqual({ taskIds: ["venue", "date"] })
      );
      // The order patched into the cache keeps the count.
      const moved = screen.getByRole("button", {
        name: /^Pick a launch date/,
      });
      expect(within(moved).getByText("1 of 3 subtasks done")).toBeTruthy();
    } finally {
      launchTasks[2] = original;
      rect.mockRestore();
    }
  });

  describe("Display menu", () => {
    const saved = (viewKey: string, extra: Record<string, unknown>) => ({
      viewKey,
      groupedBy: null,
      sortedBy: null,
      sortOrder: null,
      showCompleted: false,
      priority: null,
      label: null,
      version: 1,
      ...extra,
    });

    it("groups a project by priority in place of sections, without dragging", async () => {
      viewOptionRows = [saved(`project:${LAUNCH}`, { groupedBy: "priority" })];
      renderPage({ kind: "project", projectId: LAUNCH });
      expect(
        await screen.findByRole("heading", { name: /^Priority 4/ })
      ).toBeTruthy();
      expect(screen.queryByText("Backend")).toBeNull();
      expect(screen.getByText("List Todoist fields")).toBeTruthy();
      expect(screen.queryByRole("button", { name: /^Move / })).toBeNull();
      expect(
        screen.getByRole("button", { name: /^Display\s*1$/ })
      ).toBeTruthy();
    });

    it("sorts a project by name", async () => {
      viewOptionRows = [
        saved(`project:${LAUNCH}`, { sortedBy: "alphabetically" }),
      ];
      renderPage({ kind: "project", projectId: LAUNCH });
      await screen.findByText("Book the venue");
      const order = screen
        .getAllByText(/^(Book the venue|Pick a launch date)$/)
        .map((node) => node.textContent);
      expect(order).toEqual(["Book the venue", "Pick a launch date"]);
    });

    it("shows only the chosen priority and says when nothing matches", async () => {
      viewOptionRows = [saved("today", { priority: 3 })];
      renderPage({ kind: "today" });
      expect(await screen.findByText("Renew car registration")).toBeTruthy();
      expect(screen.queryByText("Call the plumber")).toBeNull();
      expect(
        screen.getByText("No open tasks match the display filters.")
      ).toBeTruthy();
    });

    it("does not write over saved choices it could not read", async () => {
      const said = vi.spyOn(toast, "error");
      viewOptionsDown = true;
      viewOptionRows = [saved(`project:${LAUNCH}`, { groupedBy: "priority" })];
      renderPage({ kind: "project", projectId: LAUNCH });
      await screen.findByText("Book the venue");
      fireEvent.click(screen.getByRole("button", { name: /^Display/ }));
      const completed = await screen.findByRole("switch", {
        name: /completed/i,
      });
      fireEvent.click(completed);
      await waitFor(() => expect(said).toHaveBeenCalled());
      expect(calls.some((call) => call.method === "PUT")).toBe(false);
      expect(completed.getAttribute("aria-checked")).toBe("false");

      // Read again meanwhile: the saved choice is there and stays.
      viewOptionsDown = false;
      fireEvent.click(completed);
      await screen.findByRole("button", { name: /^Display\s*1$/ });
      fireEvent.click(screen.getByRole("switch", { name: /completed/i }));
      await waitFor(() =>
        expect(calls.find((call) => call.method === "PUT")?.body).toMatchObject(
          {
            groupedBy: "priority",
            showCompleted: true,
          }
        )
      );
      said.mockRestore();
    });

    it("resets every choice for the view", async () => {
      viewOptionRows = [saved("today", { groupedBy: "project", priority: 4 })];
      renderPage({ kind: "today" });
      fireEvent.click(
        await screen.findByRole("button", { name: /^Display\s*2$/ })
      );
      fireEvent.click(await screen.findByRole("button", { name: "Reset all" }));
      await waitFor(() =>
        expect(
          calls.find(
            (call) =>
              call.method === "PUT" && call.url === "/api/tasks/view-options"
          )?.body
        ).toEqual({
          viewKey: "today",
          groupedBy: null,
          sortedBy: null,
          sortOrder: null,
          showCompleted: false,
          priority: null,
          label: null,
        })
      );
      expect(
        await screen.findByRole("button", { name: /^Display$/ })
      ).toBeTruthy();
    });
  });

  describe("Board layout", () => {
    function asBoard(run: () => Promise<void>) {
      const original = projects[1];
      projects[1] = { ...original, viewStyle: "board" };
      return run().finally(() => {
        projects[1] = original;
      });
    }

    it("shows a project's sections as columns of cards", () =>
      asBoard(async () => {
        renderPage({ kind: "project", projectId: LAUNCH });
        const backend = await screen.findByRole("region", { name: "Backend" });
        const loose = screen.getByRole("region", { name: "No section" });
        expect(within(loose).getByText("Pick a launch date")).toBeTruthy();
        expect(within(loose).getByText("Book the venue")).toBeTruthy();
        expect(
          within(backend).getByText("Write task sync design")
        ).toBeTruthy();
        // A subtask is counted on its parent's card, not a card of its own.
        expect(within(backend).queryByText("List Todoist fields")).toBeNull();
        expect(within(backend).getByText("0 of 1 subtask done")).toBeTruthy();
        // Each column ends with Add task, and the board with Add section.
        expect(
          within(backend).getByRole("button", { name: "Add task to Backend" })
        ).toBeTruthy();
        expect(
          screen.getByRole("button", { name: "Add section" })
        ).toBeTruthy();
        // The section keeps its own menu at the head of its column.
        expect(
          within(backend).getByRole("button", { name: "Section actions" })
        ).toBeTruthy();
      }));

    it("switches a project to the board from Display and saves it", async () => {
      renderPage({ kind: "project", projectId: LAUNCH });
      await screen.findByText("Pick a launch date");
      expect(screen.queryByTestId("task-board")).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: /^Display/ }));
      const list = await screen.findByRole("button", { name: "List" });
      expect(list.getAttribute("aria-pressed")).toBe("true");
      fireEvent.click(screen.getByRole("button", { name: "Board" }));
      expect(await screen.findByTestId("task-board")).toBeTruthy();
      await waitFor(() =>
        expect(
          calls.find(
            (call) =>
              call.method === "PATCH" &&
              call.url === `/api/tasks/projects/${LAUNCH}`
          )?.body
        ).toEqual({ viewStyle: "board", expectedVersion: 1 })
      );
      // The layout isn't a display choice, so the button counts nothing.
      expect(screen.getByRole("button", { name: /^Display$/ })).toBeTruthy();
    });

    it("puts the list back when saving the layout fails", async () => {
      nextProjectPatch = Promise.resolve(json({ error: "Nope" }, 500));
      renderPage({ kind: "project", projectId: LAUNCH });
      await screen.findByText("Pick a launch date");
      fireEvent.click(screen.getByRole("button", { name: /^Display/ }));
      fireEvent.click(await screen.findByRole("button", { name: "Board" }));
      await waitFor(() =>
        expect(
          screen
            .getByRole("button", { name: "List" })
            .getAttribute("aria-pressed")
        ).toBe("true")
      );
      expect(screen.queryByTestId("task-board")).toBeNull();
    });

    it("offers no layout outside a project or the Inbox", async () => {
      renderPage({ kind: "today" });
      await screen.findByText("Call the plumber");
      fireEvent.click(screen.getByRole("button", { name: /^Display/ }));
      await screen.findByText("Sorting");
      expect(screen.queryByText("Layout")).toBeNull();
      expect(screen.queryByRole("button", { name: "Board" })).toBeNull();
    });

    it("drags a card into another section with the keyboard", () =>
      asBoard(async () => {
        // jsdom lays nothing out: columns sit 300px apart, cards 60px apart.
        const rect = vi
          .spyOn(Element.prototype, "getBoundingClientRect")
          .mockImplementation(function (this: Element) {
            const column = this.closest("[data-board-column]");
            const board = column?.parentElement;
            const left =
              column && board ? [...board.children].indexOf(column) * 300 : 0;
            const li = this.closest("li");
            const index = li?.parentElement
              ? [...li.parentElement.children].indexOf(li)
              : 0;
            const top = li ? 40 + index * 60 : 0;
            const height = li ? 60 : 400;
            return {
              x: left,
              y: top,
              top,
              left,
              right: left + 280,
              bottom: top + height,
              width: 280,
              height,
              toJSON: () => ({}),
            } as DOMRect;
          });
        try {
          renderPage({ kind: "project", projectId: LAUNCH });
          const backend = await screen.findByRole("region", {
            name: "Backend",
          });
          const card = screen.getByRole("group", {
            name: "Pick a launch date",
          });
          card.focus();
          fireEvent.keyDown(card, { code: "Space", key: " " });
          // What a screen reader hears tells that the next key can be pressed.
          await screen.findByText("Pick a launch date is over No section.");
          fireEvent.keyDown(card, { code: "ArrowRight", key: "ArrowRight" });
          await screen.findByText("Pick a launch date is over Backend.");
          // The card now sits in the Backend column, as a new element.
          const moved = within(backend).getByRole("group", {
            name: "Pick a launch date",
          });
          fireEvent.keyDown(moved, { code: "Space", key: " " });
          await waitFor(() =>
            expect(
              calls.find(
                (call) =>
                  call.method === "PATCH" && call.url === "/api/tasks/date"
              )?.body
            ).toEqual({ sectionId: BACKEND, expectedVersion: 3 })
          );
          await waitFor(() =>
            expect(
              calls.some(
                (call) =>
                  call.method === "POST" && call.url === "/api/tasks/reorder"
              )
            ).toBe(true)
          );
          const order = calls.find(
            (call) =>
              call.method === "POST" && call.url === "/api/tasks/reorder"
          )?.body as { taskIds: string[] };
          expect([...order.taskIds].sort()).toEqual(["date", "design"]);
        } finally {
          rect.mockRestore();
        }
      }));

    it("shows groups as columns without dragging when grouped", () =>
      asBoard(async () => {
        viewOptionRows = [
          {
            viewKey: `project:${LAUNCH}`,
            groupedBy: "priority",
            sortedBy: null,
            sortOrder: null,
            showCompleted: false,
            priority: null,
            label: null,
            version: 1,
          },
        ];
        renderPage({ kind: "project", projectId: LAUNCH });
        expect(
          await screen.findByRole("region", { name: "Priority 4" })
        ).toBeTruthy();
        expect(screen.queryByRole("region", { name: "Backend" })).toBeNull();
        expect(
          document.querySelector("[aria-roledescription='sortable']")
        ).toBeNull();
      }));
  });

  it("doesn't offer dragging in Today", async () => {
    renderPage({ kind: "today" });
    await screen.findByText("Call the plumber");
    expect(screen.queryByRole("button", { name: /^Move / })).toBeNull();
  });

  it("lists saved filters and shows a filter's groups", async () => {
    const onNavigate = vi.fn();
    renderPage({ kind: "today" }, onNavigate);
    const nav = await screen.findByRole("navigation", { name: "Task views" });
    fireEvent.click(await within(nav).findByText("Urgent"));
    expect(onNavigate).toHaveBeenCalledWith({
      kind: "filter",
      filterId: P1_FILTER,
    });
    cleanup();

    renderPage({ kind: "filter", filterId: P1_FILTER });
    expect(await screen.findByText("Call the plumber")).toBeTruthy();
    expect(screen.getByRole("heading", { name: /^p1/ })).toBeTruthy();
    expect(screen.getByRole("heading", { name: /^#Inbox/ })).toBeTruthy();
    expect(
      screen
        .getByRole("button", { name: "Filter actions" })
        .closest("[data-slot=page-header-title-aside]")
    ).toBeTruthy();
    expect(screen.getByText("No open tasks match.")).toBeTruthy();
    expect(
      calls.some((call) =>
        call.url.startsWith(
          `/api/tasks/filters/${P1_FILTER}/tasks?today=${TODAY}`
        )
      )
    ).toBe(true);
  });

  it("offers to edit a filter only when that can help", async () => {
    filterRefusal = { error: "It has too many lists." };
    renderPage({ kind: "filter", filterId: P1_FILTER });
    await screen.findByText(
      "Kamille can't run this filter's query yet. It has too many lists."
    );
    expect(screen.getByRole("button", { name: "Edit filter" })).toBeTruthy();
    cleanup();

    filterRefusal = { error: "You have too many tasks.", accountLimit: true };
    renderPage({ kind: "filter", filterId: P1_FILTER });
    await screen.findByText("You have too many tasks.");
    expect(screen.queryByRole("button", { name: "Edit filter" })).toBeNull();
  });

  it("checks a new filter's query before saving it", async () => {
    renderPage({ kind: "today" });
    const nav = await screen.findByRole("navigation", { name: "Task views" });
    fireEvent.click(
      within(nav).getAllByRole("button", { name: "New filter" })[0]
    );
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Name"), {
      target: { value: "Soon" },
    });
    const query = within(dialog).getByLabelText("Query");
    fireEvent.change(query, { target: { value: "today | soonish" } });
    expect(
      within(dialog).getByText('Kamille doesn\'t understand "soonish" yet.')
    ).toBeTruthy();
    const create = within(dialog).getByRole("button", { name: "Create" });
    expect((create as HTMLButtonElement).disabled).toBe(true);

    fireEvent.change(query, { target: { value: "today | overdue" } });
    expect((create as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(create);
    await waitFor(() =>
      expect(
        calls.find(
          (call) => call.method === "POST" && call.url === "/api/tasks/filters"
        )?.body
      ).toEqual({ name: "Soon", query: "today | overdue", color: "charcoal" })
    );
  });
  describe("Upcoming", () => {
    it("lists overdue, then every day of this week, then later days with tasks", async () => {
      renderPage({ kind: "upcoming" });
      expect(await screen.findByText("Renew car registration")).toBeTruthy();
      const headings = screen
        .getAllByRole("heading", { level: 2 })
        .map((heading) => heading.textContent);
      expect(headings[0]).toBe("Overdue");
      expect(headings).toContain("Dec 13 · Today · Sunday");
      expect(headings).toContain("Dec 14 · Tomorrow · Monday");
      // An empty day this week still gets its heading.
      expect(headings).toContain("Dec 16 · Wednesday");
      expect(headings).toContain("Jan 1, 2027 · Friday");
      // A later empty day doesn't.
      expect(headings).not.toContain("Dec 28 · Monday");
      expect(
        within(
          screen.getByRole("region", { name: "Dec 15 · Tuesday" })
        ).getByText("Dentist checkup")
      ).toBeTruthy();
    });

    it("marks today in the week strip and can't go back before this week", async () => {
      renderPage({ kind: "upcoming" });
      await screen.findByText("Renew car registration");
      const week = screen.getByRole("group", { name: "Week" });
      const today = within(week).getByRole("button", {
        name: "Dec 13 · Today · Sunday, 1 task",
      });
      expect(today.getAttribute("aria-current")).toBe("date");
      expect(today.getAttribute("aria-pressed")).toBe("true");
      expect(
        (
          screen.getByRole("button", {
            name: "Previous week",
          }) as HTMLButtonElement
        ).disabled
      ).toBe(true);
      expect(
        screen.getByRole("button", { name: /December 2026/ })
      ).toBeTruthy();
    });

    it("steps a week at a time and lists every day of the week reached", async () => {
      renderPage({ kind: "upcoming" });
      await screen.findByText("Renew car registration");
      fireEvent.click(screen.getByRole("button", { name: "Next week" }));
      fireEvent.click(screen.getByRole("button", { name: "Next week" }));
      const week = screen.getByRole("group", { name: "Week" });
      expect(
        within(week)
          .getByRole("button", { name: /^Dec 28 · Monday/ })
          .getAttribute("aria-pressed")
      ).toBe("false");
      expect(
        within(week).getByRole("button", {
          name: /Jan 1, 2027 · Friday, 1 task/,
        })
      ).toBeTruthy();
      expect(
        screen.getByRole("heading", { level: 2, name: "Dec 28 · Monday" })
      ).toBeTruthy();
      expect(
        (
          screen.getByRole("button", {
            name: "Previous week",
          }) as HTMLButtonElement
        ).disabled
      ).toBe(false);

      fireEvent.click(screen.getByRole("button", { name: "Go to today" }));
      expect(
        within(screen.getByRole("group", { name: "Week" }))
          .getByRole("button", { name: /^Dec 13 · Today/ })
          .getAttribute("aria-pressed")
      ).toBe("true");
      // The days already shown stay, so the list doesn't jump.
      expect(
        screen.getByRole("heading", { level: 2, name: "Dec 28 · Monday" })
      ).toBeTruthy();
    });

    it("picks a day in the strip", async () => {
      renderPage({ kind: "upcoming" });
      await screen.findByText("Renew car registration");
      const week = screen.getByRole("group", { name: "Week" });
      const dentist = within(week).getByRole("button", {
        name: "Dec 15 · Tuesday, 1 task",
      });
      fireEvent.click(dentist);
      expect(dentist.getAttribute("aria-pressed")).toBe("true");
    });
  });
});

describe("row actions", () => {
  async function plumberRow() {
    renderPage({ kind: "today" });
    const text = await screen.findByText("Call the plumber");
    return text.closest("[data-task-row]") as HTMLElement;
  }

  it("opens the task's menu on right-click and duplicates it", async () => {
    const row = await plumberRow();
    fireEvent.contextMenu(row, { clientX: 40, clientY: 60 });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Duplicate" }));
    await waitFor(() =>
      expect(
        calls.some(
          (call) =>
            call.method === "POST" &&
            call.url === "/api/tasks/plumber/duplicate"
        )
      ).toBe(true)
    );
    const sent = calls.find((call) => call.url.endsWith("/duplicate"));
    expect(sent?.body).toMatchObject({ clientRequestId: expect.any(String) });
  });

  it("moves the task to tomorrow from the menu, keeping its time", async () => {
    const row = await plumberRow();
    fireEvent.keyDown(
      within(row).getByRole("button", {
        name: "More actions for Call the plumber",
      }),
      { key: "Enter" }
    );
    fireEvent.click(
      await screen.findByRole("menuitem", { name: /^Tomorrow, / })
    );
    await waitFor(() =>
      expect(
        calls.find(
          (call) => call.method === "PATCH" && call.url === "/api/tasks/plumber"
        )?.body
      ).toMatchObject({
        due: { date: "2026-12-14", time: "09:30" },
        expectedVersion: 3,
      })
    );
  });

  it("sets the priority from the menu", async () => {
    const row = await plumberRow();
    fireEvent.contextMenu(row);
    fireEvent.click(
      await screen.findByRole("menuitem", { name: "Priority P3" })
    );
    await waitFor(() =>
      expect(
        calls.find(
          (call) => call.method === "PATCH" && call.url === "/api/tasks/plumber"
        )?.body
      ).toMatchObject({ priority: 2 })
    );
  });

  it("copies a link that opens the task", async () => {
    const writeText = vi.fn(async () => undefined);
    vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
    const row = await plumberRow();
    fireEvent.contextMenu(row);
    fireEvent.click(
      await screen.findByRole("menuitem", { name: "Copy link to task" })
    );
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        `${window.location.origin}/dashboard/productivity?task=plumber`
      )
    );
  });
});

describe("multi-select", () => {
  function rowOf(text: HTMLElement) {
    return text.closest("[data-task-row]") as HTMLElement;
  }
  function openButton(row: HTMLElement) {
    return row.querySelector("[data-task-open]") as HTMLElement;
  }
  function bulkBody() {
    return calls.find(
      (call) => call.method === "POST" && call.url === "/api/tasks/bulk"
    )?.body;
  }
  async function pickTodayTasks() {
    renderPage({ kind: "today" });
    const first = rowOf(await screen.findByText("Renew car registration"));
    const second = rowOf(screen.getByText("Call the plumber"));
    fireEvent.click(openButton(first), { metaKey: true });
    fireEvent.click(openButton(second), { ctrlKey: true });
    return screen.findByRole("toolbar", { name: "Picked tasks" });
  }

  it("picks tasks with Cmd or Ctrl+click and moves them together", async () => {
    const bar = await pickTodayTasks();
    expect(within(bar).getByText("2 selected")).toBeTruthy();
    // A picked task doesn't open.
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.keyDown(within(bar).getByRole("button", { name: "Move to" }), {
      key: "Enter",
    });
    fireEvent.click(
      await screen.findByRole("menuitem", { name: "Kamille launch" })
    );
    await waitFor(() =>
      expect(bulkBody()).toEqual({
        action: "move",
        projectId: LAUNCH,
        sectionId: null,
        taskIds: ["overdue", "plumber"],
      })
    );
    await waitFor(() =>
      expect(screen.queryByRole("toolbar", { name: "Picked tasks" })).toBeNull()
    );
  });

  it("picks a range with Shift+click", async () => {
    renderPage({ kind: "project", projectId: LAUNCH });
    await screen.findByText("Book the venue");
    const rows = [...document.querySelectorAll<HTMLElement>("[data-task-row]")];
    expect(rows.length).toBeGreaterThan(2);
    fireEvent.click(openButton(rows[0]), { metaKey: true });
    fireEvent.click(openButton(rows[rows.length - 1]), { shiftKey: true });
    const bar = await screen.findByRole("toolbar", { name: "Picked tasks" });
    expect(within(bar).getByText(`${rows.length} selected`)).toBeTruthy();
  });

  it("starts picking from the view's menu, as on a phone, and stops with Escape", async () => {
    renderPage({ kind: "today" });
    const row = rowOf(await screen.findByText("Call the plumber"));
    fireEvent.keyDown(screen.getByRole("button", { name: "View actions" }), {
      key: "Enter",
    });
    fireEvent.click(
      await screen.findByRole("menuitem", { name: "Select tasks" })
    );
    const bar = await screen.findByRole("toolbar", { name: "Picked tasks" });
    expect(within(bar).getByText("Pick tasks")).toBeTruthy();
    // While picking, a plain tap picks and the tick can't complete.
    fireEvent.click(openButton(row));
    expect(within(bar).getByText("1 selected")).toBeTruthy();
    expect(
      within(row).getByRole("button", { name: "Unselect Call the plumber" })
    ).toBeTruthy();
    fireEvent.keyDown(document.body, { key: "Escape" });
    await waitFor(() =>
      expect(screen.queryByRole("toolbar", { name: "Picked tasks" })).toBeNull()
    );
  });

  it("starts picking from a task's own menu", async () => {
    renderPage({ kind: "today" });
    const row = rowOf(await screen.findByText("Call the plumber"));
    fireEvent.contextMenu(row);
    fireEvent.click(await screen.findByRole("menuitem", { name: "Select" }));
    const bar = await screen.findByRole("toolbar", { name: "Picked tasks" });
    expect(within(bar).getByText("1 selected")).toBeTruthy();
  });

  it("completes the picks from a right-click on one of them", async () => {
    await pickTodayTasks();
    const row = rowOf(screen.getByText("Call the plumber"));
    fireEvent.contextMenu(row, { clientX: 40, clientY: 60 });
    expect(await screen.findByText("2 tasks selected")).toBeTruthy();
    fireEvent.click(screen.getByRole("menuitem", { name: "Complete" }));
    await waitFor(() =>
      expect(bulkBody()).toMatchObject({
        action: "complete",
        today: TODAY,
        taskIds: ["overdue", "plumber"],
      })
    );
  });

  it("sets a priority from More", async () => {
    const bar = await pickTodayTasks();
    fireEvent.keyDown(within(bar).getByRole("button", { name: "More" }), {
      key: "Enter",
    });
    fireEvent.click(
      await screen.findByRole("menuitem", { name: "Priority P1" })
    );
    await waitFor(() =>
      expect(bulkBody()).toMatchObject({ action: "priority", priority: 4 })
    );
  });

  it("asks before deleting the picks", async () => {
    const bar = await pickTodayTasks();
    fireEvent.click(within(bar).getByRole("button", { name: "Delete" }));
    const dialog = await screen.findByRole("dialog", {
      name: "Delete 2 tasks?",
    });
    expect(within(dialog).getByText("Delete 2 tasks?")).toBeTruthy();
    expect(bulkBody()).toBeUndefined();
    fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(bulkBody()).toMatchObject({ action: "delete" }));
  });
});

describe("keyboard shortcuts", () => {
  it("opens the add-task modal with Q", async () => {
    renderPage({ kind: "inbox" });
    await screen.findByRole("button", { name: "Add task" });
    fireEvent.keyDown(document.body, { key: "q" });
    const dialog = await screen.findByRole("dialog", { name: "Add task" });
    const box = within(dialog).getByRole("combobox", { name: "Task name" });
    await waitFor(() => expect(document.activeElement).toBe(box));
  });

  it("goes to Today with G then T", async () => {
    const onNavigate = vi.fn();
    renderPage({ kind: "inbox" }, onNavigate);
    await screen.findByRole("button", { name: "Add task" });
    fireEvent.keyDown(document.body, { key: "g" });
    fireEvent.keyDown(document.body, { key: "t" });
    expect(onNavigate).toHaveBeenCalledWith({ kind: "today" });
  });

  it("steps to a task with J and completes it with E", async () => {
    renderPage({ kind: "today" });
    await screen.findByText("Call the plumber");
    fireEvent.keyDown(document.body, { key: "j" });
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "j" });
    expect(
      (document.activeElement as HTMLElement).closest("[data-task-row]")
    ).toHaveAttribute("data-task-id", "plumber");
    fireEvent.keyDown(document.activeElement as HTMLElement, { key: "e" });
    await waitFor(() =>
      expect(
        calls.some(
          (call) =>
            call.method === "POST" && call.url === "/api/tasks/plumber/close"
        )
      ).toBe(true)
    );
  });

  describe("which task E completes", () => {
    const row = (id: string) =>
      document.querySelector<HTMLElement>(
        `[data-task-row][data-task-id="${id}"]`
      )!;
    const title = (id: string) =>
      row(id).querySelector<HTMLElement>("[data-task-open]")!;
    const tick = (id: string) =>
      row(id).querySelector<HTMLElement>(".task-tick")!;
    const press = (key: string, repeat = false) =>
      fireEvent.keyDown(document.activeElement ?? document.body, {
        key,
        repeat,
      });
    const closed = () =>
      calls
        .filter(({ method, url }) => method === "POST" && /close$/.test(url))
        .map(({ url }) => url.split("/")[3]);

    let moves = 0;
    let hovered: string | null = null;
    /** jsdom has no :hover. */
    const hover = (id: string) => {
      hovered = id;
      moves += 1;
      fireEvent.pointerMove(row(id), { screenX: moves, screenY: 1 });
    };

    beforeEach(async () => {
      hovered = null;
      const all = document.querySelectorAll.bind(document);
      vi.spyOn(document, "querySelectorAll").mockImplementation(
        (selector: string) =>
          selector === "[data-task-row]:hover"
            ? all(`[data-task-row][data-task-id="${hovered}"]`)
            : all(selector)
      );
      renderPage({ kind: "project", projectId: LAUNCH });
      await screen.findByText("Pick a launch date");
    });
    afterEach(() => vi.mocked(document.querySelectorAll).mockRestore());

    it("is the one under the pointer, not the one after the last completed", async () => {
      hover("date");
      press("e");
      await waitFor(() => expect(closed()).toEqual(["date"]));
      hover("design");
      press("e");
      await waitFor(() => expect(closed()).toEqual(["date", "design"]));
    });

    it.each(["Close", "Escape"])(
      "is the one under the pointer after another was opened and left with %s",
      async (way) => {
        hover("date");
        fireEvent.pointerDown(title("date"));
        title("date").focus();
        fireEvent.click(title("date"), { detail: 1 });
        const dialog = await screen.findByRole("dialog");
        if (way === "Close") {
          const button = within(dialog).getByRole("button", { name: "Close" });
          fireEvent.pointerDown(button);
          fireEvent.click(button, { detail: 1 });
        } else {
          press("Escape");
        }
        await waitFor(() => expect(document.activeElement).toBe(title("date")));
        hover("venue");
        press("e");
        await waitFor(() => expect(closed()).toEqual(["venue"]));
      }
    );

    it("is none when a click left the focus in a row the pointer is not on", async () => {
      fireEvent.pointerDown(title("date"));
      title("date").focus();
      press("e");
      await act(async () => {});
      expect(closed()).toEqual([]);
    });

    it("is the one J moved to, until the pointer moves", async () => {
      hover("design");
      press("j");
      const steppedTo = document.activeElement!.closest("[data-task-row]")!;
      expect(steppedTo).not.toBe(row("design"));
      press("e");
      await waitFor(() =>
        expect(closed()).toEqual([steppedTo.getAttribute("data-task-id")])
      );
    });

    it("is only one while the key is held down", async () => {
      hover("date");
      press("e");
      hover("venue");
      press("e", true);
      press("e", true);
      await waitFor(() => expect(closed()).toEqual(["date"]));
    });

    it("moves on to the next title after Enter on a circle, and ignores a held Enter", async () => {
      tick("date").focus();
      expect(press("Enter")).toBe(true);
      // A keyboard click has detail 0.
      fireEvent.click(tick("date"), { detail: 0 });
      expect(document.activeElement).toBe(title("venue"));
      expect(press("Enter", true)).toBe(false);
      await waitFor(() => expect(closed()).toEqual(["date"]));
    });

    it("does not move on to a subtask, which goes away with its task", () => {
      tick("design").focus();
      fireEvent.click(tick("design"), { detail: 0 });
      expect(document.activeElement?.closest("[data-task-row]")).not.toBe(
        row("fields")
      );
      expect(document.activeElement).toHaveAttribute("data-task-open");
    });
  });

  it("ends a circle's tap area at the subtask arrow beside it", async () => {
    renderPage({ kind: "project", projectId: LAUNCH });
    await screen.findByText("Pick a launch date");
    const tapArea = (id: string) =>
      document
        .querySelector(`[data-task-id="${id}"] .task-tick`)!
        .className.match(/max-md:after:-left-\S+/g);
    expect(tapArea("design")).toEqual(["max-md:after:-left-2.5"]);
    expect(tapArea("date")).toEqual(["max-md:after:-left-[18px]"]);
  });

  it("leaves keys alone while typing", async () => {
    const onNavigate = vi.fn();
    renderPage({ kind: "inbox" }, onNavigate);
    fireEvent.click(await screen.findByRole("button", { name: "Add task" }));
    const box = await screen.findByRole("combobox", { name: "Task name" });
    fireEvent.keyDown(box, { key: "g" });
    fireEvent.keyDown(box, { key: "t" });
    expect(onNavigate).not.toHaveBeenCalled();
  });

  it("asks the command menu to search tasks with /", async () => {
    const opened = vi.fn((event: Event) => event.preventDefault());
    window.addEventListener("kamille:open-command-menu", opened);
    renderPage({ kind: "inbox" });
    await screen.findByRole("button", { name: "Add task" });
    fireEvent.keyDown(document.body, { key: "/" });
    window.removeEventListener("kamille:open-command-menu", opened);
    expect(opened).toHaveBeenCalledTimes(1);
    expect((opened.mock.calls[0][0] as CustomEvent).detail).toEqual({
      tab: "tasks",
    });
  });

  it("lists the shortcuts with ?", async () => {
    renderPage({ kind: "inbox" });
    await screen.findByRole("button", { name: "Add task" });
    fireEvent.keyDown(document.body, { key: "?", shiftKey: true });
    expect(
      await screen.findByRole("dialog", { name: "Keyboard shortcuts" })
    ).toBeTruthy();
  });
});

describe("Labels and Filters sections", () => {
  const someday: TaskLabel = {
    id: "l2",
    name: "someday",
    color: "charcoal",
    itemOrder: 2,
    isFavorite: false,
    version: 1,
  };

  beforeEach(() => {
    window.localStorage.clear();
    labelRows = [someday];
  });

  afterEach(() => {
    window.localStorage.clear();
  });

  function rowFor(name: string) {
    const nav = screen.getByRole("navigation", { name: "Task views" });
    return within(nav).getByText(name).closest("button");
  }

  it("start collapsed and open from their headings", async () => {
    renderPage({ kind: "today" });
    const labels = await screen.findByRole("button", { name: "Labels" });
    const filters = screen.getByRole("button", { name: "Filters" });
    expect(labels.getAttribute("aria-expanded")).toBe("false");
    expect(filters.getAttribute("aria-expanded")).toBe("false");
    await screen.findByText("someday");
    await screen.findByText("Urgent");
    // Folded from md up; the phone chip row still has every chip.
    expect(rowFor("someday")?.className).toContain("md:hidden");
    expect(rowFor("Urgent")?.className).toContain("md:hidden");
    expect(rowFor("someday")?.className).not.toContain("max-md:hidden");

    fireEvent.click(labels);
    expect(labels.getAttribute("aria-expanded")).toBe("true");
    expect(rowFor("someday")?.className).not.toContain("md:hidden");
    expect(rowFor("Urgent")?.className).toContain("md:hidden");
    expect(window.localStorage.getItem("tasks-sidebar-labels-open")).toBe("1");

    fireEvent.click(filters);
    expect(rowFor("Urgent")?.className).not.toContain("md:hidden");

    fireEvent.click(labels);
    expect(rowFor("someday")?.className).toContain("md:hidden");
    expect(window.localStorage.getItem("tasks-sidebar-labels-open")).toBeNull();
  });

  it("remember a section left open", async () => {
    window.localStorage.setItem("tasks-sidebar-filters-open", "1");
    renderPage({ kind: "today" });
    const filters = await screen.findByRole("button", { name: "Filters" });
    await waitFor(() =>
      expect(filters.getAttribute("aria-expanded")).toBe("true")
    );
    expect(
      screen
        .getByRole("button", { name: "Labels" })
        .getAttribute("aria-expanded")
    ).toBe("false");
  });

  it("keep the showing label or filter in view while folded", async () => {
    renderPage({ kind: "label", label: "someday" });
    await screen.findByRole("button", { name: "Labels" });
    await screen.findByText("Urgent");
    const nav = screen.getByRole("navigation", { name: "Task views" });
    const row = within(nav).getAllByText("someday")[0]?.closest("button");
    expect(row?.className).not.toContain("md:hidden");
    expect(rowFor("Urgent")?.className).toContain("md:hidden");
  });

  it("keep New filter working while folded", async () => {
    renderPage({ kind: "today" });
    await screen.findByRole("button", { name: "Filters" });
    const [newFilter] = screen.getAllByRole("button", { name: "New filter" });
    fireEvent.click(newFilter as HTMLElement);
    expect(await screen.findByRole("dialog")).toBeTruthy();
  });
});

function LiveTodayPage({ view }: { view: TaskView }) {
  const today = useLocalToday();
  return <TasksPage onNavigate={() => undefined} today={today} view={view} />;
}

function renderLivePage(view: TaskView) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <LiveTodayPage view={view} />
    </QueryClientProvider>
  );
}

function todayListCalls() {
  return calls.filter(
    (call) =>
      call.method === "GET" && call.url.startsWith("/api/tasks?view=today")
  );
}

describe("TasksPage across midnight", () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    vi.setSystemTime(new Date(2026, 11, 13, 23, 30, 0));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("moves a task due today into Overdue after midnight and asks for the new day", async () => {
    renderLivePage({ kind: "today" });
    await act(async () => {
      await Promise.resolve();
    });
    expect(await screen.findByText("Call the plumber")).toBeTruthy();
    expect(screen.getByText("Today 9:30 AM")).toBeTruthy();
    expect(
      todayListCalls().some((call) => call.url.includes("today=2026-12-13"))
    ).toBe(true);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(30 * 60 * 1000);
    });

    expect(await screen.findByText("Yesterday 9:30 AM")).toBeTruthy();
    const overdue = screen.getByRole("heading", { name: "Overdue" })
      .parentElement?.parentElement;
    expect(
      within(overdue as HTMLElement).getByText("Call the plumber")
    ).toBeTruthy();
    expect(screen.queryByText("Today 9:30 AM")).toBeNull();
    expect(screen.getByText("Nothing due today.")).toBeTruthy();
    expect(
      todayListCalls().some((call) => call.url.includes("today=2026-12-14"))
    ).toBe(true);
  });

  it("asks for the new day when the tab becomes visible after midnight", async () => {
    renderLivePage({ kind: "today" });
    await act(async () => {
      await Promise.resolve();
    });
    expect(await screen.findByText("Call the plumber")).toBeTruthy();

    vi.setSystemTime(new Date(2026, 11, 14, 8, 0, 0));
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      get: () => "visible",
    });
    await act(async () => {
      document.dispatchEvent(new Event("visibilitychange"));
      await Promise.resolve();
    });

    expect(await screen.findByText("Yesterday 9:30 AM")).toBeTruthy();
    const overdue = screen.getByRole("heading", { name: "Overdue" })
      .parentElement?.parentElement;
    expect(
      within(overdue as HTMLElement).getByText("Call the plumber")
    ).toBeTruthy();
    expect(screen.queryByText("Today 9:30 AM")).toBeNull();
    expect(
      todayListCalls().some((call) => call.url.includes("today=2026-12-14"))
    ).toBe(true);
  });
});

describe("calendar events in Tasks", () => {
  const events = [
    calendarEvent("Conference", {
      firstDay: "2026-12-12",
      lastDay: "2026-12-14",
    }),
    calendarEvent(
      "Standup",
      {
        startsAt: "2026-12-13T14:30:00.000Z",
        endsAt: "2026-12-13T14:45:00.000Z",
      },
      { location: "Room 4" }
    ),
    calendarEvent("Night train", {
      startsAt: "2026-12-14T04:00:00.000Z",
      endsAt: "2026-12-14T07:00:00.000Z",
    }),
    calendarEvent("Checkup", { firstDay: "2027-01-20" }),
  ];
  const eventCalls = () =>
    calls.filter((call) => call.url.startsWith("/api/calendar/events"));
  const rows = (root: HTMLElement) =>
    within(root)
      .queryAllByRole("link", { name: /opens Google Calendar/ })
      .map((link) => link.getAttribute("title"));

  beforeEach(() => {
    calendarStatus = "connected";
    calendarResponse = () => json(calendarAnswer(events));
  });

  it("shows Today's events above its tasks, not as tasks", async () => {
    renderPage({ kind: "today" });
    const list = await screen.findByRole("list", { name: "Events" });
    await screen.findByText("Call the plumber");
    expect(rows(list)).toEqual([
      "Conference · All day",
      "Standup · 9:30 AM – 9:45 AM · Room 4",
      "Night train · 11 PM – 2 AM",
    ]);
    const link = within(list).getByRole("link", { name: /Standup/ });
    expect(link).toHaveAttribute(
      "href",
      "https://calendar.google.com/event?eid=Standup"
    );
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noopener noreferrer");
    // No tick, no menu and no drag handle on an event, and no count of it.
    expect(within(list).queryAllByRole("button")).toEqual([]);
    expect(list.querySelector("[data-task-row],[data-task-open]")).toBeNull();
    expect(screen.getByText("2 tasks")).toBeTruthy();
    expect(
      list.compareDocumentPosition(screen.getByText("Call the plumber")) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();
    expect(eventCalls()).toHaveLength(1);
  });

  it("keeps every event when tasks are filtered, sorted and grouped", async () => {
    viewOptionRows = [
      {
        viewKey: "today",
        groupedBy: "priority",
        sortedBy: "alphabetically",
        sortOrder: "desc",
        showCompleted: false,
        // Hides the plumber task, the only one due today.
        priority: 3,
        label: null,
        version: 1,
      },
    ];
    renderPage({ kind: "today" });
    const list = await screen.findByRole("list", { name: "Events" });
    expect(rows(list)).toHaveLength(3);
    expect(screen.getByRole("heading", { name: "Events" })).toBeTruthy();
    await screen.findByText("No open tasks match the display filters.");
    expect(screen.queryByText("Call the plumber")).toBeNull();
  });

  it("shows events with their day in Upcoming, tasks or not", async () => {
    renderPage({ kind: "upcoming" });
    await screen.findByText("Standup");
    const section = (day: string) =>
      document.querySelector<HTMLElement>(`section[data-day="${day}"]`)!;
    expect(rows(section(TODAY))).toHaveLength(3);
    expect(rows(section("2026-12-14"))).toEqual([
      "Conference · All day",
      "Night train · Until 2 AM",
    ]);
    // Weeks past the ones listed in full, a day with an event has a heading.
    expect(rows(section("2027-01-20"))).toEqual(["Checkup · All day"]);
    expect(section("2027-01-19")).toBeNull();
    // The strip counts tasks alone.
    expect(
      document.querySelector<HTMLElement>(`[data-day-cell="${TODAY}"]`)
    ).toHaveAccessibleName(/, 1 task$/);
  });

  it("asks for events only in Today and Upcoming", async () => {
    renderPage({ kind: "inbox" });
    await waitFor(() =>
      expect(calls.some((call) => call.url.includes("view=inbox"))).toBe(true)
    );
    expect(
      calls.filter((call) => /calendar|integrations/.test(call.url))
    ).toEqual([]);
  });

  it("shows no calendar and asks for no events without one", async () => {
    calendarStatus = null;
    renderPage({ kind: "today" });
    await screen.findByText("Call the plumber");
    await waitFor(() =>
      expect(
        calls.some((call) => call.url === "/api/integrations/accounts")
      ).toBe(true)
    );
    expect(eventCalls()).toEqual([]);
    expect(screen.queryByRole("list", { name: "Events" })).toBeNull();
    expect(document.body.textContent).not.toMatch(/google|event/i);
  });

  it("shows the tasks when events cannot be loaded", async () => {
    calendarResponse = () => json({ error: "no" }, 500);
    renderPage({ kind: "today" });
    await screen.findByText("Call the plumber");
    await waitFor(() => expect(eventCalls()).toHaveLength(2));
    await waitFor(() =>
      expect(screen.queryByTestId("events-pending")).toBeNull()
    );
    expect(screen.getByText("2 tasks")).toBeTruthy();
  });
});
