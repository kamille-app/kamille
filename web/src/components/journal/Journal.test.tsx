import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { JournalDays } from "./JournalDays";
import { JournalNotebook } from "./JournalNotebook";
import { JournalToday, LookBack } from "./JournalOnDashboard";
import { useJournal } from "./use-journal";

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

function Notebook() {
  const state = useJournal("a");
  return (
    <>
      <JournalToday state={state} take="a" theme="dark" />
      <JournalNotebook state={state} />
    </>
  );
}
function Days() {
  const state = useJournal("b");
  return (
    <>
      <LookBack state={state} take="b" theme="dark" />
      <JournalDays state={state} />
    </>
  );
}
const search = (query: string) =>
  fireEvent.change(screen.getByLabelText("Search your notes"), {
    target: { value: query },
  });
const press = (name: string | RegExp) =>
  fireEvent.click(screen.getByRole("button", { name }));

it("writes today's note, with a mood that can be taken away", () => {
  render(<Notebook />);
  const text = screen.getByLabelText("Note for today");
  expect(text).toHaveValue("");
  fireEvent.change(text, { target: { value: "Ten kilometers!" } });
  expect(text).toHaveValue("Ten kilometers!");
  const mood = within(screen.getByRole("group", { name: "Mood today" }));
  const great = mood.getByRole("button", { name: "Great" });
  expect(great).toHaveAttribute("aria-pressed", "false");
  fireEvent.click(great);
  expect(great).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(great);
  expect(great).toHaveAttribute("aria-pressed", "false");
});

it("starts the note from the Dashboard", () => {
  render(<Notebook />);
  fireEvent.change(screen.getByLabelText("A line about today"), {
    target: { value: "Number 14 is ours" },
  });
  press("Add");
  expect(screen.getByLabelText("Note for today")).toHaveValue(
    "Number 14 is ours"
  );
});

it("searches earlier notes, also by mood", () => {
  render(<Notebook />);
  search("clara");
  expect(screen.getByText("3 notes")).toBeVisible();
  expect(screen.queryByLabelText("Note for today")).toBeNull();
  press("Mood");
  const moods = within(screen.getByRole("group", { name: "Show one mood" }));
  fireEvent.click(moods.getByRole("button", { name: "Great" }));
  expect(screen.getByText("1 note")).toBeVisible();
  search("nothing like this");
  expect(screen.getByText("No notes like that.")).toBeVisible();
});

it("opens an earlier note to edit it in its place", () => {
  render(<Notebook />);
  press("Edit Wednesday, May 13");
  const text = screen.getByLabelText("Note for Wednesday, May 13");
  fireEvent.change(text, { target: { value: "Better by the evening." } });
  expect(text).toHaveValue("Better by the evening.");
});

it("puts what was recorded under the note", () => {
  render(<Days />);
  const facts = within(screen.getByRole("list", { name: "Recorded that day" }));
  expect(facts.getByText("Trail run")).toBeVisible();
  expect(facts.getByText("10.1 km · 62 min")).toBeVisible();
});

it("goes to a day from the month, from this date, and back", () => {
  render(<Days />);
  press("Friday, May 8, Low");
  expect(screen.getByRole("heading", { name: "Friday, May 8" })).toBeVisible();
  press("Today");
  press(/^A year ago/);
  expect(
    screen.getByRole("heading", { name: "Friday, May 16, 2025" })
  ).toBeVisible();
  // The month follows the day.
  expect(screen.getByRole("heading", { name: /^May 2025/ })).toBeVisible();
});

it("finds a day by an activity that the note does not name", () => {
  render(<Days />);
  search("ride");
  const results = within(
    screen.getByRole("region", { name: "Search results" })
  );
  const day = results.getByRole("button", { name: /Thursday, May 14/ });
  expect(day).toHaveTextContent("Rode out past the mill");
  fireEvent.click(day);
  expect(
    screen.getByRole("heading", { name: "Thursday, May 14" })
  ).toBeVisible();
});

it("shows no day that is still to come", () => {
  render(<Days />);
  expect(screen.getByRole("button", { name: "Sunday, May 17" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Day after" })).toBeDisabled();
});
