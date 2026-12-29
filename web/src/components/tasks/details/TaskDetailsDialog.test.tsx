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
import type { TaskItem, TaskProject } from "@/lib/tasks/types";
import { TasksPage } from "../TasksPage";

const signedIn = vi.hoisted(() => ({ user: null as { id: string } | null }));
vi.mock("@/lib/auth/use-auth", () => ({ useAuth: () => signedIn }));

const TODAY = "2026-12-15";
const CONFLICT = "This changed since you loaded it. Refresh and try again.";
const INBOX = "inbox";
const CHORES = "chores";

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
    openTaskCount: 1,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-01T00:00:00.000Z",
    version: 1,
    ...overrides,
  };
}

const projects = [
  project({}),
  project({ id: CHORES, name: "Chores", color: "orange", isInbox: false }),
];

function task(overrides: Partial<TaskItem>): TaskItem {
  return {
    id: "t",
    projectId: CHORES,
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
    version: 1,
    subtasks: { total: 0, done: 0 },
    commentCount: 0,
    ...overrides,
  };
}

function due(
  date: string,
  string = date,
  isRecurring = false
): TaskItem["due"] {
  return { date, time: null, timezone: null, string, isRecurring, lang: "en" };
}

/**
 * A small task server: it keeps the rows, counts subtasks, checks
 * versions and, like the real one, bumps a parent's version when one of
 * its subtasks is reopened or added under it.
 */
function fakeServer() {
  const rows = new Map<string, TaskItem>();
  const put = (item: TaskItem) => rows.set(item.id, item);
  put(
    task({
      id: "books",
      content: "**Books**",
      description:
        "**Current streak:** 0 days\nSee [log](https://example.com/log)",
      priority: 3,
      version: 4,
      due: due(TODAY, "every day", true),
    })
  );
  put(task({ id: "gym", content: "Gym", childOrder: 2, due: due(TODAY) }));
  const names = ["Dune", "Emma", "Ulysses", "Walden", "Middlemarch"];
  names.forEach((name, index) =>
    put(
      task({
        id: name.toLowerCase(),
        parentTaskId: "books",
        content: index === 2 ? `_${name}_` : name,
        childOrder: index + 1,
        checked: index === 1 || index === 3,
        priority: index === 0 ? 4 : 1,
        due: index === 0 ? due("2026-12-20") : null,
      })
    )
  );
  put(task({ id: "part1", parentTaskId: "dune", content: "Part one" }));

  const withCounts = (item: TaskItem): TaskItem => {
    const children = [...rows.values()].filter(
      (row) => row.parentTaskId === item.id
    );
    return {
      ...item,
      subtasks: {
        total: children.length,
        done: children.filter((row) => row.checked).length,
      },
    };
  };
  const bump = (id: string | null) => {
    const row = id ? rows.get(id) : undefined;
    if (row) {
      put({ ...row, version: row.version + 1 });
    }
  };

  const state = {
    failSubtasks: false,
    failNextPatch: false,
    gate: null as Promise<void> | null,
  };
  const patches: { id: string; body: Record<string, unknown> }[] = [];

  const handler = vi.fn(
    async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : {};
      if (url === "/api/tasks/projects") {
        return json({ projects });
      }
      if (url === "/api/tasks/sections") {
        return json({ sections: [] });
      }
      if (url === "/api/tasks/labels") {
        return json({ labels: [] });
      }
      if (url.startsWith("/api/tasks/completions?")) {
        return json({ completions: [] });
      }
      if (method === "GET" && url.startsWith("/api/tasks?")) {
        const params = new URL(url, "http://test").searchParams;
        if (params.get("view") === "subtasks") {
          if (state.failSubtasks) {
            return json({ error: "Database is down" }, 500);
          }
          const children = [...rows.values()]
            .filter((row) => row.parentTaskId === params.get("parentTaskId"))
            .sort(
              (a, b) =>
                Number(a.checked) - Number(b.checked) ||
                a.childOrder - b.childOrder
            );
          return json({ tasks: children.map(withCounts) });
        }
        if (
          params.get("view") === "today" &&
          params.get("completed") !== "true"
        ) {
          return json({
            tasks: [...rows.values()]
              .filter((row) => row.due?.date === TODAY && !row.checked)
              .map(withCounts),
          });
        }
        return json({ tasks: [] });
      }
      const match = url.match(/^\/api\/tasks\/([^/?]+)(\/close|\/reopen)?$/);
      if (match) {
        const [, id, action] = match;
        const row = rows.get(id);
        if (!row) {
          return json({ error: "Task not found" }, 404);
        }
        if (method === "GET") {
          return json({ task: withCounts(row) });
        }
        if (method === "DELETE") {
          rows.delete(id);
          return json({ ok: true });
        }
        if (method === "PATCH") {
          patches.push({ id, body });
          if (state.gate) {
            await state.gate;
          }
          if (state.failNextPatch) {
            state.failNextPatch = false;
            return json({ error: "Kamille is offline" }, 503);
          }
        }
        if (
          typeof body.expectedVersion === "number" &&
          body.expectedVersion !== rows.get(id)?.version
        ) {
          return json(
            {
              error: CONFLICT,
              code: "version_conflict",
            },
            409
          );
        }
        const current = rows.get(id) as TaskItem;
        if (action === "/close") {
          put({ ...current, checked: true, version: current.version + 1 });
          return json({ task: withCounts(rows.get(id)!), completion: null });
        }
        if (action === "/reopen") {
          put({ ...current, checked: false, version: current.version + 1 });
          bump(current.parentTaskId);
          return json({ task: withCounts(rows.get(id)!) });
        }
        if (method === "PATCH") {
          const { expectedVersion: _, today: __, ...fields } = body;
          const sentDue = fields.due as
            { date: string; time?: string; string?: string } | null | undefined;
          put({
            ...current,
            ...(fields as Partial<TaskItem>),
            due:
              "due" in fields
                ? sentDue
                  ? {
                      date: sentDue.date,
                      time: sentDue.time ?? null,
                      timezone: null,
                      string: sentDue.string ?? sentDue.date,
                      isRecurring: Boolean(sentDue.string),
                      lang: "en",
                    }
                  : null
                : current.due,
            version: current.version + 1,
          });
          return json({ task: withCounts(rows.get(id)!) });
        }
      }
      if (method === "POST" && url === "/api/tasks") {
        const id = `new-${rows.size}`;
        put(
          task({
            id,
            content: body.content,
            parentTaskId: body.parentTaskId ?? null,
            childOrder: 99,
          })
        );
        bump(body.parentTaskId ?? null);
        return json({ task: withCounts(rows.get(id)!) }, 201);
      }
      return json({ error: "unexpected" }, 500);
    }
  );

  return { rows, patches, handler, state };
}

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

