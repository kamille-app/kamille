import { fireEvent, render, screen, within } from "@testing-library/react";
import { pickDate } from "@/components/date-time/pick-date.testing";
import { describe, expect, it, vi } from "vitest";
import { DateStepper, dayLabel } from "./DateStepper";

describe("dayLabel", () => {
  it("names today and yesterday, then weekdays", () => {
    expect(dayLabel("2026-12-12", "2026-12-12")).toBe("Today, Dec 12");
    expect(dayLabel("2026-12-11", "2026-12-12")).toBe("Yesterday, Dec 11");
    expect(dayLabel("2026-12-09", "2026-12-12")).toBe("Wed, Dec 9");
    expect(dayLabel("2025-12-09", "2026-12-12")).toBe("Tue, Dec 9, 2025");
  });
});

describe("DateStepper", () => {
  it("steps a day at a time and hides Today on today", () => {
    const onDateChange = vi.fn();
    render(
      <DateStepper
        date="2026-12-12"
        onDateChange={onDateChange}
        today="2026-12-12"
      />
    );
    expect(
      screen.queryByRole("button", { name: "Today" })
    ).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Previous day" }));
    fireEvent.click(screen.getByRole("button", { name: "Next day" }));
    expect(onDateChange.mock.calls).toEqual([["2026-12-11"], ["2026-12-13"]]);
  });

  it("offers a Today pill on other days", () => {
    const onDateChange = vi.fn();
    render(
      <DateStepper
        date="2026-12-01"
        onDateChange={onDateChange}
        today="2026-12-12"
      />
    );
    fireEvent.click(screen.getByRole("button", { name: "Today" }));
    expect(onDateChange).toHaveBeenCalledWith("2026-12-12");
  });

  it("opens the app's date picker from the label", () => {
    const onDateChange = vi.fn();
    render(
      <DateStepper
        date="2026-12-01"
        onDateChange={onDateChange}
        today="2026-12-12"
      />
    );
    const label = screen.getByRole("button", {
      name: "Tue, Dec 1. Pick a date",
    });
    fireEvent.click(label);
    const picker = screen.getByRole("dialog", { name: "Pick a date" });
    // Past-facing quick picks, and no "No date": a day must be shown.
    expect(
      within(picker).getByRole("button", { name: /Yesterday/ })
    ).toBeTruthy();
    expect(
      within(picker).queryByRole("button", { name: /Tomorrow/ })
    ).toBeNull();
    expect(
      within(picker).queryByRole("button", { name: "No date" })
    ).toBeNull();
    fireEvent.click(within(picker).getByRole("button", { name: /Yesterday/ }));
    expect(onDateChange).toHaveBeenLastCalledWith("2026-12-11");
    expect(screen.queryByRole("dialog")).toBeNull();

    pickDate(label, "nov 20");
    expect(onDateChange).toHaveBeenLastCalledWith("2026-11-20");
  });
});
