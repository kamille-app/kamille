import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TaskProject } from "@/lib/tasks/types";
import { AddTaskDialog } from "./AddTaskDialog";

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

const chores: TaskProject = {
  ...inbox,
  id: "chores",
  name: "Chores",
  color: "orange",
  isInbox: false,
};

const toastSuccess = vi.hoisted(() => vi.fn());
vi.mock("sonner", () => ({
  toast: { success: toastSuccess, error: vi.fn() },
}));

let posts: Record<string, unknown>[] = [];

beforeEach(() => {
  posts = [];
  toastSuccess.mockClear();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      if (String(input) === "/api/tasks" && init?.method === "POST") {
        posts.push(JSON.parse(String(init.body)));
        return new Response(JSON.stringify({ task: {} }), { status: 201 });
      }
      if (String(input) === "/api/tasks/labels") {
        return new Response(JSON.stringify({ labels: [] }));
      }
      return new Response(JSON.stringify({ tasks: [] }));
    })
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function Harness({ projectId }: { projectId?: string }) {
  const [open, setOpen] = useState(true);
  return (
    <AddTaskDialog
      onOpenChange={setOpen}
      open={open}
      projectId={projectId}
      projects={[inbox, chores]}
      today={TODAY}
    />
  );
}

function renderDialog(projectId?: string) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Harness projectId={projectId} />
    </QueryClientProvider>
  );
  return screen.getByRole("dialog", { name: "Add task" });
}

function type(value: string) {
  const box = screen.getByRole("combobox", { name: "Task name" });
  fireEvent.change(box, { target: { value, selectionStart: value.length } });
  return box;
}

describe("AddTaskDialog", () => {
  it("puts the cursor in the name", async () => {
    renderDialog();
    const box = screen.getByRole("combobox", { name: "Task name" });
    await waitFor(() => expect(document.activeElement).toBe(box));
  });

  it("closes the # list before the modal on Escape", async () => {
    renderDialog();
    const box = type("Sweep #Cho");
    expect(screen.getByRole("listbox", { name: "Projects" })).toBeTruthy();
    fireEvent.keyDown(box, { key: "Escape" });
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.getByRole("dialog", { name: "Add task" })).toBeTruthy();
    fireEvent.keyDown(box, { key: "Escape" });
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Add task" })).toBeNull()
    );
  });

  it("adds to the given project, closes and says where it went", async () => {
    renderDialog("chores");
    type("Sweep the stairs");
    fireEvent.click(screen.getByRole("button", { name: "Add task" }));
    await waitFor(() => expect(posts).toHaveLength(1));
    expect(posts[0]).toMatchObject({
      content: "Sweep the stairs",
      projectId: "chores",
    });
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Add task" })).toBeNull()
    );
    expect(toastSuccess).toHaveBeenCalledWith("Task added to Chores");
  });

  it("adds to the Inbox when no project is given", async () => {
    renderDialog();
    type("Call the bank");
    fireEvent.click(screen.getByRole("button", { name: "Add task" }));
    await waitFor(() => expect(posts).toHaveLength(1));
    await waitFor(() =>
      expect(toastSuccess).toHaveBeenCalledWith("Task added to Inbox")
    );
  });
});
