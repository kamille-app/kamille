import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { WeekDay } from "./types";
import { WeekStrip, weekStep } from "./WeekStrip";

const targets = (caloriesKcal: number) => ({
  caloriesKcal,
  proteinG: 0,
  carbsG: 0,
  fatG: 0,
  fiberG: 0,
});

function renderStrip(days: WeekDay[] = []) {
  const onDateChange = vi.fn();
  render(
    <WeekStrip
      date="2026-12-23"
      days={days}
      onDateChange={onDateChange}
      today="2026-12-24"
    />
  );
  return onDateChange;
}

function ringOf(name: RegExp): string | null {
  const ring = within(screen.getByRole("button", { name })).queryByTestId(
    "day-ring"
  );
  return ring && ring.getAttribute("stroke-dasharray");
}

describe("WeekStrip", () => {
  it("shows Monday to Sunday around the open day, and opens another", () => {
    const onDateChange = renderStrip();
    expect(screen.getAllByRole("button").map((day) => day.textContent)).toEqual(
      ["21Mo", "22Tu", "23We", "24Th", "25Fr", "26Sa", "27Su"]
    );
    expect(
      screen.getByRole("button", { name: "Wednesday, December 23" })
    ).toHaveAttribute("aria-current", "date");
    fireEvent.click(
      screen.getByRole("button", { name: "Thursday, December 24, today" })
    );
    expect(onDateChange).toHaveBeenCalledWith("2026-12-24");
  });

  it("fills each ring toward the target of its own day", () => {
    renderStrip([
      { date: "2026-12-21", caloriesKcal: 1250, targets: targets(2500) },
      { date: "2026-12-22", caloriesKcal: 3186, targets: targets(2500) },
      { date: "2026-12-23", caloriesKcal: 500, targets: targets(2000) },
      { date: "2026-12-24", caloriesKcal: 0, targets: targets(2000) },
      { date: "2026-12-25", caloriesKcal: 300, targets: null },
    ]);
    expect(ringOf(/December 21, 1,250 of 2,500 kcal/)).toBe("50 100");
    expect(ringOf(/December 22, 3,186 of 2,500 kcal/)).toBe("100 100");
    expect(ringOf(/December 23, 500 of 2,000 kcal/)).toBe("25 100");
    expect(ringOf(/December 24, today, 0 of 2,000 kcal/)).toBeNull();
    expect(ringOf(/December 25, 300 kcal/)).toBeNull();
  });

  it("changes weeks on a sideways swipe, not on a scroll", () => {
    const onDateChange = renderStrip();
    const strip = screen.getByRole("list", { name: "Week" });
    const swipe = (x: number, y: number) => {
      fireEvent.touchStart(strip, {
        touches: [{ clientX: 200, clientY: 100 }],
      });
      fireEvent.touchEnd(strip, {
        changedTouches: [{ clientX: 200 + x, clientY: 100 + y }],
      });
    };
    swipe(10, 0);
    swipe(60, 120);
    expect(onDateChange).not.toHaveBeenCalled();
    swipe(90, 5);
    expect(onDateChange).toHaveBeenLastCalledWith("2026-12-16");
    swipe(-90, 5);
    expect(onDateChange).toHaveBeenLastCalledWith("2026-12-24");
  });

  it("opens no day after the last one, by tap or by swipe", () => {
    const onDateChange = vi.fn();
    render(
      <WeekStrip
        date="2026-12-24"
        days={[]}
        lastDate="2026-12-24"
        onDateChange={onDateChange}
        today="2026-12-24"
      />
    );
    expect(
      screen.getByRole("button", { name: "Friday, December 25" })
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Wednesday, December 23" })
    ).toBeEnabled();
    const strip = screen.getByRole("list", { name: "Week" });
    const swipe = (x: number) => {
      fireEvent.touchStart(strip, {
        touches: [{ clientX: 200, clientY: 100 }],
      });
      fireEvent.touchEnd(strip, {
        changedTouches: [{ clientX: 200 + x, clientY: 100 }],
      });
    };
    swipe(-90);
    expect(onDateChange).not.toHaveBeenCalled();
    swipe(90);
    expect(onDateChange).toHaveBeenCalledWith("2026-12-17");
  });
});

describe("weekStep", () => {
  it("stops at today on the way forward", () => {
    expect(weekStep("2026-12-19", "2026-12-24", 1)).toBe("2026-12-24");
    expect(weekStep("2026-12-10", "2026-12-24", 1)).toBe("2026-12-17");
    expect(weekStep("2026-12-24", "2026-12-24", 1)).toBe("2026-12-31");
    expect(weekStep("2026-12-24", "2026-12-24", -1)).toBe("2026-12-17");
  });
});
