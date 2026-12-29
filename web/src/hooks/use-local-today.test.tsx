import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { msUntilNextLocalMidnight, useLocalToday } from "./use-local-today";

function Probe() {
  const today = useLocalToday();
  return <span>{today}</span>;
}

describe("useLocalToday", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 13, 23, 30, 0));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("returns the local calendar day", () => {
    render(<Probe />);
    expect(screen.getByText("2026-12-13")).toBeTruthy();
  });

  it("keeps the same day until local midnight", async () => {
    render(<Probe />);
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
    });
    expect(screen.getByText("2026-12-13")).toBeTruthy();
    expect(screen.queryByText("2026-12-14")).toBeNull();
  });

  it("updates at the next local midnight", async () => {
    render(<Probe />);
    expect(screen.getByText("2026-12-13")).toBeTruthy();

    await act(async () => {
      await vi.advanceTimersByTimeAsync(
        msUntilNextLocalMidnight(new Date(2026, 11, 13, 23, 30, 0))
      );
    });

    expect(screen.getByText("2026-12-14")).toBeTruthy();
  });

  it("updates when the tab becomes visible after the day has changed", async () => {
    render(<Probe />);
    expect(screen.getByText("2026-12-13")).toBeTruthy();

    // Sleeping through midnight: the clock moved, the timer did not fire.
    vi.setSystemTime(new Date(2026, 11, 14, 8, 0, 0));
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      get: () => "visible",
    });
    await act(async () => {
      document.dispatchEvent(new Event("visibilitychange"));
    });

    expect(screen.getByText("2026-12-14")).toBeTruthy();
  });
});
