import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  sampleInsights,
  type SampleKind,
} from "@/components/insights/insights-fixture";
import { InsightsPage } from "@/components/insights/InsightsPage";

const fetchMock = vi.fn();
beforeEach(() => vi.stubGlobal("fetch", fetchMock));
afterEach(() => {
  expect(fetchMock).not.toHaveBeenCalled();
  vi.unstubAllGlobals();
});

async function show(kind?: SampleKind) {
  await act(async () => {
    render(<InsightsPage data={sampleInsights(kind)} />);
  });
}

const section = (name: string | RegExp) =>
  within(screen.getByRole("region", { name }));

describe("the months", () => {
  it("compares the same days and steps back to whole months", async () => {
    await show();
    expect(
      screen.getByText("Dec 1–17 next to Nov 1–17, the same days of each month")
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Next month" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Previous month" }));
    expect(
      screen.getByRole("heading", { name: "November and October" })
    ).toBeInTheDocument();
    expect(screen.getByText("Both months in full")).toBeInTheDocument();
  });

  it("says when songs are no longer kept, and leaves out the estimate", async () => {
    await show();
    const table = within(screen.getByRole("table"));
    const songs = table.getByRole("row", { name: /Songs played/ });
    expect(songs).toHaveTextContent("Not kept");
    expect(songs).toHaveTextContent("Kept since Nov 18");
    expect(table.queryByText("Calories burned")).toBeNull();
  });
});

describe("side by side", () => {
  it("draws one chart for one unit and two for different units", async () => {
    await show();
    const pair = section("Side by side");
    expect(pair.getByLabelText("Training by week")).toBeInTheDocument();
    expect(pair.getByLabelText("Recovery by week")).toBeInTheDocument();
    fireEvent.click(pair.getByRole("button", { name: "Eaten and burned" }));
    expect(
      pair.getByLabelText("Calories eaten and calories burned by week")
    ).toBeInTheDocument();
    expect(
      pair.getByText("Both are in kcal, so they share one scale.")
    ).toBeInTheDocument();
    expect(pair.queryByLabelText("Training by week")).toBeNull();
  });

  it("changes what the words count when the pair or the day changes", async () => {
    await show();
    const pair = section("Side by side");
    expect(pair.getByText(/recovery the next morning/)).toBeInTheDocument();
    fireEvent.mouseDown(pair.getByRole("tab", { name: "Same day" }), {
      button: 0,
    });
    expect(pair.queryByText(/recovery the next morning/)).toBeNull();
    fireEvent.click(pair.getByRole("button", { name: "Bedtime and tasks" }));
    expect(pair.getByText(/with a bedtime after/)).toBeInTheDocument();
  });
});

describe("the year", () => {
  it("shows all of a chosen day, and moves by arrow key", async () => {
    await show();
    const year = section("The year in days");
    fireEvent.click(year.getByRole("button", { name: /^Dec 6:/ }));
    expect(
      year.getByRole("heading", { name: "Sunday, December 6" })
    ).toBeInTheDocument();
    expect(year.getByText("Eleven Small Repairs")).toBeInTheDocument();
    fireEvent.keyDown(year.getByRole("button", { name: /^Dec 6:/ }), {
      key: "ArrowRight",
    });
    expect(
      year.getByRole("heading", { name: "Sunday, December 13" })
    ).toBeInTheDocument();
    expect(year.getByRole("button", { name: /^Dec 13:/ })).toHaveFocus();
    // The next one is still to come.
    fireEvent.keyDown(year.getByRole("button", { name: /^Dec 13:/ }), {
      key: "ArrowRight",
    });
    expect(year.getByRole("button", { name: /^Dec 13:/ })).toHaveFocus();
  });
});

describe("little to go on", () => {
  it("compares nothing after sixteen days, and opens day by day", async () => {
    await show("few");
    expect(screen.getByText(/^Nothing to compare yet/)).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "30 days" })).toHaveAttribute(
      "aria-selected",
      "true"
    );
    expect(screen.getByText(/too few to say anything/)).toBeInTheDocument();
  });

  it("offers only what the person tracks", async () => {
    await show("food");
    const pair = section("Side by side");
    expect(
      pair.getAllByRole("button").map((button) => button.textContent)
    ).toEqual(["Protein and body weight", "Eaten and burned"]);
    expect(screen.queryByText("Sleep")).toBeNull();
    expect(screen.queryByText("Songs played")).toBeNull();
  });

  it("says so when there is nothing at all", async () => {
    await act(async () => {
      render(
        <InsightsPage data={{ ...sampleInsights(), values: {}, books: [] }} />
      );
    });
    expect(screen.getByText(/^Nothing to show yet/)).toBeInTheDocument();
  });
});
