import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";

const navigate = vi.fn();
const setTheme = vi.fn();

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => navigate,
}));

vi.mock("@/components/theme/theme-provider", () => ({
  useTheme: () => ({ theme: "light", setTheme }),
}));

import { commandDialog, CommandMenu } from "./CommandMenu";

beforeAll(async () => {
  await commandDialog.load();
  // cmdk measures and scrolls items; jsdom has neither API.
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
  Element.prototype.scrollIntoView ??= () => {};
});

// Task search answers from here; empty unless a test sets results.
let taskResults: unknown[] = [];
const fetchMock = vi.fn(async (url: string) => {
  expect(url).toMatch(/^\/api\/tasks\/search\?q=/);
  return new Response(JSON.stringify({ results: taskResults }), {
    headers: { "Content-Type": "application/json" },
  });
});

beforeEach(() => {
  navigate.mockClear();
  setTheme.mockClear();
  fetchMock.mockClear();
  taskResults = [];
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

function renderMenu() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <CommandMenu />
    </QueryClientProvider>
  );
}

const PLACEHOLDER = "Search pages, tasks and settings";

describe("CommandMenu", () => {
  it("opens with Ctrl+K and shows grouped commands", () => {
    renderMenu();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });

    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByText("Log food")).toBeInTheDocument();
    expect(screen.getByText("Health")).toBeInTheDocument();
    expect(screen.queryByText("Nutrition")).not.toBeInTheDocument();
    expect(screen.getByText("AI connectors")).toBeInTheDocument();
  });

  it("narrows to one category with Tab", () => {
    renderMenu();
    fireEvent.click(screen.getByRole("button", { name: "Search or jump to…" }));

    const input = screen.getByPlaceholderText(PLACEHOLDER);
    fireEvent.keyDown(input, { key: "Tab" });
    fireEvent.keyDown(input, { key: "Tab" });

    expect(screen.getByRole("tab", { name: "Pages" })).toHaveAttribute(
      "aria-selected",
      "true"
    );
    expect(screen.getByText("Health")).toBeInTheDocument();
    expect(screen.queryByText("Log food")).not.toBeInTheDocument();
  });

  it("navigates and closes when a page is picked", () => {
    renderMenu();
    fireEvent.keyDown(window, { key: "k", metaKey: true });
    fireEvent.click(screen.getByText("Integrations"));

    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard/integrations",
      search: undefined,
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("finds Music by Spotify and opens the Music page", () => {
    renderMenu();
    fireEvent.keyDown(window, { key: "k", metaKey: true });
    fireEvent.change(screen.getByPlaceholderText(PLACEHOLDER), {
      target: { value: "spotify" },
    });
    fireEvent.click(screen.getByText("Music"));
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard/music",
      search: undefined,
    });
  });

  it.each(["nutrition", "food", "macros", "weight", "whoop", "calories"])(
    "finds Health by %s and opens it",
    (query) => {
      renderMenu();
      fireEvent.keyDown(window, { key: "k", metaKey: true });
      fireEvent.change(screen.getByPlaceholderText(PLACEHOLDER), {
        target: { value: query },
      });
      fireEvent.click(screen.getByText("Health"));
      expect(navigate).toHaveBeenCalledWith({
        to: "/dashboard/health",
        search: undefined,
      });
    }
  );

  it("opens the add-food dialog on Health from Log food", () => {
    renderMenu();
    fireEvent.keyDown(window, { key: "k", metaKey: true });
    fireEvent.click(screen.getByText("Log food"));
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard/health",
      search: { tab: "food", add: true },
    });
  });

  it("changes the theme without navigating", () => {
    renderMenu();
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    fireEvent.click(screen.getByText("Switch to dark theme"));

    expect(setTheme).toHaveBeenCalledWith("dark");
    expect(navigate).not.toHaveBeenCalled();
  });

  it("finds tasks and opens the one picked on its project", async () => {
    taskResults = [
      {
        task: task("11111111-1111-4111-8111-111111111111", "Buy groceries"),
        project: { name: "Home", isInbox: false },
      },
      {
        task: task("22222222-2222-4222-8222-222222222222", "**Grocery** run"),
        project: { name: "Inbox", isInbox: true },
      },
    ];
    renderMenu();
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    fireEvent.change(screen.getByPlaceholderText(PLACEHOLDER), {
      target: { value: "grocries" },
    });

    // Found on the server despite the typo; cmdk's own filter keeps them.
    expect(await screen.findByText("Buy groceries")).toBeInTheDocument();
    expect(screen.getByText("Grocery run")).toBeInTheDocument();
    expect(screen.getByText("Home")).toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledWith(
      "/api/tasks/search?q=grocries",
      expect.anything()
    );

    fireEvent.click(screen.getByText("Buy groceries"));
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard/productivity",
      search: {
        view: "project",
        projectId: "project-home",
        task: "11111111-1111-4111-8111-111111111111",
      },
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("shows only tasks on the Tasks tab and asks for more letters", () => {
    renderMenu();
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    fireEvent.click(screen.getByRole("tab", { name: "Tasks" }));

    expect(screen.queryByText("Log food")).not.toBeInTheDocument();
    expect(
      screen.getByText("Type at least 2 letters to search your tasks.")
    ).toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("doesn't search tasks from the Pages tab", async () => {
    renderMenu();
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    fireEvent.click(screen.getByRole("tab", { name: "Pages" }));
    fireEvent.change(screen.getByPlaceholderText(PLACEHOLDER), {
      target: { value: "health" },
    });
    expect(await screen.findByText("Health")).toBeInTheDocument();
    await new Promise((resolve) => setTimeout(resolve, 250));
    expect(fetchMock).not.toHaveBeenCalled();
  });
});

function task(id: string, content: string) {
  return {
    id,
    projectId: id.startsWith("1") ? "project-home" : "project-inbox",
    sectionId: null,
    parentTaskId: null,
    content,
    description: "",
    priority: 1,
    labels: [],
    due: null,
    deadline: null,
    duration: null,
    childOrder: 0,
    dayOrder: -1,
    isCollapsed: false,
    isUncompletable: false,
    checked: false,
    completedAt: null,
    createdAt: "2026-12-16T00:00:00.000Z",
    updatedAt: "2026-12-16T00:00:00.000Z",
    version: 1,
    subtasks: { total: 0, done: 0 },
  };
}
