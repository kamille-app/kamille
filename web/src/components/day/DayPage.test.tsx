import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DayPage, type DayTake } from "./DayPage";
import {
  SAMPLE_DAY,
  SAMPLE_NOW,
  SAMPLE_TODAY,
  SAMPLE_WEEK_FOOD,
  sampleDay,
} from "./sample-days";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    params,
    search,
  }: {
    children: ReactNode;
    to: string;
    params?: { id: string };
    search?: Record<string, string>;
  }) => (
    <a
      href={`${to.replace("$id", params?.id ?? "")}${search ? `?${new URLSearchParams(search)}` : ""}`}
    >
      {children}
    </a>
  ),
}));

afterEach(cleanup);

function show(take: DayTake, date = SAMPLE_DAY) {
  const onDateChange = vi.fn();
  render(
    <DayPage
      day={sampleDay(date)}
      now={SAMPLE_NOW}
      onDateChange={onDateChange}
      take={take}
      today={SAMPLE_TODAY}
      week={SAMPLE_WEEK_FOOD}
    />
  );
  return onDateChange;
}

const headings = () =>
  screen.getAllByRole("heading").map((heading) => heading.textContent);

describe.each(["a", "b"] as const)("take %s", (take) => {
  it("opens with the date and one sentence, and asks no server", () => {
    const fetch = vi.fn();
    vi.stubGlobal("fetch", fetch);
    show(take);
    expect(
      screen.getByRole("heading", { level: 1, name: "Tuesday, May 12" })
    ).toBeVisible();
    expect(
      screen.getByText(
        "You ran 5.2 km in 28 minutes and finished 5 of 6 tasks."
      )
    ).toBeVisible();
    expect(screen.getByText("Only you can see this page.")).toBeVisible();
    expect(fetch).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });

  it("moves by day and by week, and stops at today", () => {
    const moved = show(take);
    fireEvent.click(screen.getByRole("button", { name: "Previous day" }));
    fireEvent.click(screen.getByRole("button", { name: "Next day" }));
    fireEvent.click(screen.getByRole("button", { name: /^Thursday, May 14/ }));
    fireEvent.click(screen.getByRole("button", { name: "Today" }));
    expect(moved.mock.calls.flat()).toEqual([
      "2026-05-11",
      "2026-05-13",
      "2026-05-14",
      "2026-05-15",
    ]);
    expect(
      screen.getByRole("button", { name: /^Saturday, May 16/ })
    ).toBeDisabled();

    cleanup();
    show(take, SAMPLE_TODAY);
    expect(screen.getByRole("button", { name: "Next day" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Today" })).toBeNull();
  });

  it("offers to add something to an empty day", () => {
    show(take, "2026-05-11");
    expect(screen.getByText("Nothing recorded")).toBeVisible();
    expect(headings()).toEqual(["Monday, May 11"]);
    expect(screen.getByRole("link", { name: "Add food" })).toHaveAttribute(
      "href",
      "/dashboard/health?tab=food&date=2026-05-11&add=true"
    );
  });

  it("shows no dashes for what a partly recorded day lacks", () => {
    show(take, "2026-05-10");
    expect(screen.getByText("Pancakes")).toBeVisible();
    expect(
      screen.getByText("The food log is marked incomplete.")
    ).toBeVisible();
    expect(screen.queryByText("Recovery")).toBeNull();
    expect(screen.queryByText("Sleep")).toBeNull();
  });
});

it("take a: has the parts of the day, then totals and what has no time", () => {
  show("a");
  expect(headings()).toEqual([
    "Tuesday, May 12",
    "Morning",
    "Afternoon",
    "Evening",
    "Totals",
    "Also on this day",
    "Still open",
  ]);
  const afternoon = within(screen.getByRole("region", { name: "Afternoon" }));
  expect(afternoon.getByText("Quiet until 4:05 PM")).toBeVisible();
  expect(
    screen.getByRole("link", { name: /Run along the river/ })
  ).toHaveAttribute("href", "/dashboard/fitness/workouts/sample-run");
  expect(
    afternoon.getByRole("link", { name: /Chicken and rice/ })
  ).toHaveAttribute("href", "/dashboard/health?tab=food&date=2026-05-12");
  expect(screen.queryByText("Now")).toBeNull();
});

it("take a: ends today at now, with what is still to do", () => {
  show("a", SAMPLE_TODAY);
  const now = within(screen.getByRole("region", { name: /Now/ }));
  expect(now.getByText("2:20 PM")).toBeVisible();
  expect(now.getByText("Charge the watch")).toBeVisible();
  expect(screen.queryByRole("heading", { name: "Still open" })).toBeNull();
});

it("take b: has the numbers, then a section for each area with entries", () => {
  show("b");
  expect(headings()).toEqual([
    "Tuesday, May 12",
    "Workout",
    "Food",
    "Tasks",
    "Body",
    "Music",
    "Books",
  ]);
  expect(screen.getByText("No entries for films and TV.")).toBeVisible();
  expect(screen.getByText("Recovery").nextElementSibling).toHaveTextContent(
    "87%"
  );
  expect(screen.getByRole("link", { name: "Food" })).toHaveAttribute(
    "href",
    "/dashboard/health?tab=food&date=2026-05-12"
  );

  cleanup();
  show("b", "2026-05-14");
  expect(screen.getByText("The General (1926)")).toBeVisible();
  expect(screen.getByText("No entries for books.")).toBeVisible();
});
