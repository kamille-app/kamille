import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { WeekSwitcher } from "./WeekSwitcher";

function renderSwitcher(
  overrides: Partial<Parameters<typeof WeekSwitcher>[0]> = {}
) {
  const props = {
    isCurrentWeek: true,
    canGoNext: false,
    onPrevious: vi.fn(),
    onNext: vi.fn(),
    onThisWeek: vi.fn(),
    ...overrides,
  };
  render(<WeekSwitcher {...props} />);
  return props;
}

describe("WeekSwitcher", () => {
  it("shows the current week as a label, not a disabled button", () => {
    renderSwitcher();
    expect(
      screen.queryByRole("button", { name: "This week" })
    ).not.toBeInTheDocument();
    const label = screen.getByText("This week");
    expect(label).toHaveAttribute("aria-current", "date");
    expect(screen.getByRole("button", { name: "Previous week" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Next week" })).toBeDisabled();
  });

  it("steps back a week", () => {
    const props = renderSwitcher();
    fireEvent.click(screen.getByRole("button", { name: "Previous week" }));
    expect(props.onPrevious).toHaveBeenCalledTimes(1);
  });

  it("offers a way back to this week from another week", () => {
    const props = renderSwitcher({ isCurrentWeek: false, canGoNext: true });
    const back = screen.getByRole("button", { name: "This week" });
    expect(back).toBeEnabled();
    fireEvent.click(back);
    expect(props.onThisWeek).toHaveBeenCalledTimes(1);

    const next = screen.getByRole("button", { name: "Next week" });
    expect(next).toBeEnabled();
    fireEvent.click(next);
    expect(props.onNext).toHaveBeenCalledTimes(1);
  });
});
