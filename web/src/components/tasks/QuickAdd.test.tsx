import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ComponentProps } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TaskProject } from "@/lib/tasks/types";
import { QuickAdd } from "./QuickAdd";

const TODAY = "2026-12-15";

const inbox: TaskProject = {
  id: "inbox",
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
};

let posts: Record<string, unknown>[] = [];

beforeEach(() => {
  posts = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      if (String(input) === "/api/tasks" && init?.method === "POST") {
        posts.push(JSON.parse(String(init.body)));
        return new Response(JSON.stringify({ task: {} }), { status: 201 });
      }
      if (String(input) === "/api/tasks/labels") {
        return new Response(
          JSON.stringify({
            labels: [{ id: "bills", name: "Bills", color: "red" }],
          })
        );
      }
      return new Response(JSON.stringify({ tasks: [] }));
    })
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const chores: TaskProject = {
  ...inbox,
  id: "chores",
  name: "Chores",
  color: "orange",
  isInbox: false,
};

function renderQuickAdd(
  defaultDueDate?: string,
  props: Partial<ComponentProps<typeof QuickAdd>> = {}
) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <QuickAdd
        defaultDueDate={defaultDueDate}
        projects={[inbox, chores]}
        today={TODAY}
        {...props}
      />
    </QueryClientProvider>
  );
  // Like Todoist, the box opens from an "Add task" row.
  fireEvent.click(screen.getByRole("button", { name: "Add task" }));
}

function type(value: string) {
  const box = screen.getByRole("combobox", { name: "Task name" });
  fireEvent.change(box, { target: { value, selectionStart: value.length } });
  return box;
}

async function add(name: string) {
  type(name);
  fireEvent.click(screen.getByRole("button", { name: "Add task" }));
  await waitFor(() => expect(posts.length).toBeGreaterThan(0));
  return posts.at(-1);
}

