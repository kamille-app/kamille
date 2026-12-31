import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { EmptyPreview } from "./EmptyPreview";
import { EMPTY_PAGES, type EmptyPage } from "./pages";
import { firstRun, SERVERS, type ServerName } from "./state";
import { WelcomePreview } from "./WelcomePreview";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    search,
    className,
    "data-slot": slot,
  }: {
    children: ReactNode;
    to: string;
    search?: Record<string, unknown>;
    className?: string;
    "data-slot"?: string;
  }) => (
    <a
      data-slot={slot}
      className={className}
      href={`${to}?page=${search?.page ?? ""}`}
    >
      {children}
    </a>
  ),
}));
// The frame needs a signed-in person and the router. The pages do not.
vi.mock("@/components/layout/AppShell", () => ({
  AppShell: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

const fetched = vi.fn(() => Promise.reject(new Error("no requests")));
beforeEach(() => vi.stubGlobal("fetch", fetched));
afterEach(() => {
  cleanup();
  firstRun.reset();
  expect(fetched).not.toHaveBeenCalled();
  vi.unstubAllGlobals();
});

const click = (name: string | RegExp) =>
  fireEvent.click(screen.getByRole("button", { name }));
const addTask = () => {
  click("Add a task");
  fireEvent.change(screen.getByLabelText("What needs doing?"), {
    target: { value: "Buy oats" },
  });
  click("Add it");
};
const welcome = (take: "a" | "b", server: ServerName) =>
  render(<WelcomePreview bare server={server} take={take} />);

describe("take A", () => {
  it("goes from the picker to the steps, and stays hidden for good", () => {
    const { unmount } = welcome("a", "none");
    fireEvent.click(screen.getByRole("checkbox", { name: "Tasks" }));
    click("Show my first steps");
    click("Hide these for good");
    screen.getByText("Hidden for good.");
    click("Undo");
    addTask();
    screen.getByRole("heading", { name: "You’re set up" });
    click("Close");
    expect(screen.queryByText("Hidden for good.")).toBeNull();
    unmount();
    welcome("a", "none");
    expect(screen.queryByRole("heading", { name: "You’re set up" })).toBeNull();
  });

  it("shows the plain Dashboard after a skip", () => {
    welcome("a", "full");
    click("Skip, just show me the app");
    screen.getByTestId("today-row");
    expect(screen.queryByText("Your first steps")).toBeNull();
  });
});

describe("take B", () => {
  it("names three pages, and ticks off what was done on them", () => {
    const { unmount } = welcome("b", "none");
    screen.getByRole("link", { name: "Log a workout" });
    screen.getByRole("link", { name: "Log something you ate" });
    screen.getByRole("link", { name: "Add a task" });
    unmount();
    const page = render(<EmptyPreview bare page="tasks" server="none" />);
    addTask();
    screen.getByRole("list", { name: "Entries" });
    page.unmount();
    welcome("b", "none");
    expect(screen.queryByRole("link", { name: "Add a task" })).toBeNull();
    screen.getByText("Add a task");
  });

  it("hides the card for good, with a way back", () => {
    welcome("b", "full");
    click("Hide getting started for good");
    expect(screen.queryByText("Getting started")).toBeNull();
    click("Undo");
    screen.getByText("Getting started");
  });
});

describe("empty pages", () => {
  it.each(
    (Object.keys(SERVERS) as ServerName[]).flatMap((server) =>
      (Object.keys(EMPTY_PAGES) as EmptyPage[])
        .filter((page) => page !== "integrations" || server === "none")
        .map((page) => [page, server] as const)
    )
  )("%s has one way on with %s", (page, server) => {
    render(<EmptyPreview bare page={page} server={server} />);
    screen.getByRole("heading", { level: 1, name: EMPTY_PAGES[page].title });
    const empty = screen.getByRole("region", { name: "Nothing here yet" });
    // One real button, or the way back when the server can't fill the page.
    expect(empty.querySelectorAll('[data-slot="button"]')).toHaveLength(1);
  });

  it("leaves Integrations its table when there is something to connect", () => {
    render(<EmptyPreview bare page="integrations" server="default" />);
    screen.getByText(/keeps its table/);
    expect(screen.queryByText(/runs on its own/)).toBeNull();
  });

  it("says why when the server has nothing for a page", () => {
    render(<EmptyPreview bare page="books" server="none" />);
    screen.getByText(/no book search yet/);
    screen.getByRole("link", { name: "Back to Dashboard" });
  });
});
