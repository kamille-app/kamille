import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { HabitBoard } from "./HabitBoard";
import { HabitChecklist } from "./HabitChecklist";
import { HabitsCard } from "./HabitsCard";
import { useHabits } from "./use-habits";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => <a href="/">{children}</a>,
}));

const asked = vi.fn();
beforeEach(() => {
  asked.mockReset();
  vi.stubGlobal("fetch", asked);
});
afterEach(() => {
  cleanup();
  // The prototype keeps everything in the page.
  expect(asked).not.toHaveBeenCalled();
  vi.unstubAllGlobals();
});

function Checklist() {
  return <HabitChecklist state={useHabits("a")} />;
}
function Board() {
  const state = useHabits("b");
  return (
    <>
      <HabitBoard state={state} />
      <HabitsCard state={state} take="b" theme="dark" />
    </>
  );
}
const row = (id: string) => within(screen.getByTestId(`habit-${id}`));
const press = (name: string | RegExp) =>
  fireEvent.click(screen.getByRole("button", { name }));

it("ticks a habit for today and takes it back", () => {
  render(<Checklist />);
  expect(screen.getByText("2 left today")).toBeVisible();
  expect(row("read").getByText("4 days")).toBeVisible();
  const tick = () => row("read").getByRole("button", { name: /, today$/ });
  fireEvent.click(tick());
  expect(tick()).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByText("1 left today")).toBeVisible();
  expect(row("read").getByText("5 days")).toBeVisible();
  fireEvent.click(tick());
  expect(screen.getByText("2 left today")).toBeVisible();
});

it("fills in a day that was forgotten", () => {
  render(<Checklist />);
  expect(row("outside").getByText("1 day")).toBeVisible();
  press("Go outside before noon, Thu, May 14");
  expect(row("outside").getByText("5 days")).toBeVisible();
});

it("keeps what is not for today apart, without a tick for today", () => {
  render(<Checklist />);
  expect(screen.getByRole("heading", { name: "Not today" })).toBeVisible();
  expect(row("plan").queryByRole("button", { name: /, today$/ })).toBeNull();
  expect(row("plan").getByText("Sundays")).toBeVisible();
});

it("adds a habit with its weekdays", () => {
  render(<Checklist />);
  press("New habit");
  const sheet = within(screen.getByRole("dialog"));
  const add = sheet.getByRole("button", { name: "Add habit" });
  expect(add).toBeDisabled();
  fireEvent.change(sheet.getByLabelText("Name"), {
    target: { value: "Water the lemon tree" },
  });
  fireEvent.click(sheet.getByRole("button", { name: "Sunday" }));
  fireEvent.click(add);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByText("Water the lemon tree")).toBeVisible();
  expect(screen.getByText("3 left today")).toBeVisible();
});

it("fills in recorded habits, with nothing to press", () => {
  render(<Board />);
  const sleep = row("sleep");
  expect(sleep.getByText("8h 40m today")).toBeVisible();
  expect(sleep.getAllByText("Fri, May 15, 6h 30m, not done")).not.toHaveLength(
    0
  );
  expect(sleep.queryByRole("button", { name: /May/ })).toBeNull();
  expect(row("protein").getByText("84 g of 110 g today")).toBeVisible();
});

it("counts the week again when the amount changes", () => {
  render(<Board />);
  const count = () => row("protein").getByText(/^of 5$/).textContent;
  expect(count()).toBe("4 of 5");
  press(/^110 g of protein/);
  const less = screen.getByRole("button", { name: "At least: less" });
  fireEvent.click(less);
  fireEvent.click(less);
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(count()).toBe("5 of 5");
  expect(row("protein").getByText("100 g of protein")).toBeVisible();
});

it("ticks the same habit on the Dashboard card", () => {
  render(<Board />);
  const card = within(screen.getByRole("region", { name: "Habits" }));
  expect(card.getByText("4 of 7 today")).toBeVisible();
  fireEvent.click(
    card.getByRole("button", { name: "Practice Italian, today" })
  );
  expect(card.getByText("5 of 7 today")).toBeVisible();
  expect(
    row("italian").getByRole("button", { name: /May 16/ })
  ).toHaveAttribute("aria-pressed", "true");
  // Recorded ones are not for pressing here either.
  expect(card.queryByRole("button", { name: /Sleep/ })).toBeNull();
});

it("adds a habit that is already ticked by what was recorded", () => {
  render(<Board />);
  press("New habit");
  const sheet = within(screen.getByRole("dialog"));
  fireEvent.click(sheet.getByRole("radio", { name: /Steps/ }));
  fireEvent.click(sheet.getByRole("button", { name: "At least: more" }));
  fireEvent.click(sheet.getByRole("button", { name: "Add habit" }));
  expect(screen.getAllByText("Walk 8,500 steps")[0]).toBeVisible();
  expect(screen.getByText("14,260 today")).toBeVisible();
});