describe("QuickAdd", () => {
  it("has no browser date or time inputs", () => {
    renderQuickAdd(TODAY);
    expect(document.querySelector('input[type="date"]')).toBeNull();
    expect(document.querySelector('input[type="time"]')).toBeNull();
    expect(
      screen.getByRole("button", { name: "Due date: Today" })
    ).toBeTruthy();
  });

  it("sends the same body as before for a date and a typed time", async () => {
    renderQuickAdd(TODAY);
    fireEvent.click(screen.getByRole("button", { name: "Due date: Today" }));
    const picker = await screen.findByRole("dialog", { name: "Due date" });
    // Only a Time row: Quick add has no repeat.
    expect(
      within(picker).queryByRole("button", { name: /^Repeat/ })
    ).toBeNull();
    fireEvent.click(within(picker).getByRole("button", { name: /^Time/ }));
    fireEvent.change(within(picker).getByRole("textbox", { name: "Time" }), {
      target: { value: "9:30 am" },
    });
    fireEvent.click(within(picker).getByRole("button", { name: "Done" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Due date" })).toBeNull()
    );
    expect(
      screen.getByRole("button", { name: "Due date: Today 9:30 AM" })
    ).toBeTruthy();
    expect(await add("Call mum")).toEqual({
      content: "Call mum",
      priority: 1,
      due: { date: TODAY, time: "09:30" },
      clientRequestId: expect.any(String),
    });
  });

  it("takes in a time still being typed when the picker closes", async () => {
    renderQuickAdd();
    fireEvent.click(screen.getByRole("button", { name: "Due date" }));
    const picker = await screen.findByRole("dialog", { name: "Due date" });
    fireEvent.click(within(picker).getByRole("button", { name: /^Time/ }));
    fireEvent.change(within(picker).getByRole("textbox", { name: "Time" }), {
      target: { value: "8pm" },
    });
    fireEvent.keyDown(picker, { key: "Escape" });
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Due date" })).toBeNull()
    );
    // No day was chosen, so the time goes with today.
    expect(await add("Bins out")).toEqual({
      content: "Bins out",
      priority: 1,
      due: { date: TODAY, time: "20:00" },
      clientRequestId: expect.any(String),
    });
  });

  it("closes when a day is picked, keeping the time", async () => {
    renderQuickAdd(TODAY);
    fireEvent.click(screen.getByRole("button", { name: "Due date: Today" }));
    let picker = await screen.findByRole("dialog", { name: "Due date" });
    fireEvent.click(within(picker).getByRole("button", { name: /^Time/ }));
    fireEvent.click(within(picker).getByRole("button", { name: "6 PM" }));
    fireEvent.click(within(picker).getByRole("button", { name: "Done" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Due date" })).toBeNull()
    );
    fireEvent.click(
      screen.getByRole("button", { name: "Due date: Today 6 PM" })
    );
    picker = await screen.findByRole("dialog", { name: "Due date" });
    expect(within(picker).queryByRole("button", { name: "Done" })).toBeNull();
    fireEvent.click(within(picker).getByRole("button", { name: /^Tomorrow/ }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Due date" })).toBeNull()
    );
    expect(await add("Dentist")).toEqual({
      content: "Dentist",
      priority: 1,
      due: { date: "2026-12-16", time: "18:00" },
      clientRequestId: expect.any(String),
    });
  });

  it("sends no due date once it's cleared", async () => {
    renderQuickAdd(TODAY);
    fireEvent.click(screen.getByRole("button", { name: "Clear due date" }));
    expect(screen.getByRole("button", { name: "Due date" })).toBeTruthy();
    expect(await add("Someday")).toEqual({
      content: "Someday",
      priority: 1,
      clientRequestId: expect.any(String),
    });
  });

  it("takes a date in the past", async () => {
    renderQuickAdd();
    fireEvent.click(screen.getByRole("button", { name: "Due date" }));
    const picker = await screen.findByRole("dialog", { name: "Due date" });
    fireEvent.change(
      within(picker).getByRole("textbox", { name: "Type a date" }),
      {
        target: { value: "2026-12-01" },
      }
    );
    fireEvent.submit(
      within(picker)
        .getByRole("textbox", { name: "Type a date" })
        .closest("form") as HTMLFormElement
    );
    // Picking a typed day closes the picker.
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Due date" })).toBeNull()
    );
    expect(await add("Late one")).toEqual({
      content: "Late one",
      priority: 1,
      due: { date: "2026-12-01" },
      clientRequestId: expect.any(String),
    });
  });

  it("starts as an Add task row and closes with Cancel", () => {
    renderQuickAdd();
    expect(screen.getByRole("form", { name: "Add task" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("form", { name: "Add task" })).toBeNull();
    expect(screen.getByRole("button", { name: "Add task" })).toBeTruthy();
  });

  it("reads dates, project, labels, priority and repeat from the name", async () => {
    renderQuickAdd();
    type("Pay rent tomorrow 9am #Chores @bills p2 every month");
    const marks = [
      ...screen.getByTestId("quick-add-highlights").querySelectorAll("mark"),
    ].map((mark) => mark.textContent);
    expect(marks).toEqual([
      "tomorrow 9am",
      "#Chores",
      "@bills",
      "p2",
      "every month",
    ]);
    expect(
      screen.getByRole("button", {
        name: "Due date: Tomorrow 9 AM, every month at 9am starting dec 16",
      })
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "Priority: P2" })).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Project: Chores" })
    ).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Add task" }));
    await waitFor(() => expect(posts.length).toBe(1));
    expect(posts[0]).toEqual({
      content: "Pay rent",
      priority: 3,
      projectId: "chores",
      labels: ["bills"],
      due: {
        date: "2026-12-16",
        time: "09:00",
        string: "every month at 9am starting dec 16",
      },
      clientRequestId: expect.any(String),
    });
  });

  it("turns typed words back into text when their chip is cleared", async () => {
    renderQuickAdd(TODAY);
    type("Read Tomorrow Will Be Different");
    fireEvent.click(screen.getByRole("button", { name: "Clear due date" }));
    expect(screen.getByRole("button", { name: "Due date" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Add task" }));
    await waitFor(() => expect(posts.length).toBe(1));
    expect(posts[0]).toEqual({
      content: "Read Tomorrow Will Be Different",
      priority: 1,
      clientRequestId: expect.any(String),
    });
  });

  it("suggests projects after # and fills one in with Enter", () => {
    renderQuickAdd();
    const box = type("Mop #cho");
    const list = screen.getByRole("listbox", { name: "Projects" });
    expect(within(list).getByRole("option", { name: "Chores" })).toBeTruthy();
    fireEvent.keyDown(box, { key: "Enter" });
    expect((box as HTMLTextAreaElement).value).toBe("Mop #Chores ");
    expect(posts).toEqual([]);
  });

  it("keeps a section unless the task moves to another project", async () => {
    renderQuickAdd(undefined, { projectId: "inbox", sectionId: "s1" });
    expect(await add("Plain")).toMatchObject({
      projectId: "inbox",
      sectionId: "s1",
    });
    const moved = await add("Elsewhere #Chores");
    expect(moved).toMatchObject({ projectId: "chores", content: "Elsewhere" });
    expect(moved).not.toHaveProperty("sectionId");
  });
});