let server: ReturnType<typeof fakeServer>;

beforeEach(() => {
  server = fakeServer();
  vi.stubGlobal("fetch", server.handler);
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const tasksPage = (client: QueryClient, view: TaskView) => (
  <QueryClientProvider client={client}>
    <TasksPage onNavigate={() => undefined} today={TODAY} view={view} />
  </QueryClientProvider>
);

function renderPage(view: TaskView = { kind: "today" }) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return { client, ...render(tasksPage(client, view)) };
}

/** Draws the page again, after someone else signed in. */
let redraw = () => {};

async function openBooks() {
  const page = renderPage();
  redraw = () =>
    act(() => page.rerender(tasksPage(page.client, { kind: "today" })));
  fireEvent.click(await screen.findByText("Books", { selector: "strong" }));
  const dialog = await screen.findByTestId("task-details");
  await within(dialog).findByRole("button", { name: "Complete Dune" });
  return dialog;
}

function editTitle(dialog: HTMLElement) {
  fireEvent.click(within(dialog).getByRole("group", { name: "Task name" }));
  return within(dialog).getByRole("textbox", {
    name: "Task name",
  }) as HTMLTextAreaElement;
}

function editDescription(dialog: HTMLElement) {
  fireEvent.click(within(dialog).getByRole("group", { name: "Description" }));
  return within(dialog).getByRole("textbox", {
    name: "Description",
  }) as HTMLTextAreaElement;
}

function rowNames(dialog: HTMLElement) {
  const list = within(dialog).getByRole("region", { name: "Subtasks" });
  return within(list)
    .getAllByRole("listitem")
    .map((row) => ({
      text: row.textContent ?? "",
      done: row.querySelector(".line-through") !== null,
    }));
}

describe("another account signs in while a task is open", () => {
  const signIn = (id: string | null) => {
    signedIn.user = id === null ? null : { id };
    redraw();
  };
  beforeEach(() => {
    signedIn.user = null;
  });
  afterEach(() => {
    signedIn.user = null;
  });

  it("closes the task", async () => {
    signedIn.user = { id: "sam" };
    await openBooks();
    signIn("alex");
    expect(screen.queryByTestId("task-details")).toBeNull();
    // Closed, not hidden: it does not come back with the first account.
    signIn("sam");
    expect(screen.queryByTestId("task-details")).toBeNull();
  });

  it("does not save what the first one was typing as the second", async () => {
    signedIn.user = { id: "sam" };
    const dialog = await openBooks();
    fireEvent.change(editTitle(dialog), { target: { value: "Sam's secret" } });
    signIn("alex");
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    expect(server.patches).toEqual([]);
  });

  it("stays open while the account is looked up, and for the same one", async () => {
    await openBooks();
    for (const id of ["sam", null, "sam"]) {
      signIn(id);
      expect(screen.getByTestId("task-details")).toBeTruthy();
    }
    // Signed out in between, then someone else.
    signIn(null);
    signIn("alex");
    expect(screen.queryByTestId("task-details")).toBeNull();
  });
});

describe("task details", () => {
  it("doesn't focus the title when it opens", async () => {
    const dialog = await openBooks();
    expect(document.activeElement).toBe(dialog);
    expect(within(dialog).queryByRole("textbox")).toBeNull();
    // A real dialog title for screen readers.
    expect(screen.getByRole("dialog", { name: "Books" })).toBe(dialog);
  });

  it("shows the project, the formatted title and the properties", async () => {
    const dialog = await openBooks();
    // In the top bar and the Project row.
    expect(within(dialog).getAllByText("Chores")).toHaveLength(2);
    const title = within(dialog).getByRole("group", { name: "Task name" });
    expect(within(title).getByText("Books").tagName).toBe("STRONG");
    const properties = within(dialog).getByRole("group", {
      name: "Task properties",
    });
    expect(
      within(properties).getByRole("button", { name: "Date: Today, repeats" })
    ).toBeTruthy();
    expect(
      within(properties).getByRole("button", { name: "Priority: P2" })
    ).toBeTruthy();
    expect(
      within(properties).getByRole("button", { name: "Add deadline" })
    ).toBeTruthy();
    expect(
      within(properties).getByRole("button", { name: "Add labels" })
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
  });

  it("steps to the next and previous task in the list", async () => {
    const dialog = await openBooks();
    expect(
      (
        within(dialog).getByRole("button", {
          name: "Previous task",
        }) as HTMLButtonElement
      ).disabled
    ).toBe(true);
    fireEvent.click(within(dialog).getByRole("button", { name: "Next task" }));
    await waitFor(() =>
      expect(screen.getByRole("dialog", { name: "Gym" })).toBeTruthy()
    );
    fireEvent.click(
      within(screen.getByTestId("task-details")).getByRole("button", {
        name: "Previous task",
      })
    );
    await waitFor(() =>
      expect(screen.getByRole("dialog", { name: "Books" })).toBeTruthy()
    );
  });

  it("closes when the task itself is completed", async () => {
    const dialog = await openBooks();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Complete Books" })
    );
    await waitFor(() =>
      expect(screen.queryByTestId("task-details")).toBeNull()
    );
  });

  it("asks before deleting", async () => {
    const dialog = await openBooks();
    const more = within(dialog).getByRole("button", { name: "More actions" });
    fireEvent.keyDown(more, { key: "Enter" });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Delete" }));
    const confirm = await screen.findByRole("dialog", { name: "Delete task?" });
    fireEvent.click(within(confirm).getByRole("button", { name: "Delete" }));
    await waitFor(() =>
      expect(screen.queryByTestId("task-details")).toBeNull()
    );
    expect(server.rows.has("books")).toBe(false);
  });
});

describe("subtasks in the details", () => {
  it("lists open ones, then Add subtask, then done ones struck through", async () => {
    const dialog = await openBooks();
    expect(within(dialog).getByText("2 of 5 subtasks done")).toBeTruthy();
    expect(rowNames(dialog)).toEqual([
      { text: "Dune0/10 of 1 subtask doneSunday", done: false },
      { text: "Ulysses", done: false },
      { text: "Middlemarch", done: false },
      { text: "Add subtask", done: false },
      { text: "Emma", done: true },
      { text: "Walden", done: true },
    ]);
    expect(
      within(dialog).getByText("Ulysses", { selector: "em" })
    ).toBeTruthy();
    expect(
      within(dialog).getByRole("button", { name: "Complete Dune" }).className
    ).toContain("border-red-500");

    fireEvent.click(
      within(dialog).getByRole("button", { name: "Hide completed" })
    );
    expect(rowNames(dialog).map((row) => row.text)).not.toContain("Emma");
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Show completed" })
    );
    expect(rowNames(dialog).map((row) => row.text)).toContain("Emma");
  });

  it("says when the subtasks can't load", async () => {
    server.state.failSubtasks = true;
    renderPage();
    fireEvent.click(await screen.findByText("Books", { selector: "strong" }));
    const dialog = await screen.findByTestId("task-details");
    expect(
      await within(dialog).findByText("Couldn't load the subtasks.")
    ).toBeTruthy();
    expect(
      within(dialog).getByRole("button", { name: "Try again" })
    ).toBeTruthy();
  });

  it("ticks and unticks in place and updates both counts", async () => {
    const dialog = await openBooks();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Complete Dune" })
    );
    await within(dialog).findByText("3 of 5 subtasks done");
    expect(screen.getByTestId("task-details")).toBe(dialog);
    await waitFor(() =>
      expect(screen.getAllByText("3 of 5 subtasks done")).toHaveLength(2)
    );
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Mark as not done Emma" })
    );
    await within(dialog).findByText("2 of 5 subtasks done");
  });

  it("adds subtasks one after another from the quiet row", async () => {
    const dialog = await openBooks();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Add subtask" })
    );
    const field = within(dialog).getByRole("textbox", { name: "New subtask" });
    fireEvent.change(field, { target: { value: "Ivanhoe" } });
    fireEvent.submit(field.closest("form") as HTMLFormElement);
    await within(dialog).findByRole("button", { name: "Complete Ivanhoe" });
    const again = within(dialog).getByRole("textbox", { name: "New subtask" });
    expect((again as HTMLInputElement).value).toBe("");
  });

  it("opens a subtask in place and links back to its parent", async () => {
    const dialog = await openBooks();
    fireEvent.click(within(dialog).getByText("Middlemarch"));
    await waitFor(() =>
      expect(screen.getByRole("dialog", { name: "Middlemarch" })).toBeTruthy()
    );
    const back = await within(dialog).findByRole("button", {
      name: "Open parent task: Books",
    });
    // A subtask has no project of its own to pick.
    expect(
      (
        within(dialog).getByRole("button", {
          name: "Project: Chores",
        }) as HTMLButtonElement
      ).disabled
    ).toBe(true);
    fireEvent.click(back);
    await waitFor(() =>
      expect(screen.getByRole("dialog", { name: "Books" })).toBeTruthy()
    );
  });

  it("links a subtask to its parent however it was opened", async () => {
    server.rows.set("ulysses", {
      ...server.rows.get("ulysses")!,
      due: due(TODAY),
    });
    renderPage();
    fireEvent.click(await screen.findByText("Ulysses", { selector: "em" }));
    const dialog = await screen.findByTestId("task-details");
    expect(
      await within(dialog).findByRole("button", {
        name: "Open parent task: Books",
      })
    ).toBeTruthy();
  });
});

describe("saving in the details", () => {
  it("saves one field on its own, with no Save button", async () => {
    const dialog = await openBooks();
    const title = editTitle(dialog);
    expect(title.value).toBe("**Books**");
    fireEvent.change(title, { target: { value: "**Books** daily" } });
    fireEvent.keyDown(title, { key: "Enter" });
    await waitFor(() => expect(server.patches).toHaveLength(1));
    expect(server.patches[0]).toEqual({
      id: "books",
      body: { content: "**Books** daily", expectedVersion: 4 },
    });
    expect(screen.getByTestId("task-details")).toBe(dialog);
  });

  it("restores an emptied title instead of saving it", async () => {
    const dialog = await openBooks();
    const title = editTitle(dialog);
    fireEvent.change(title, { target: { value: "   " } });
    fireEvent.blur(title);
    expect(server.patches).toHaveLength(0);
    await waitFor(() =>
      expect(
        within(
          within(dialog).getByRole("group", { name: "Task name" })
        ).getByText("Books")
      ).toBeTruthy()
    );
  });

  it("sends quick edits one at a time with the newest version", async () => {
    let release = () => undefined as void;
    server.state.gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const dialog = await openBooks();
    const title = editTitle(dialog);
    fireEvent.change(title, { target: { value: "Reading" } });
    fireEvent.keyDown(title, { key: "Enter" });
    const description = editDescription(dialog);
    fireEvent.change(description, { target: { value: "Twenty pages" } });
    fireEvent.blur(description);
    await waitFor(() => expect(server.patches).toHaveLength(1));
    server.state.gate = null;
    await act(async () => release());
    await waitFor(() => expect(server.patches).toHaveLength(2));
    expect(server.patches.map((patch) => patch.body)).toEqual([
      { content: "Reading", expectedVersion: 4 },
      { description: "Twenty pages", expectedVersion: 5 },
    ]);
  });

  it("keeps the text when a save fails, and tries again", async () => {
    server.state.failNextPatch = true;
    const dialog = await openBooks();
    const description = editDescription(dialog);
    fireEvent.change(description, { target: { value: "Read **more**" } });
    fireEvent.blur(description);
    expect(
      await within(dialog).findByText(/Not saved: Kamille is offline/)
    ).toBeTruthy();
    const shown = within(dialog).getByRole("group", { name: "Description" });
    expect(within(shown).getByText("more").tagName).toBe("STRONG");
    fireEvent.click(within(dialog).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(server.patches).toHaveLength(2));
    expect(server.patches[1].body).toEqual({
      description: "Read **more**",
      expectedVersion: 4,
    });
    await waitFor(() =>
      expect(within(dialog).queryByText(/Not saved/)).toBeNull()
    );
  });

  it("saves text still being typed when the dialog closes", async () => {
    const dialog = await openBooks();
    const description = editDescription(dialog);
    fireEvent.change(description, { target: { value: "Half typed" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    await waitFor(() =>
      expect(screen.queryByTestId("task-details")).toBeNull()
    );
    await waitFor(() => expect(server.patches).toHaveLength(1));
    expect(server.patches[0].body).toEqual({
      description: "Half typed",
      expectedVersion: 4,
    });
  });

  it("puts the text back on Escape without closing", async () => {
    const dialog = await openBooks();
    const description = editDescription(dialog);
    expect(document.activeElement).toBe(description);
    fireEvent.change(description, { target: { value: "Oops" } });
    fireEvent.keyDown(description, { key: "Escape" });
    expect(screen.getByTestId("task-details")).toBe(dialog);
    expect(
      within(dialog).queryByRole("textbox", { name: "Description" })
    ).toBeNull();
    expect(
      within(dialog).getByRole("group", { name: "Description" }).textContent
    ).toContain("Current streak: 0 days");
    expect(server.patches).toHaveLength(0);
  });

  it("keeps typed text through subtask ticks and adds, then saves at the current version", async () => {
    const dialog = await openBooks();
    const description = editDescription(dialog);
    fireEvent.change(description, { target: { value: "Read **20** pages" } });
    // Reopening a subtask bumps the parent's version (4 -> 5).
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Mark as not done Emma" })
    );
    await within(dialog).findByText("1 of 5 subtasks done");
    expect(
      (
        within(dialog).getByRole("textbox", {
          name: "Description",
        }) as HTMLTextAreaElement
      ).value
    ).toBe("Read **20** pages");
    fireEvent.blur(
      within(dialog).getByRole("textbox", { name: "Description" })
    );
    await waitFor(() => expect(server.patches).toHaveLength(1));
    expect(server.patches[0].body).toEqual({
      description: "Read **20** pages",
      expectedVersion: 5,
    });
  });

  it("closes on a picked day and saves it once, with the typed time and the repeat", async () => {
    const dialog = await openBooks();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Date: Today, repeats" })
    );
    const picker = await screen.findByRole("dialog", { name: "Date" });
    // Compact rows; no Done until one is open.
    expect(within(picker).queryByRole("button", { name: "Done" })).toBeNull();
    expect(
      within(picker).getByRole("button", { name: /^Repeat/ }).textContent
    ).toContain("every day");
    fireEvent.click(within(picker).getByRole("button", { name: /^Time/ }));
    fireEvent.change(within(picker).getByRole("textbox", { name: "Time" }), {
      target: { value: "8pm" },
    });
    expect(server.patches).toHaveLength(0);
    fireEvent.click(within(picker).getByText("Tomorrow"));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Date" })).toBeNull()
    );
    await waitFor(() => expect(server.patches).toHaveLength(1));
    expect(server.patches[0].body).toEqual({
      due: {
        date: "2026-12-16",
        time: "20:00",
        timezone: null,
        string: "every day",
      },
      today: TODAY,
      expectedVersion: 4,
    });
  });

  it("closes only the date picker on Escape and gives focus back", async () => {
    const dialog = await openBooks();
    const trigger = within(dialog).getByRole("button", {
      name: "Date: Today, repeats",
    });
    fireEvent.click(trigger);
    const picker = await screen.findByRole("dialog", { name: "Date" });
    fireEvent.keyDown(
      within(picker).getByRole("textbox", { name: "Type a date" }),
      { key: "Escape" }
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Date" })).toBeNull()
    );
    expect(screen.getByTestId("task-details")).toBe(dialog);
    await waitFor(() => expect(document.activeElement).toBe(trigger));
    expect(server.patches).toHaveLength(0);
  });

  it("never sends a repeat it can't read", async () => {
    const errors = vi.spyOn(toast, "error");
    const dialog = await openBooks();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Date: Today, repeats" })
    );
    const picker = await screen.findByRole("dialog", { name: "Date" });
    fireEvent.click(within(picker).getByRole("button", { name: /^Repeat/ }));
    fireEvent.change(within(picker).getByRole("textbox", { name: "Repeat" }), {
      target: { value: "every blursday" },
    });
    expect(
      within(picker)
        .getByRole("textbox", { name: "Repeat" })
        .getAttribute("aria-invalid")
    ).toBe("true");
    fireEvent.click(within(picker).getByRole("button", { name: "Done" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Date" })).toBeNull()
    );
    expect(server.patches).toHaveLength(0);
    expect(errors).toHaveBeenCalledWith(
      expect.stringMatching(/^Date not saved/)
    );
  });

  it("keeps a repeat Kamille can't read untouched", async () => {
    const errors = vi.spyOn(toast, "error");
    server.rows.set("books", {
      ...server.rows.get("books")!,
      due: due(TODAY, "daily at the usual time", true),
    });
    const dialog = await openBooks();
    // Opening and closing the date changes nothing.
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Date: Today, repeats" })
    );
    let picker = await screen.findByRole("dialog", { name: "Date" });
    fireEvent.click(within(picker).getByRole("button", { name: /^Repeat/ }));
    expect(
      within(picker).getByText("Todoist works out this repeat's dates")
    ).toBeTruthy();
    fireEvent.click(within(picker).getByRole("button", { name: "Done" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Date" })).toBeNull()
    );
    // Moving the date can't keep that rule, so it isn't sent.
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Date: Today, repeats" })
    );
    picker = await screen.findByRole("dialog", { name: "Date" });
    fireEvent.click(within(picker).getByText("Tomorrow"));
    await waitFor(() =>
      expect(errors).toHaveBeenCalledWith(
        "Date not saved: To change the date, type a repeat Kamille can read"
      )
    );
    // Another field saves without touching the due date.
    const title = editTitle(dialog);
    fireEvent.change(title, { target: { value: "Books!" } });
    fireEvent.keyDown(title, { key: "Enter" });
    await waitFor(() => expect(server.patches).toHaveLength(1));
    expect(server.patches[0].body).toEqual({
      content: "Books!",
      expectedVersion: 4,
    });
    expect(server.rows.get("books")?.due?.string).toBe(
      "daily at the usual time"
    );
  });

  it("shows a pick at once and puts the old value back if its save fails", async () => {
    const errors = vi.spyOn(toast, "error");
    let release = () => undefined as void;
    server.state.gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    server.state.failNextPatch = true;
    const dialog = await openBooks();
    fireEvent.keyDown(
      within(dialog).getByRole("button", { name: "Priority: P2" }),
      { key: "Enter" }
    );
    fireEvent.click(
      await screen.findByRole("menuitem", { name: /Priority 1/ })
    );
    // Before the server answers.
    expect(
      await within(dialog).findByRole("button", { name: "Priority: P1" })
    ).toBeTruthy();
    expect(server.patches).toHaveLength(1);
    server.state.gate = null;
    await act(async () => release());
    expect(
      await within(dialog).findByRole("button", { name: "Priority: P2" })
    ).toBeTruthy();
    expect(errors).toHaveBeenCalledWith("Kamille is offline");
  });

  it("shows a picked date at once", async () => {
    let release = () => undefined as void;
    server.state.gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const dialog = await openBooks();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Date: Today, repeats" })
    );
    const picker = await screen.findByRole("dialog", { name: "Date" });
    fireEvent.click(within(picker).getByText("Tomorrow"));
    expect(
      await within(dialog).findByRole("button", {
        name: "Date: Tomorrow, repeats",
      })
    ).toBeTruthy();
    server.state.gate = null;
    await act(async () => release());
    await waitFor(() =>
      expect(server.rows.get("books")?.due?.date).toBe("2026-12-16")
    );
  });

  it("builds each label tick on the last, even before it is saved", async () => {
    let release = () => undefined as void;
    server.state.gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const dialog = await openBooks();
    fireEvent.click(within(dialog).getByRole("button", { name: "Add labels" }));
    const popover = await screen.findByRole("dialog", { name: "Labels" });
    const field = within(popover).getByRole("textbox", {
      name: "Type a label",
    });
    fireEvent.change(field, { target: { value: "reading" } });
    fireEvent.submit(field.closest("form") as HTMLFormElement);
    fireEvent.change(field, { target: { value: "evening" } });
    fireEvent.submit(field.closest("form") as HTMLFormElement);
    // Both show while the first save is still out.
    expect(
      within(dialog).getByRole("button", { name: "Labels: reading, evening" })
    ).toBeTruthy();
    server.state.gate = null;
    await act(async () => release());
    await waitFor(() => expect(server.patches).toHaveLength(2));
    expect(server.patches.map((patch) => patch.body)).toEqual([
      { labels: ["reading"], expectedVersion: 4 },
      { labels: ["reading", "evening"], expectedVersion: 5 },
    ]);
    expect(server.rows.get("books")?.labels).toEqual(["reading", "evening"]);
  });

  it("saves again quietly when only another field changed in the background", async () => {
    const errors = vi.spyOn(toast, "error");
    const dialog = await openBooks();
    // A Todoist pull rewrote the repeat's wording and moved the version on.
    const books = server.rows.get("books")!;
    server.rows.set("books", {
      ...books,
      due: due(TODAY, "every day at any time", true),
      version: 9,
    });
    fireEvent.keyDown(
      within(dialog).getByRole("button", { name: "Priority: P2" }),
      { key: "Enter" }
    );
    fireEvent.click(
      await screen.findByRole("menuitem", { name: /Priority 1/ })
    );
    await waitFor(() => expect(server.patches).toHaveLength(2));
    expect(server.patches.map((patch) => patch.body)).toEqual([
      { priority: 4, expectedVersion: 4 },
      { priority: 4, expectedVersion: 9 },
    ]);
    await waitFor(() => expect(server.rows.get("books")?.priority).toBe(4));
    expect(server.rows.get("books")?.due?.string).toBe("every day at any time");
    expect(errors).not.toHaveBeenCalled();
    expect(
      within(dialog).getByRole("button", { name: "Priority: P1" })
    ).toBeTruthy();
  });

  it("saves typed text again quietly when another field changed in the background", async () => {
    const dialog = await openBooks();
    const description = editDescription(dialog);
    fireEvent.change(description, { target: { value: "Thirty pages" } });
    server.rows.set("books", {
      ...server.rows.get("books")!,
      priority: 1,
      version: 7,
    });
    fireEvent.blur(description);
    await waitFor(() => expect(server.patches).toHaveLength(2));
    expect(server.patches[1].body).toEqual({
      description: "Thirty pages",
      expectedVersion: 7,
    });
    expect(server.rows.get("books")?.description).toBe("Thirty pages");
    expect(within(dialog).queryByText(/Not saved/)).toBeNull();
  });

  it("fails as before when the same field changed in the background", async () => {
    const errors = vi.spyOn(toast, "error");
    const dialog = await openBooks();
    server.rows.set("books", {
      ...server.rows.get("books")!,
      priority: 2,
      version: 9,
    });
    fireEvent.keyDown(
      within(dialog).getByRole("button", { name: "Priority: P2" }),
      { key: "Enter" }
    );
    fireEvent.click(
      await screen.findByRole("menuitem", { name: /Priority 1/ })
    );
    await waitFor(() => expect(errors).toHaveBeenCalledWith(CONFLICT));
    expect(server.patches).toHaveLength(1);
    expect(server.rows.get("books")?.priority).toBe(2);
    // The server's new value shows, not the failed pick.
    expect(
      await within(dialog).findByRole("button", { name: "Priority: P3" })
    ).toBeTruthy();
  });

  it("keeps the typed text when the same text changed in the background", async () => {
    const dialog = await openBooks();
    const description = editDescription(dialog);
    fireEvent.change(description, { target: { value: "Mine" } });
    server.rows.set("books", {
      ...server.rows.get("books")!,
      description: "Theirs, from Todoist",
      version: 9,
    });
    fireEvent.blur(description);
    expect(
      await within(dialog).findByText(`Not saved: ${CONFLICT}`)
    ).toBeTruthy();
    expect(server.patches).toHaveLength(1);
    expect(server.rows.get("books")?.description).toBe("Theirs, from Todoist");
    expect(
      within(dialog).getByRole("group", { name: "Description" }).textContent
    ).toContain("Mine");
  });

  it("saves a priority picked from its menu", async () => {
    const dialog = await openBooks();
    fireEvent.keyDown(
      within(dialog).getByRole("button", { name: "Priority: P2" }),
      { key: "Enter" }
    );
    fireEvent.click(
      await screen.findByRole("menuitem", { name: /Priority 1/ })
    );
    await waitFor(() => expect(server.patches).toHaveLength(1));
    expect(server.patches[0].body).toEqual({ priority: 4, expectedVersion: 4 });
  });
});

describe("description in the details", () => {
  it("shows it formatted and edits it as plain text", async () => {
    const dialog = await openBooks();
    const text = within(dialog).getByRole("group", { name: "Description" });
    expect(within(text).getByText("Current streak:").tagName).toBe("STRONG");
    expect(text.textContent).toContain("0 days\nSee log");
    const link = within(text).getByRole("link", { name: "log" });
    expect(link.getAttribute("href")).toBe("https://example.com/log");
    expect(link.getAttribute("target")).toBe("_blank");
    expect(link.getAttribute("rel")).toBe("noopener noreferrer");
    fireEvent.click(link);
    expect(within(dialog).queryByRole("textbox")).toBeNull();

    const box = editDescription(dialog);
    expect(box.value).toBe(
      "**Current streak:** 0 days\nSee [log](https://example.com/log)"
    );
    fireEvent.blur(box);
    await waitFor(() =>
      expect(within(dialog).queryByRole("textbox")).toBeNull()
    );
    expect(server.patches).toHaveLength(0);
  });

  it("switches to the text box when focused from the keyboard", async () => {
    const dialog = await openBooks();
    fireEvent.focus(within(dialog).getByRole("group", { name: "Description" }));
    expect(
      within(dialog).getByRole("textbox", { name: "Description" })
    ).toBeTruthy();
  });

  it("shows a placeholder for an empty description", async () => {
    server.rows.set("books", { ...server.rows.get("books")!, description: "" });
    const dialog = await openBooks();
    const empty = within(dialog).getByRole("group", { name: "Description" });
    expect(empty.textContent).toContain("Description");
    expect(within(dialog).queryByRole("textbox")).toBeNull();
  });
});

describe("task rows", () => {
  it("format the name and keep the description on one line without links", async () => {
    renderPage();
    const name = await screen.findByText("Books", { selector: "strong" });
    const row = name.closest("button") as HTMLElement;
    expect(within(row).getByText("Current streak:").tagName).toBe("STRONG");
    expect(row.querySelector("a")).toBeNull();
    const description = within(row).getByText("Current streak:").closest("p");
    expect(description?.className).toContain("line-clamp-1");
    expect(description?.textContent).toBe("Current streak: 0 days See log");
  });
});
